// P7 — working-set cap (experiment, 2026-12-04; OFF by default: "omega-ram.exe --policy p7 on"). When on, P6 caps an idle
// app's working set instead of emptying it: EmptyWorkingSet throws out hot and cold pages alike and the app faults its hot set
// straight back; a hard cap lets the kernel's own aging pick the victims (least recently used first). Lab (CompressLab cap,
// 1 GB app with 150 MB hot, 45 s of aging first): 2,795 hot faults vs 29,768 with EmptyWorkingSet for 84 % of the savings.
// The cap persists if the engine dies, so it is journaled (capped.txt, PID + start time) and released: at once when the app
// comes to the front (the P5 foreground hook), when it gets busy (> 1 % of a core), when P7 is switched off, and at the next
// engine start. Too tight (the app faults back > 50 MB/min) = cap x1.5; once that reaches its old size it is released and
// P6 leaves the app alone for 2 h.
use crate::ffi::*;
use crate::procs;
use crate::util::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub struct Cap { pub name: String, pub ticks: i64, pub cap: i64, pub was: i64, pub faults: u32 }
static CAPPED: Mutex<Option<HashMap<u32, Cap>>> = Mutex::new(None);
fn capped<R>(f: impl FnOnce(&mut HashMap<u32, Cap>) -> R) -> R { f(CAPPED.lock().unwrap().get_or_insert_with(HashMap::new)) }
pub fn journal() -> std::path::PathBuf { hf("capped.txt") }
fn save(m: &HashMap<u32, Cap>) {
    if m.is_empty() { let _ = std::fs::remove_file(journal()); return; }
    let _ = std::fs::write(journal(), m.iter().map(|(p, c)| format!("{}|{}|{}", p, c.ticks, c.cap)).collect::<Vec<_>>().join("\r\n") + "\r\n");
}
/// the cap a P6 target gets: 30 % of its private working set (the lab's 300 MB of 1 GB), never below 64 MB
pub fn first_cap(priv_ws: i64) -> i64 {
    let (pct, min_mb) = (crate::settings::num("/ram/p7_pct", 30.0) as i64, crate::settings::num("/ram/p7_min_mb", 64.0) as i64);
    (priv_ws * pct / 100).max(min_mb << 20)
}
/// faulting back faster than 50 MB/min = too tight: x1.5; None = release (it would be back to its old size)
pub fn adjust(cap: i64, was: i64, fault_mb_min: f64) -> Option<i64> { if fault_mb_min <= 50.0 { Some(cap) } else { let c = cap * 3 / 2; if c >= was { None } else { Some(c) } } }

/// hard maximum (QUOTA_LIMITS_HARDWS_MAX_ENABLE | MIN_DISABLE); the kernel trims down to it, oldest pages first
pub fn set_cap(pid: u32, cap: i64) -> bool {
    Proc::open(pid, PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED).map(|h| unsafe { SetProcessWorkingSetSizeEx(h.0, 1 << 20, cap as usize, 0x2 | 0x4) } != 0).unwrap_or(false)
}
/// back to Windows' normal soft limits (QUOTA_LIMITS_HARDWS_MAX_DISABLE | MIN_DISABLE)
pub fn clear_cap(pid: u32) -> bool {
    Proc::open(pid, PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED).map(|h| unsafe { SetProcessWorkingSetSizeEx(h.0, 1 << 20, 64 << 20, 0x2 | 0x8) } != 0).unwrap_or(false)
}
pub fn has_hard_cap(pid: u32) -> bool {
    let (mut a, mut b, mut f) = (0usize, 0usize, 0u32);
    Proc::open(pid, PROCESS_QUERY_LIMITED).map(|h| unsafe { GetProcessWorkingSetSizeEx(h.0, &mut a, &mut b, &mut f) } != 0 && f & 0x4 != 0).unwrap_or(false)
}

