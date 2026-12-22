// P5 — Modo Console (port of Console.cs). With a game in front: freezes the approved background apps (NtSuspendProcess) and
// compresses them, and asks the SYSTEM task to pause services seen in the stutter logs. Why freeze: a running Opera put 1.1 of
// 3.35 GB back within 60 s after a trim (measured); frozen, it cannot fault its pages back. Thawed within milliseconds on
// alt-tab (an out-of-context WinEvent hook: nothing injected, the anti-cheat sees nothing), fully undone when the game closes;
// back in the game, refrozen after 3 s and only apps that grew back > 64 MB are recompressed.
// Safety: (1) nothing persistent changes — a reboot restores 100 %; (2) "omega-ram.exe --thaw" (Ctrl+Alt+Shift+End through
// Explorer, not this engine) resumes the journal AND any fully-suspended approved app; (3) frozen.txt (PID + start time) is
// resumed by the next engine start after a crash.
use crate::engine::*;
use crate::ffi::*;
use crate::procs::{self, has, UNTOUCHABLE};
use crate::util::*;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

pub const SERVICES_JOURNAL: &str = r"C:\ProgramData\Omega-Win\console-services.txt";
// the only processes ever frozen (user's list). Not Acrobat/Adobe NotificationClient: Store-packaged, Windows suspends them itself
pub const FREEZABLE: &[&str] = &["opera", "chrome", "msedge", "firefox", "brave", "vivaldi", "claude", "adobecollabsync", "ccxprocess", "creative cloud", "coresync",
    "adobe desktop service", "onedrive", "onedrive.sync.service", "googledrivefs", "epicgameslauncher", "epicwebhelper"];
const EPIC_LAUNCHER: &[&str] = &["epicgameslauncher", "epicwebhelper"];
/// the apps the console mode may freeze: the built-in list, plus/minus what was added/removed in the panel
pub fn freezable(name: &str) -> bool {
    !crate::settings::listed("/ram/freeze_remove", name) && (has(FREEZABLE, name) || crate::settings::listed("/ram/freeze_add", name))
}
pub fn frozen_file() -> std::path::PathBuf { hf("frozen.txt") }
fn skip_file() -> std::path::PathBuf { hf("console-skip.txt") }

pub fn should_freeze(name: &str, epic_game: bool, front: bool) -> bool {
    if front || !freezable(name) || procs::protected(name) || has(UNTOUCHABLE, name) { return false; }
    !(has(EPIC_LAUNCHER, name) && epic_game)   // an Epic game may talk to its launcher
}
/// Epic games can live anywhere (Rocket League here: D:\Games\rocketleague): the launcher's manifests decide
pub fn is_epic_game(game_path: &str, dirs: &[String]) -> bool { game_path.contains(r"\epic games\") || dirs.iter().any(|d| d.len() > 3 && game_path.contains(d.as_str())) }
pub fn epic_install_dirs() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests") else { return vec![] };
    rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "item")).filter_map(|e| {
        let t = std::fs::read_to_string(e.path()).ok()?; let v: serde_json::Value = serde_json::from_str(&t).ok()?;
        let d = v.get("InstallLocation")?.as_str()?.to_lowercase();
        let d = if d.len() > 2 && d.as_bytes()[1] == b':' { d[2..].to_string() } else { d };
        Some(format!("{}\\", d.trim_end_matches('\\')))
    }).collect()
}
pub fn regrew(ws_now: i64, ws_after_trim: i64) -> bool { ws_now - ws_after_trim > 64 << 20 }

