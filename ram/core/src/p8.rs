// P8 — the game's disk first (2026-12-22). With a game in front, background apps read and write at low I/O priority, so Windows
// serves the game's reads ahead of theirs. Measured on this PC, 64 KB reads while another program reads flat out: SATA SSD
// 9.2 ms -> 0.4 ms (alone 0.3), NVMe 1.7 -> 0.3; the background keeps ~60-130 MB/s under contention, and all of it otherwise.
// Back to normal the instant another window comes to the front (the P5 focus hook). Journal: io.txt (pid|start|previous),
// undone by the next engine start after a crash and by --thaw. Nothing persistent: a priority dies with its process.
// shortcut: Windows services and elevated programs can't be opened without admin, so they are left out; a SYSTEM task if they matter.
use crate::engine::*;
use crate::ffi::*;
use crate::procs;
use crate::util::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const IO_PRIORITY: i32 = 33;   // ProcessIoPriority: 0 very low, 1 low, 2 normal
const LOW: u32 = 1;
const NORMAL: u32 = 2;
/// recorders write the game's own video: never slowed
const RECORDERS: &[&str] = &["obs64", "obs32", "streamlabs obs", "streamlabs desktop", "medal", "medalencoder", "xsplit.core", "action", "bdcam", "gamebar", "gamebarftserver", "outplayed", "overwolf"];
pub fn journal() -> PathBuf { hf("io.txt") }

/// parts a game itself leans on: controllers (GameInput) and the Xbox services
const GAME_PARTS: &[&str] = &["gameinput", "xbox", "gamingservices", "omega-"];
pub fn slows(name: &str, kind: &str, path: &str) -> bool {
    let n = name.to_lowercase();
    matches!(kind, "navegador" | "dev" | "app" | "pesado") && !procs::protected(name) && !procs::has(RECORDERS, name) && !GAME_PARTS.iter().any(|x| n.starts_with(x))
        && !path.is_empty() && !path.contains(r"\windows\")   // Windows' own parts (Start, touch keyboard, search)
}
pub fn get(pid: u32) -> Option<u32> {
    let h = Proc::open(pid, PROCESS_QUERY_LIMITED)?; let mut v = 0u32;
    (unsafe { NtQueryInformationProcess(h.0, IO_PRIORITY, &mut v as *mut _ as _, 4, std::ptr::null_mut()) } == 0).then_some(v)
}
fn set(pid: u32, v: u32) -> bool {
    Proc::open(pid, PROCESS_SET_INFORMATION).is_some_and(|h| unsafe { NtSetInformationProcess(h.0, IO_PRIORITY, &v as *const _ as _, 4) } == 0)
}
/// only a process at normal priority is touched; never lowered without a journal line
pub fn lower(pid: u32, journal: &PathBuf) -> bool {
    if get(pid) != Some(NORMAL) { return false; }
    let ticks = procs::start_ticks(pid);
    ticks != 0 && append(journal, &format!("{}|{}|{}\r\n", pid, ticks, NORMAL)) && set(pid, LOW)
}
/// undo every line whose process is still the same one (PID + start time); deletes the journal
pub fn recover(journal: &Path) -> usize {
    let Ok(t) = std::fs::read_to_string(journal) else { return 0 };
    let k = t.lines().filter(|l| {
        let a: Vec<&str> = l.trim().split('|').collect(); if a.len() != 3 { return false; }
        let (Ok(pid), Ok(ticks), Ok(prev)) = (a[0].parse::<u32>(), a[1].parse::<i64>(), a[2].parse::<u32>()) else { return false };
        procs::start_ticks(pid) == ticks && set(pid, prev)
    }).count();
    let _ = std::fs::remove_file(journal); k
}

/// the game's PID while something is slowed (0 = nothing); the lock also keeps the engine's tick and the focus hook apart
static GAME: Mutex<u32> = Mutex::new(0);
fn undo(g: &mut u32, why: &str) { let k = recover(&journal()); *g = 0; act(now(), &format!("P8 devolveu o disco a {} processos — {}", k, why)); }
/// called by the focus hook: another window came to the front
pub fn on_foreground() {
    let mut g = GAME.lock().unwrap();
    if *g != 0 && procs::fg_pid() != *g { undo(&mut g, "saiu do jogo"); }
}
pub fn tick(s: &S, snap_tick: bool) {
    let mut g = GAME.lock().unwrap();
    let fpid = procs::fg_pid(); let path = procs::image_path(fpid);
    let name = Path::new(&path).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    if !policy_on("p8") || path.is_empty() || procs::classify(&name, &path) != "jogo" {
        if *g != 0 { undo(&mut g, if policy_on("p8") { "saiu do jogo" } else { "P8 desligada" }); }
        return;
    }
    let first = *g != fpid;
    if !first && !snap_tick { return; }   // while playing: apps opened since, with each process snapshot
    if first && *g != 0 { undo(&mut g, "outro jogo"); }
    *g = fpid;
    let (mut k, mut names) = (0, Vec::<&str>::new());
    for gr in s.groups.iter().filter(|x| slows(&x.name, x.kind, &x.pids.first().map(|p| procs::image_path(*p)).unwrap_or_default())) {
        let c = gr.pids.iter().filter(|p| **p != fpid && lower(**p, &journal())).count();
        if c > 0 { k += c; names.push(&gr.name); }
    }
    if k > 0 { act(s.at, &format!("P8 disco do jogo primeiro: {} processos em segundo plano no disco ({}) — {} em foco", k, names.iter().take(6).copied().collect::<Vec<_>>().join(", "), name)); }
}
