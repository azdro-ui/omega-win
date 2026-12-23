//! What the Start panel answers by itself (2026-12-22): sums, files by name and commands. The panel (launcher.rs) only
//! shows it; anything slow runs on its own thread and answers with Msg::Files / Msg::Ran.
use crate::agent::{say, spawn, Msg};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, UNIX_EPOCH};
use windows::core::*;

// ---------- sums ----------

struct Calc { t: Vec<char>, i: usize, did: bool }
impl Calc {
    fn eat(&mut self, any: &str) -> Option<char> { let c = *self.t.get(self.i)?; any.contains(c).then(|| { self.i += 1; c }) }
    /// + and -; "250 + 10%" is 275, as on a calculator
    fn sum(&mut self) -> Option<f64> {
        let (mut a, pct) = self.product()?;
        if pct { a /= 100.0; }
        while let Some(op) = self.eat("+-") {
            let (b, pct) = self.product()?;
            let b = if pct { a * b / 100.0 } else { b };
            a += if op == '+' { b } else { -b };
            self.did = true;
        }
        Some(a)
    }
    /// The value, and whether it is a bare percentage ("10%").
    fn product(&mut self) -> Option<(f64, bool)> {
        let (mut a, mut pct) = self.power()?;
        while let Some(op) = self.eat("*/") {
            let (b, p) = self.power()?;
            if pct { a /= 100.0; }
            let b = if p { b / 100.0 } else { b };
            a = if op == '*' { a * b } else { a / b };
            (pct, self.did) = (false, true);
        }
        Some((a, pct))
    }
    fn power(&mut self) -> Option<(f64, bool)> {
        if self.eat("-").is_some() { return self.power().map(|(v, p)| (-v, p)); }
        let mut a = if self.eat("(").is_some() { let v = self.sum()?; self.eat(")")?; v } else { self.number()? };
        if self.eat("^").is_some() { self.did = true; a = a.powf(self.power()?.0); }
        let pct = self.eat("%").is_some();
        self.did |= pct;
        Some((a, pct))
    }
    /// As written in Brazil: 1.234,5. A lone dot is a thousands mark only where one fits ("1.500", not "0.125" or "1.5").
    fn number(&mut self) -> Option<f64> {
        let from = self.i;
        while self.eat("0123456789.,").is_some() {}
        let t: String = self.t[from..self.i].iter().collect();
        let groups: Vec<&str> = t.split(',').next()?.split('.').collect();
        let grouped = groups.len() > 1 && (1..=3).contains(&groups[0].len()) && !groups[0].starts_with('0') && groups[1..].iter().all(|g| g.len() == 3);
        if grouped || t.contains(',') && groups.len() == 1 { t.replace('.', "").replace(',', ".") } else { t }.parse().ok()
    }
}
/// The answer to a sum; None when `q` isn't one (a lone number isn't).
pub fn calc(q: &str) -> Option<f64> {
    if q.len() > 200 { return None; } // the parser calls itself
    let q = q.to_lowercase().replace(" de ", " * ").replace(['x', '×'], "*").replace(['÷', ':'], "/");
    let mut c = Calc { t: q.trim().trim_end_matches('=').chars().filter(|c| !c.is_whitespace()).collect(), i: 0, did: false };
    let v = c.sum()?;
    (c.i == c.t.len() && c.did && v.is_finite()).then_some(v)
}
/// 1234.5 -> "1234,5"; `dots`: "1.234,5"
pub fn number(v: f64, dots: bool) -> String {
    let places = (11 - if v == 0.0 { 0 } else { v.abs().log10().floor() as i32 }).clamp(0, 12) as usize; // 0,1 + 0,2 is 0,3
    let t = format!("{v:.places$}");
    let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.') } else { &t };
    let (sign, t) = t.strip_prefix('-').map_or(("", t), |r| (if r == "0" { "" } else { "-" }, r));
    let (int, dec) = t.split_once('.').unwrap_or((t, ""));
    let int: String = if dots { int.char_indices().flat_map(|(i, c)| (i > 0 && (int.len() - i) % 3 == 0).then_some('.').into_iter().chain([c])).collect() } else { int.into() };
    format!("{sign}{int}{}{dec}", if dec.is_empty() { "" } else { "," })
}

// ---------- files ----------
// Windows' index only covers C:\Users, so the names are listed here: every fixed disk, but not the system, programs and
// caches. The list stays on the disk (~/.omega/files.txt), read through at each search: nothing of it stays in memory.