/// suspend one process, journal it first-thing, then optionally compress it
pub fn freeze_one(pid: u32, trim: bool, journal: &Path) -> bool {
    let ticks = procs::start_ticks(pid); if ticks == 0 { return false; }
    let Some(h) = Proc::open(pid, PROCESS_SUSPEND_RESUME | PROCESS_QUERY_LIMITED | PROCESS_SET_QUOTA) else { return false };
    if unsafe { NtSuspendProcess(h.0) } != 0 { return false; }
    if !append(&journal.to_path_buf(), &format!("{}|{}\r\n", pid, ticks)) { unsafe { NtResumeProcess(h.0) }; return false; }   // never frozen without a journal line
    if trim { unsafe { K32EmptyWorkingSet(h.0) }; }
    true
}
/// resume every journal line whose PID still belongs to the same process; deletes the journal
pub fn thaw_journal(journal: &Path) -> usize {
    let Ok(t) = std::fs::read_to_string(journal) else { return 0 };
    let mut cnt = 0;
    for l in t.lines() {
        let a: Vec<&str> = l.trim().split('|').collect(); if a.len() != 2 { continue; }
        let (Ok(pid), Ok(ticks)) = (a[0].parse::<u32>(), a[1].parse::<i64>()) else { continue };
        if procs::start_ticks(pid) != ticks { continue; }
        if let Some(h) = Proc::open(pid, PROCESS_SUSPEND_RESUME) { if unsafe { NtResumeProcess(h.0) } == 0 { cnt += 1; } }
    }
    let _ = std::fs::remove_file(journal); cnt
}
/// emergency fallback when the journal is lost: any approved app with every thread suspended gets resumed
pub fn thaw_stragglers() -> usize {
    let mut cnt = 0;
    for p in procs::snapshot().iter().filter(|p| freezable(&p.name) && procs::all_suspended(p)) {
        let Some(h) = Proc::open(p.pid, PROCESS_SUSPEND_RESUME) else { continue };
        for _ in 0..5 { unsafe { NtResumeProcess(h.0) }; if !procs::snapshot().iter().any(|x| x.pid == p.pid && procs::all_suspended(x)) { break; } }
        cnt += 1;
    }
    cnt
}
pub fn run_task(name: &str) {
    if let Err(e) = std::process::Command::new("schtasks.exe").args(["/run", "/tn", name]).creation_flags(0x08000000).stdout(std::process::Stdio::null()).spawn() { log(&format!("P5 tarefa {}: {}", name, e)); }
}
/// --thaw: the emergency exit; works with the engine dead, hung or alive
pub fn thaw_command() -> i32 {
    let _ = std::fs::write(skip_file(), fmt_s(now()));   // an alive engine stops freezing until this game closes
    let (a, b) = (thaw_journal(&frozen_file()), thaw_stragglers());
    crate::p7::recover(&crate::p7::journal());   // P7 caps too: the emergency exit undoes everything the engine holds
    crate::p8::recover(&crate::p8::journal());
    run_task("Omega-Win Console OFF");
    let msg = format!("saída de emergência: {} processos do diário + {} encontrados congelados foram retomados; serviços religados", a, b);
    log(&format!("P5 {}", msg)); emit("warn", "Modo Console desligado", &format!("{} apps descongelados · serviços religados", a + b));
    println!("{}", msg); 0
}

#[derive(Default)]
struct Con { frozen: HashMap<u32, i64>, trimmed_ws: HashMap<u32, i64>, game: String, front_since: Ft, services_paused: bool }
static CON: Mutex<Option<Con>> = Mutex::new(None);
static GAME_PID: AtomicU32 = AtomicU32::new(0);
fn con<R>(f: impl FnOnce(&mut Con) -> R) -> R { f(CON.lock().unwrap().get_or_insert_with(Default::default)) }
pub fn frozen_count() -> usize { con(|c| c.frozen.len()) }
fn thaw(c: &mut Con, why: &str) { let k = thaw_journal(&frozen_file()); c.frozen.clear(); act(now(), &format!("P5 descongelou {} processos — {}", k, why)); }
fn resume_services(c: &mut Con) { run_task("Omega-Win Console OFF"); c.services_paused = false; }
fn ws_of(pid: u32) -> i64 {
    let Some(h) = Proc::open(pid, PROCESS_QUERY_LIMITED) else { return 0 };
    let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    if unsafe { K32GetProcessMemoryInfo(h.0, &mut m, m.cb) } != 0 { m.ws as i64 } else { 0 }
}

// alt-tab watcher: EVENT_SYSTEM_FOREGROUND, out of context (WINEVENT_OUTOFCONTEXT | SKIPOWNPROCESS), delivered inside GetMessage
unsafe extern "system" fn on_foreground(_: HANDLE, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut pid = 0; unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    guard("P7 foco", || crate::p7::release_if_capped(pid));   // the app you switch to gets its memory back before it paints
    guard("P8 foco", crate::p8::on_foreground);
    let g = GAME_PID.load(Ordering::SeqCst); if g == 0 || pid == g { return; }
    guard("P5 alt-tab", || con(|c| if !c.frozen.is_empty() && procs::fg_pid() != g { thaw(c, "saiu do jogo (alt-tab, na hora)"); }));
}
pub fn start_foreground_watch() {
    std::thread::Builder::new().name("P5 alt-tab".into()).spawn(|| unsafe {
        if SetWinEventHook(3, 3, std::ptr::null_mut(), on_foreground, 0, 0, 0x0002).is_null() { log("P5: gancho de foco falhou; alt-tab volta a depender do tique de 2 s"); return; }
        let mut m: MSG = std::mem::zeroed(); while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {}
    }).ok();
}
/// engine start: anything a crashed engine left frozen is resumed; paused services come back
pub fn recover() {
    let k = thaw_journal(&frozen_file());
    if k > 0 { log(&format!("recuperação: {} processos congelados pela P5 antes de uma parada foram retomados", k)); }
    if Path::new(SERVICES_JOURNAL).exists() { run_task("Omega-Win Console OFF"); log("recuperação: serviços pausados pela P5 religados"); }
}