/// P6's action when P7 is on; journaled before anything else can go wrong
pub fn apply(p: &procs::P) -> bool {
    let ticks = net_ticks(p.create); let cap = first_cap(p.priv_ws);
    let ok = capped(|m| {
        m.insert(p.pid, Cap { name: p.name.clone(), ticks, cap, was: p.priv_ws, faults: p.faults }); save(m);
        if set_cap(p.pid, cap) { true } else { m.remove(&p.pid); save(m); false }
    });
    ok
}
pub fn is_capped(pid: u32) -> bool { capped(|m| m.contains_key(&pid)) }
pub fn count() -> usize { capped(|m| m.len()) }
/// foreground hook: the app the user switches to gets its memory back at once
pub fn release_if_capped(pid: u32) {
    let name = capped(|m| { let c = m.remove(&pid)?; save(m); Some(c.name) });
    if let Some(n) = name { clear_cap(pid); act(now(), &format!("P7 soltou o teto de {} — voltou ao primeiro plano", n)); }
}
pub fn release_all(why: &str) -> usize {
    let pids: Vec<(u32, i64)> = capped(|m| { let v = m.iter().map(|(p, c)| (*p, c.ticks)).collect(); m.clear(); save(m); v });
    let k = pids.iter().filter(|(p, t)| procs::start_ticks(*p) == *t && clear_cap(*p)).count();
    if k > 0 { act(now(), &format!("P7 soltou o teto de {} processos — {}", k, why)); }
    k
}
/// engine start: caps a dead engine left behind are released (same process only)
pub fn recover(file: &std::path::Path) -> usize {
    let Ok(t) = std::fs::read_to_string(file) else { return 0 };
    let mut k = 0;
    for l in t.lines() {
        let a: Vec<&str> = l.trim().split('|').collect(); if a.len() != 3 { continue; }
        let (Ok(pid), Ok(ticks)) = (a[0].parse::<u32>(), a[1].parse::<i64>()) else { continue };
        if procs::start_ticks(pid) == ticks && clear_cap(pid) { k += 1; }
    }
    let _ = std::fs::remove_file(file); k
}

/// once a minute from P6's tick: released if gone, in front, busy or P7 off; widened when it faults back too fast.
/// Returns the apps to leave alone for 2 h (cap grew back to their size).
pub fn maintain(snap: &[procs::P], prev_cpu: &HashMap<u32, (Ft, i64)>, front: &[u32], mins_: f64) -> Vec<String> {
    if !policy_on("p7") { release_all("P7 desligada"); return vec![]; }
    let mut give_up = vec![]; let mut notes = vec![];
    capped(|m| {
        let pids: Vec<u32> = m.keys().copied().collect();
        for pid in pids {
            let c = &m[&pid];
            let Some(p) = snap.iter().find(|p| p.pid == pid && net_ticks(p.create) == c.ticks) else { m.remove(&pid); continue };   // exited
            let busy = prev_cpu.get(&pid).is_some_and(|(cr, cpu)| *cr == p.create && (p.cpu - cpu) as f64 / 1e4 / mins_ > 600.0);
            if front.contains(&pid) || busy { clear_cap(pid); notes.push(format!("P7 soltou o teto de {} — {}", c.name, if busy { "ativo de novo" } else { "em primeiro plano" })); m.remove(&pid); continue; }
            let fault_mb = p.faults.wrapping_sub(c.faults) as f64 * 4096.0 / 1048576.0 / mins_;
            match adjust(c.cap, c.was, fault_mb) {
                Some(cap) if cap != c.cap => { set_cap(pid, cap); notes.push(format!("P7 alargou o teto de {} para {} MB (voltava {} MB/min)", c.name, n(mb(cap as f64), 0), n(fault_mb, 0))); let c = m.get_mut(&pid).unwrap(); c.cap = cap; c.faults = p.faults; }
                Some(_) => { m.get_mut(&pid).unwrap().faults = p.faults; }
                None => { clear_cap(pid); give_up.push(c.name.clone()); notes.push(format!("P7 soltou o teto de {}: precisa de toda a memória (voltava {} MB/min) — fica de fora por 2 h", c.name, n(fault_mb, 0))); m.remove(&pid); }
            }
        }
        save(m);
    });
    for x in notes { act(now(), &x); }
    give_up
}