const STALE: Duration = Duration::from_secs(600);
const MOST: usize = 500_000;
pub const FOUND: usize = 24;
static SEARCH: AtomicU64 = AtomicU64::new(0);
static LISTING: AtomicBool = AtomicBool::new(false);

fn list_file() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\files.txt") }

fn skipped(name: &str) -> bool {
    name.starts_with(['.', '$']) || name.to_lowercase().contains("cache") || ["windows", "windows.old", "program files", "program files (x86)", "programdata", "appdata", "system volume information", "recovery", "msocache", "perflogs",
        "node_modules", "target", "__pycache__", "venv", "site-packages", "steamapps", "xboxgames", "windowsapps", "epic games", "riot games"].contains(&name.to_lowercase().as_str())
}
fn list(roots: Vec<PathBuf>, out: &Path) -> std::io::Result<()> {
    let tmp = out.with_extension("tmp");
    let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    names(roots, true, &mut f)?;
    f.into_inner()?.sync_data()?;
    std::fs::rename(tmp, out)
}
/// "D<time> <folder>" then "F<time> <name>" for each file in it; `deep`: and in the folders inside.
fn names(roots: Vec<PathBuf>, deep: bool, f: &mut impl Write) -> std::io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    let secs = |m: &std::fs::Metadata| m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let (mut todo, mut n): (std::collections::VecDeque<(PathBuf, u64)>, usize) = (roots.into_iter().map(|r| (r, 0)).collect(), 0);
    // breadth first: at the limit, what is left out is the deepest
    while let Some((dir, t)) = todo.pop_front() {
        let Some(name) = dir.to_str() else { continue };
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        writeln!(f, "D{t:x} {name}")?;
        for e in entries.flatten() {
            let (Ok(m), Ok(name)) = (e.metadata(), e.file_name().into_string()) else { continue };
            if m.file_attributes() & 0x6 != 0 || m.file_type().is_symlink() { continue; } // hidden, system; a link can lead back up
            if m.is_dir() { if deep && !skipped(&name) { todo.push_back((e.path(), secs(&m))); } continue; }
            writeln!(f, "F{:x} {name}", secs(&m))?;
            n += 1;
        }
        if n >= MOST { break; }
    }
    Ok(())
}
/// Where new files land: looked at on the spot, whatever the list's age.
fn fresh() -> Vec<u8> {
    use windows::Win32::UI::Shell::*;
    let at = [FOLDERID_Downloads, FOLDERID_Desktop, FOLDERID_Documents].iter().filter_map(|id| unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }).collect();
    let mut out = vec![];
    let _ = names(at, false, &mut out);
    out
}
fn disks() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let all = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| all & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char)).filter(|r| unsafe { GetDriveTypeW(&HSTRING::from(r.as_str())) } == 3).map(PathBuf::from).collect()
}

/// The best matches for `q` in the list, best first, then newest: (path, is a folder). Every word has to be in the name.
fn search(list: impl BufRead, q: &str) -> Vec<(String, bool)> {
    let q = crate::dock::fold(q.trim());
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() { return vec![]; }
    let rank = |name: &str| -> Option<u8> {
        let n = crate::dock::fold(name);
        if !words.iter().all(|w| n.contains(w)) { return None; }
        let begins = |w: &str| n.match_indices(w).any(|(i, _)| n[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric()));
        Some(if n.starts_with(&q) { 2 } else if words.iter().all(|w| begins(w)) { 1 } else { 0 })
    };
    let (mut best, mut dir): (Vec<(u8, u64, String, bool)>, String) = (vec![], String::new());
    for l in list.lines().map_while(std::result::Result::ok) {
        let Some((t, name)) = l.get(1..).and_then(|r| r.split_once(' ')) else { continue };
        let folder = l.starts_with('D');
        if folder { dir = name.to_owned(); }
        let Some(r) = rank(if folder { name.rsplit('\\').next().unwrap_or("") } else { name }) else { continue };
        let hit = (r, u64::from_str_radix(t, 16).unwrap_or(0), if folder { dir.clone() } else { format!("{}\\{name}", dir.trim_end_matches('\\')) }, folder);
        let at = best.partition_point(|b| (b.0, b.1) >= (hit.0, hit.1));
        if at < FOUND && !best.iter().any(|b| b.2 == hit.2) { best.insert(at, hit); best.truncate(FOUND); }
    }
    best.into_iter().map(|(_, _, p, d)| (p, d)).collect()
}

