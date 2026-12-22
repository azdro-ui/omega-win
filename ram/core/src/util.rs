// Time, number formatting (the C# invariant formats, so logs and journals read the same), log/events/actions, policy switches.
use crate::ffi::*;
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

pub fn home() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".omega").join("ram") }
pub fn hf(name: &str) -> PathBuf { home().join(name) }

// ---------------------------------------------------------------- time: FILETIME (UTC, 100 ns since 1601) everywhere
pub type Ft = u64;
pub const MIN: Ft = 0;
pub fn now() -> Ft { let mut f = FILETIME::default(); unsafe { GetSystemTimeAsFileTime(&mut f) }; ((f.hi as u64) << 32) | f.lo as u64 }
pub fn secs(a: Ft, b: Ft) -> f64 { (a as i64 - b as i64) as f64 / 1e7 }
pub fn mins(a: Ft, b: Ft) -> f64 { secs(a, b) / 60.0 }
pub fn add_secs(a: Ft, s: f64) -> Ft { (a as i64 + (s * 1e7) as i64) as Ft }
fn split(f: Ft) -> FILETIME { FILETIME { lo: f as u32, hi: (f >> 32) as u32 } }
fn join(f: FILETIME) -> Ft { ((f.hi as u64) << 32) | f.lo as u64 }
pub fn to_local(f: Ft) -> Ft { let mut l = FILETIME::default(); unsafe { FileTimeToLocalFileTime(&split(f), &mut l) }; join(l) }
/// = .NET DateTime.FromFileTime(f).Ticks: what the C# journals (lowered/contained/frozen.txt) store as a process start time
pub fn net_ticks(f: Ft) -> i64 { if f == 0 { 0 } else { to_local(f) as i64 + 504_911_232_000_000_000 } }
pub fn local_st(f: Ft) -> SYSTEMTIME { let mut st = SYSTEMTIME::default(); unsafe { FileTimeToSystemTime(&split(to_local(f)), &mut st) }; st }
/// yyyy MM dd HH mm ss tokens, as the C# format strings used
pub fn fmt_time(f: Ft, pat: &str) -> String {
    let t = local_st(f);
    pat.replace("yyyy", &format!("{:04}", t.year)).replace("MM", &format!("{:02}", t.month)).replace("dd", &format!("{:02}", t.day))
        .replace("HH", &format!("{:02}", t.hour)).replace("mm", &format!("{:02}", t.minute)).replace("ss", &format!("{:02}", t.second))
}
pub fn fmt_s(f: Ft) -> String { fmt_time(f, "yyyy-MM-ddTHH:mm:ss") }
/// parses the "s" format (local time) back to a FILETIME; MIN if it does not parse
pub fn parse_s(s: &str) -> Ft {
    let n: Vec<u16> = s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
    if n.len() < 6 { return MIN; }
    let st = SYSTEMTIME { year: n[0], month: n[1], dow: 0, day: n[2], hour: n[3], minute: n[4], second: n[5], ms: 0 };
    let (mut l, mut u) = (FILETIME::default(), FILETIME::default());
    unsafe { if SystemTimeToFileTime(&st, &mut l) == 0 || LocalFileTimeToFileTime(&l, &mut u) == 0 { return MIN; } }
    join(u)
}

// ---------------------------------------------------------------- invariant number formats ("N0", "N1", "P0" of .NET)
pub fn n(v: f64, dec: usize) -> String {
    let s = format!("{:.*}", dec, v.abs());
    let (int, frac) = match s.find('.') { Some(i) => (&s[..i], &s[i..]), None => (&s[..], "") };
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() { if i > 0 && (int.len() - i) % 3 == 0 { out.push(','); } out.push(c); }
    format!("{}{}{}", if v < 0.0 && s.chars().any(|c| c != '0' && c != '.') { "-" } else { "" }, out, frac)
}
pub fn p0(v: f64) -> String { format!("{} %", n(v * 100.0, 0)) }
pub fn gb(b: f64) -> f64 { b / 1073741824.0 }
pub fn mb(b: f64) -> f64 { b / 1048576.0 }
pub fn j(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"") }
pub fn eq_ic(a: &str, b: &str) -> bool { a.eq_ignore_ascii_case(b) }