pub fn tick(e: &mut Engine, s: &S) {
    // the live foreground, not s.front_kind (stale up to 30 s in game)
    let fpid = procs::fg_pid(); let fpath = procs::image_path(fpid);
    let fname = Path::new(&fpath).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    let on = policy_on("p5"); let game_front = !fpath.is_empty() && procs::classify(&fname, &fpath) == "jogo";
    let mut skip = skip_file().exists();
    let mut c = CON.lock().unwrap(); let c = c.get_or_insert_with(Default::default);
    if game_front {
        if !eq_ic(&fname, &c.game) { c.game = fname.clone(); c.trimmed_ws.clear(); c.front_since = s.at; } else if c.front_since == MIN { c.front_since = s.at; }
        GAME_PID.store(fpid, Ordering::SeqCst);
    } else { c.front_since = MIN; }
    if c.game.is_empty() && skip { let _ = std::fs::remove_file(skip_file()); skip = false; }   // emergency exit with no game: nothing to hold off

    let alive = !c.game.is_empty() && groups_of(s, &c.game).is_some();
    if !c.game.is_empty() && !alive && !game_front {
        let g = c.game.clone();
        if !c.frozen.is_empty() { thaw(c, &format!("{} fechou", g)); }
        if c.services_paused { resume_services(c); act(s.at, &format!("P5 religou os serviços pausados — {} fechou", g)); }
        c.game.clear(); GAME_PID.store(0, Ordering::SeqCst); c.trimmed_ws.clear(); if skip { let _ = std::fs::remove_file(skip_file()); }
        return;
    }
    if !on || skip || !game_front {
        if !c.frozen.is_empty() { thaw(c, if !on { "P5 desligada" } else if skip { "saída de emergência" } else { "saiu do jogo (alt-tab)" }); }
        if (!on || skip) && c.services_paused { resume_services(c); }   // alt-tab keeps services paused: the game is still running
        return;
    }
    // first entry: 10 s for loading; back from alt-tab: 3 s
    if secs(s.at, c.front_since) < if c.trimmed_ws.is_empty() { crate::settings::num("/ram/console_delay_s", 10.0) } else { 3.0 } { return; }
    if !c.services_paused { run_task("Omega-Win Console ON"); c.services_paused = true; }
    if !c.frozen.is_empty() { return; }

    let epic = is_epic_game(&fpath, &epic_install_dirs());
    let (mut names, mut freed, mut squeezed) = (Vec::<String>::new(), 0i64, 0);
    for p in procs::snapshot() {
        if procs::fg_pid() != fpid { break; }   // alt-tab mid-freeze: stop; the watcher thaws what was done
        if !should_freeze(&p.name, epic, p.pid == fpid) { continue; }
        let trim = c.trimmed_ws.get(&p.pid).is_none_or(|after| regrew(p.ws, *after));
        if trim { e.snap_before_trim(p.pid, net_ticks(p.create), &p.name); }   // P4 brings it back after the game
        if !freeze_one(p.pid, trim, &frozen_file()) { continue; }
        c.frozen.insert(p.pid, 1); if !names.contains(&p.name) { names.push(p.name.clone()); }
        if trim { let after = ws_of(p.pid); c.trimmed_ws.insert(p.pid, after); freed += (p.ws - after).max(0); squeezed += 1; }
    }
    if !c.frozen.is_empty() {
        act(s.at, &format!("P5 Modo Console: {} processos congelados ({}), {} tirados da memória ativa ({} MB; o ganho real vem no 'efeito real' 30 s depois) — {} em foco",
            c.frozen.len(), names.iter().take(6).cloned().collect::<Vec<_>>().join(", "), squeezed, n((freed >> 20) as f64, 0), c.game));
    }
    if squeezed > 0 { e.note_effect("P5", s); }
    e.groups_at = MIN;   // refresh the snapshot to show the effect
}