/// Searches a moment after the last key; the list is made anew behind it when it is old (Msg::Files again, then).
pub fn find(q: String) {
    let me = SEARCH.fetch_add(1, Relaxed) + 1;
    spawn("start-files", move || {
        std::thread::sleep(Duration::from_millis(90));
        if SEARCH.load(Relaxed) != me { return; }
        let answer = |listing: bool| {
            let found = match std::fs::File::open(list_file()) { Ok(f) => search((&fresh()[..]).chain(std::io::BufReader::with_capacity(1 << 16, f)), &q), Err(_) => search(&fresh()[..], &q) };
            // the list can be minutes old: what is gone since isn't offered
            let found = found.into_iter().filter(|(p, _)| Path::new(p).exists()).collect();
            if SEARCH.load(Relaxed) == me { say(Msg::Files { q: q.clone(), found, listing }); }
        };
        let age = std::fs::metadata(list_file()).ok().and_then(|m| m.modified().ok()).map(|t| t.elapsed().unwrap_or_default());
        let old = age.is_none_or(|a| a > STALE);
        answer(age.is_none());
        if !old || LISTING.swap(true, Relaxed) { return; }
        let made = unsafe {
            use windows::Win32::System::Threading::*;
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN); // last in line for the CPU and the disks
            let made = list(disks(), &list_file());
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
            made
        };
        LISTING.store(false, Relaxed);
        match made { Ok(()) => say(Msg::Listed), Err(e) => crate::log(&format!("files list: {e}")) }
    });
}
/// Nothing asked for is wanted any more.
pub fn forget() { SEARCH.fetch_add(1, Relaxed); }

// ---------- commands ----------

/// What it is that `line` opens in a window of its own, for Windows to open: (what, its arguments). None: a console
/// command, whose words come out in the panel.
fn opens(line: &str) -> Option<(String, String)> {
    use windows::Win32::Storage::FileSystem::{SearchPathW, FILE_FLAGS_AND_ATTRIBUTES};
    use windows::Win32::System::Registry::*;
    use windows::Win32::UI::Shell::*;
    let line = line.trim();
    let bare = line.trim_matches('"');
    if bare.contains("://") || bare.starts_with("shell:") || bare.starts_with("ms-settings:") || Path::new(bare).is_dir() { return Some((bare.into(), String::new())); }
    let (exe, rest) = match line.strip_prefix('"') { Some(r) => r.split_once('"')?, None => line.split_once(' ').unwrap_or((line, "")) };
    let rest = rest.trim().to_owned();
    let mut buf = [0u16; 1024];
    let n = unsafe { SearchPathW(None, &HSTRING::from(exe), w!(".exe"), Some(&mut buf), None) } as usize;
    if n > 0 && n < buf.len() {
        // a program with windows has a version in the high word; a console one, 0
        let kind = unsafe { SHGetFileInfoW(PCWSTR(buf.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(0), None, 0, SHGFI_EXETYPE) };
        return (kind >> 16 != 0).then(|| (String::from_utf16_lossy(&buf[..n]), rest));
    }
    // "chrome", "winword": known to Windows' Run box, not in the PATH
    let name = HSTRING::from(format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}.exe", exe.trim_end_matches(".exe")));
    let known = |root| unsafe { let mut k = HKEY::default(); RegOpenKeyExW(root, &name, 0, KEY_READ, &mut k).is_ok() && RegCloseKey(k).is_ok() };
    (!exe.contains('\\') && (known(HKEY_CURRENT_USER) || known(HKEY_LOCAL_MACHINE))).then(|| (exe.into(), rest))
}
/// A console's bytes: its own code page, unless they are UTF-8.
fn text(b: &[u8]) -> String {
    use windows::Win32::Globalization::*;
    if let Ok(t) = std::str::from_utf8(b) { return t.into(); }
    let mut w = vec![0u16; b.len()];
    let n = unsafe { MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w)) } as usize;
    String::from_utf16_lossy(&w[..n])
}