/// drive letter of an NT path (\device\harddiskvolume5\games\x.exe -> 'D'), via the DOS device names
pub fn nt_drive(path: &str) -> Option<char> {
    #[link(name = "kernel32")] unsafe extern "system" { fn QueryDosDeviceW(name: *const u16, target: *mut u16, max: u32) -> u32; }
    let p = path.to_lowercase();
    for c in 'C'..='Z' {
        let mut buf = vec![0u16; 512];
        let k = unsafe { QueryDosDeviceW(crate::ffi::wide(&format!("{}:", c)).as_ptr(), buf.as_mut_ptr(), 512) } as usize;
        if k == 0 { continue; }
        let dev = String::from_utf16_lossy(&buf[..buf[..k].iter().position(|x| *x == 0).unwrap_or(k)]).to_lowercase();
        if !dev.is_empty() && p.starts_with(&format!("{}\\", dev)) { return Some(c); }
    }
    None
}

// ---------------------------------------------------------------- log, island events, actions
static LOG_LOCK: Mutex<()> = Mutex::new(());
pub fn append(path: &PathBuf, text: &str) -> bool {
    OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| f.write_all(text.as_bytes())).is_ok()
}
pub fn log(line: &str) {
    let _g = LOG_LOCK.lock();
    let f = hf("log.txt");
    if fs::metadata(&f).map(|m| m.len() > 1 << 20).unwrap_or(false) { let _ = fs::copy(&f, hf("log.txt.1")); let _ = fs::remove_file(&f); }
    append(&f, &format!("{} {}\r\n", fmt_time(now(), "yyyy-MM-dd HH:mm:ss"), line));
}
pub fn emit(level: &str, title: &str, sub: &str) {
    let f = hf("events.jsonl");
    if fs::metadata(&f).map(|m| m.len() > 65536).unwrap_or(false) { let _ = fs::remove_file(&f); }
    let q = |v: &str| v.replace('\\', "\\\\").replace('"', "'");
    append(&f, &format!("{{\"type\":\"ram\",\"level\":\"{}\",\"title\":\"{}\",\"sub\":\"{}\"}}\n", q(level), q(title), q(sub)));
}
pub static ACTIONS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
pub fn act(at: Ft, msg: &str) {
    log(msg);
    append(&hf("decisions.log"), &format!("{} [ação] {}\r\n", fmt_time(at, "yyyy-MM-dd HH:mm:ss"), msg));
    let mut a = ACTIONS.lock().unwrap(); a.push_front(format!("{} {}", fmt_time(at, "HH:mm"), msg)); a.truncate(8);
}

// ---------------------------------------------------------------- policy switches (policies.txt; all default on)
pub fn policy_on(p: &str) -> bool {
    if let Ok(t) = fs::read_to_string(hf("policies.txt")) {
        for l in t.lines() { if l.starts_with(&format!("{}=", p)) { return l.ends_with("=on"); } }
    }
    matches!(p, "p1" | "p2" | "p3" | "p4" | "p5" | "p6" | "p8")
}
pub fn set_policy(p: &str, on: bool) {
    let f = hf("policies.txt");
    let mut lines: Vec<String> = fs::read_to_string(&f).unwrap_or_default().lines().filter(|l| !l.starts_with(&format!("{}=", p))).map(String::from).collect();
    lines.push(format!("{}={}", p, if on { "on" } else { "off" }));
    let _ = fs::write(&f, lines.join("\r\n") + "\r\n");
    log(&format!("política {} -> {}", p, if on { "on" } else { "off" }));
}

/// runs one policy like the C# `try { ... } catch (Exception e) { Log(tag + e.Message); }`
pub fn guard<F: FnOnce()>(tag: &str, f: F) {
    if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        let m = e.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| e.downcast_ref::<String>().cloned()).unwrap_or_default();
        log(&format!("{}: {}", tag, m));
    }
}