pub const LINES: usize = 300;
#[derive(Debug)]
pub struct Run {
    pub id: u32,
    pub cmd: String,
    pub lines: std::collections::VecDeque<String>,
    /// lines let go above the ones kept
    pub gone: usize,
    /// how it ended; None: still running
    pub code: Option<i32>,
    pub stopped: bool,
    pid: u32,
}
impl Run {
    pub fn add(&mut self, new: Vec<String>) {
        self.lines.extend(new);
        while self.lines.len() > LINES { self.lines.pop_front(); self.gone += 1; }
    }
    /// Esc: the command and whatever it started.
    pub fn stop(&mut self) {
        use std::os::windows::process::CommandExt;
        if self.code.is_none() { self.stopped = true; let _ = std::process::Command::new("taskkill.exe").args(["/T", "/F", "/PID", &self.pid.to_string()]).creation_flags(NO_WINDOW).spawn(); }
    }
}
const NO_WINDOW: u32 = 0x0800_0000;

/// Runs `line` as typed at a command prompt in the user's folder, without a window. Err: Windows opens it itself, with
/// these arguments, or why it can't run.
pub fn run(line: &str) -> std::result::Result<Run, std::result::Result<(String, String), String>> {
    use std::os::windows::process::CommandExt;
    use std::process::*;
    static ID: AtomicU32 = AtomicU32::new(0);
    if let Some(o) = opens(line) { return Err(Ok(o)); }
    let id = ID.fetch_add(1, Relaxed) + 1;
    let mut child = Command::new("cmd.exe").raw_arg(format!("/d /s /c \"{line}\"")).current_dir(std::env::var("USERPROFILE").unwrap_or_default())
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn().map_err(|e| Err(e.to_string()))?;
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(256);
    let pipe = |mut r: Box<dyn Read + Send>| { let tx = tx.clone(); spawn("start-pipe", move || { let mut b = [0u8; 4096]; while let Ok(n @ 1..) = r.read(&mut b) { if tx.send(b[..n].to_vec()).is_err() { break; } } }); };
    if let Some(o) = child.stdout.take() { pipe(Box::new(o)); }
    if let Some(e) = child.stderr.take() { pipe(Box::new(e)); }
    drop(tx);
    spawn("start-run", move || {
        let (mut rest, mut done, mut ended): (Vec<u8>, Option<i32>, Option<Instant>) = (vec![], None, None);
        loop {
            // what came in a tenth of a second goes to the panel together
            let (mut open, till) = (true, Instant::now() + Duration::from_millis(100));
            loop {
                match rx.recv_timeout(till.saturating_duration_since(Instant::now())) {
                    Ok(b) => { rest.extend(b); if rest.len() > 1 << 20 { break; } }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                    Err(_) => { open = false; break; }
                }
            }
            if done.is_none() { if let Ok(Some(s)) = child.try_wait() { done = Some(s.code().unwrap_or(-1)); ended = Some(Instant::now()); } }
            // a program it left open keeps the pipe: the command itself is over
            let over = done.is_some() && (!open || ended.is_some_and(|t| t.elapsed() > Duration::from_millis(400)));
            let cut = if over || rest.len() > 1 << 20 { rest.len() } else { rest.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1) };
            let mut lines: Vec<String> = text(&rest.drain(..cut).collect::<Vec<_>>()).lines().rev().take(LINES).map(tidy).collect();
            lines.reverse();
            if over || !lines.is_empty() { say(Msg::Ran { id, lines, code: done.filter(|_| over) }); }
            if over { return; }
            if !open { std::thread::sleep(Duration::from_millis(100)); }
        }
    });
    Ok(Run { id, cmd: line.into(), lines: Default::default(), gone: 0, code: None, stopped: false, pid })
}
/// A line as a console would leave it: after its last carriage return, tabs as spaces, no colour codes.
fn tidy(l: &str) -> String {
    let l = l.trim_end().rsplit('\r').next().unwrap_or("");
    let (mut out, mut it) = (String::new(), l.chars().peekable());
    while let Some(c) = it.next() {
        match c {
            '\x1b' => { if it.next_if_eq(&'[').is_some() { for c in it.by_ref() { if ('@'..='~').contains(&c) { break; } } } }
            '\t' => out.push_str(&" ".repeat(8 - out.chars().count() % 8)),
            c if c.is_control() => {}
            c => out.push(c),
        }
        if out.len() > 1000 { break; } // far past the panel's width
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums_as_written_in_brazil() {
        let c = |q: &str| calc(q).map(|v| number(v, true));
        for (q, a) in [("2+3*4", "14"), ("(2+3)*4", "20"), ("12,5 x 2", "25"), ("1.500 * 2", "3.000"), ("1.234.567,5+0,5", "1.234.568"), ("0.125*2", "0,25"), ("1.5+1.5", "3"),
            ("0,1+0,2", "0,3"), ("10% de 250", "25"), ("250 + 10%", "275"), ("250-10%", "225"), ("50%", "0,5"), ("-2^2", "-4"), ("2^3^2", "512"), ("10/4 =", "2,5"), ("100 ÷ 3", "33,3333333333"), ("5-5", "0"), ("2*-3", "-6"), ("1/3*3", "1")] {
            assert_eq!(c(q).as_deref(), Some(a), "{q}");
        }
        for q in ["", "42", "-5", "1.500", "7-zip", "5/0", "2+", "(2+3", "2 3", "photoshop", "c++", "1,2,3+1", "x", "50 de"] { assert_eq!(c(q), None, "{q}"); }
        assert_eq!(calc(&"(".repeat(5000)), None);
        assert_eq!(number(1234567.5, false), "1234567,5");
    }

    #[test]
    fn files_are_listed_and_found() {
        let d = std::env::temp_dir().join(format!("omega-list-{}", std::process::id()));
        for x in ["Relatórios/node_modules", "AppData", "fotos"] { std::fs::create_dir_all(d.join(x)).unwrap(); }
        for p in ["Relatórios/Relatório final 2026.docx", "Relatórios/node_modules/relatorio.js", "AppData/relatorio.log", "fotos/meu relatorio.png", "fotos/prerelatorio.png"] { std::fs::write(d.join(p), "x").unwrap(); }
        list(vec![d.clone()], &d.join("l.txt")).unwrap();
        let t = std::fs::read_to_string(d.join("l.txt")).unwrap();
        let f = |q: &str| search(t.as_bytes(), q).into_iter().map(|(p, dir)| (p[d.to_str().unwrap().len() + 1..].to_owned(), dir)).collect::<Vec<_>>();
        let r = f("relatorio");
        assert_eq!(r.len(), 4, "{r:?}");
        assert!(r[..2].contains(&("Relatórios".into(), true)) && r[..2].contains(&(r"Relatórios\Relatório final 2026.docx".into(), false)), "{r:?}");
        assert_eq!(r[2..], [(r"fotos\meu relatorio.png".into(), false), (r"fotos\prerelatorio.png".into(), false)]);
        assert_eq!(f("2026 final"), [(r"Relatórios\Relatório final 2026.docx".into(), false)]);
        let mut top = vec![];
        names(vec![d.join("fotos")], false, &mut top).unwrap();
        assert_eq!(search((&top[..]).chain(t.as_bytes()), "prerelatorio").len(), 1, "seen twice, offered once");
        assert!(f("  ").is_empty() && f("nada").is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_window_opens_and_a_console_command_answers() {
        assert!(opens("notepad.exe").is_some_and(|o| o.0.to_lowercase().ends_with(r"\notepad.exe")));
        assert_eq!(opens("notepad a b.txt").unwrap().1, "a b.txt");
        assert_eq!(opens(r"C:\Users"), Some((r"C:\Users".into(), String::new())));
        for c in ["ipconfig /all", "dir", "echo oi", "nada-disso", ""] { assert_eq!(opens(c), None, "{c}"); }
        assert_eq!([tidy("10%\r50%\r100%"), tidy("a\tb"), tidy("\x1b[32mok\x1b[0m  ")], ["100%", "a       b", "ok"]);
        assert_eq!(text(&[b'a', 0x87, b'o']), "aço"); // the same in code pages 850 (Brazil) and 437 (English, GitHub's)
    }

    /// Lists this PC's disks for real: how long it takes, how big it is, how fast a search is. Writes to OMEGA_LIST
    #[test]
    #[ignore]
    fn live_list() {
        let out = PathBuf::from(std::env::var("OMEGA_LIST").unwrap());
        let t = Instant::now();
        list(disks(), &out).unwrap();
        println!("listed {:?} in {:?}, {} KB, {} lines", disks(), t.elapsed(), std::fs::metadata(&out).unwrap().len() >> 10, std::fs::read_to_string(&out).unwrap().lines().count());
        for q in ["a", "omega", "relatorio final", "png"] { let t = Instant::now(); let n = search(std::io::BufReader::with_capacity(1 << 16, std::fs::File::open(&out).unwrap()), q).len(); println!("{q}: {n} in {:?}", t.elapsed()); }
    }
}
