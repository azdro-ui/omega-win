// P1 pre-compression + P2 memory priority (port of OmegaRam.cs).
// P1 lab (ram\lab\run-p1-ab.ps1): loading 4 GB with a 3 GB idle app present -> max stall 1440/300 ms and 12 stalls > 50 ms
// reactive, vs 31/4.8 ms and 0 with the idle app pre-compressed; cost: that app takes 2-3 s to wake up. So: only apps idle
// 15+ min, only when a game/heavy app takes the foreground or a shortage is forecast, never voice/music, dev tools, Omega's
// own widgets, system or anti-cheat; once per app per 30 min.
// P2 lab (run-p2-ab.ps1, background reading 9 GB): the "game" re-reading 1.5 GB took 3.15 s at normal priority vs 0.19 s with
// the background at LOW memory priority. Restored 60 s after the heavy app leaves the front (a Valorant alt-tab restored and
// re-lowered ~63 processes 3x in 35 min), at once if it closed or P2 was switched off. Journal: lowered.txt.
use crate::engine::*;
use crate::ffi::*;
use crate::procs::{self, TRIMMABLE};
use crate::util::*;
use std::collections::HashSet;

pub struct TabCpu { pub name: String, pub start: i64, pub ws: i64, pub trimmed_ws: i64, pub cpu: f64, pub last_at: Ft, pub active_at: Ft, pub trimmed_at: Ft, pub rebound: bool }
/// minutes without real CPU activity (> 300 ms per minute); a new or reused PID starts as active
pub fn tab_idle_min(d: &mut std::collections::HashMap<u32, TabCpu>, pid: u32, start: i64, cpu_ms: f64, now: Ft) -> f64 {
    match d.get_mut(&pid) {
        Some(t) if t.start == start => {
            let m = mins(now, t.last_at).max(1e-3);
            if (cpu_ms - t.cpu) / m > 300.0 { t.active_at = now; }
            t.cpu = cpu_ms; t.last_at = now; mins(now, t.active_at)
        }
        _ => { d.insert(pid, TabCpu { name: String::new(), start, ws: 0, trimmed_ws: 0, cpu: cpu_ms, last_at: now, active_at: now, trimmed_at: MIN, rebound: false }); 0.0 }
    }
}
/// a trimmed tab that pulled more than half back within 10 min is never trimmed again (its JS GC walks the whole heap)
pub fn rebounded(trimmed: i64, now_ws: i64, min_since: f64) -> bool { min_since <= 10.0 && now_ws > trimmed / 2 }

/// a game/heavy app that just appeared and, by its learned peak, will need more than is available now
pub fn predict_launch(e: &Engine, groups: &[Group], seen: &HashSet<String>, avail: f64) -> Option<String> {
    for g in groups {
        if seen.contains(&g.name.to_lowercase()) || (g.kind != "jogo" && g.kind != "pesado") { continue; }
        if let Some(ai) = e.apps.get(&g.name.to_lowercase()) {
            if ai.peak_private as f64 > avail - 1e9 && ai.peak_private as f64 > 1.5e9 {
                return Some(format!("{} abrindo; costuma usar {} GB e há {} GB livres", g.name, n(gb(ai.peak_private as f64), 1), n(gb(avail), 1)));
            }
        }
    }
    None
}

impl Engine {
    pub fn track_tabs(&mut self, s: &S) {
        if secs(s.at, self.tabs_at) < 60.0 { return; } self.tabs_at = s.at;
        let snap = procs::snapshot(); let mut alive = HashSet::new();
        for g in s.groups.iter().filter(|g| g.kind == "navegador" && !procs::protected(&g.name)) {
            for p in snap.iter().filter(|p| eq_ic(&p.name, &g.name)) {
                let start = net_ticks(p.create);
                tab_idle_min(&mut self.tabs, p.pid, start, p.cpu as f64 / 1e4, s.at);
                let t = self.tabs.get_mut(&p.pid).unwrap(); t.name = g.name.clone(); t.ws = p.ws; alive.insert(p.pid);
                if t.trimmed_ws > 0 {
                    let since = mins(s.at, t.trimmed_at);
                    if rebounded(t.trimmed_ws, t.ws, since) {
                        t.rebound = true; t.trimmed_ws = 0;
                        act(s.at, &format!("P1 aprendeu: um processo de {} recarregou {} MB em {} min após ser comprimido — não será mais comprimido", g.name, n((t.ws >> 20) as f64, 0), n(since.ceil(), 0)));
                    } else if since > 10.0 { t.trimmed_ws = 0; }   // stayed compressed: a good target
                }
            }
        }
        self.tabs.retain(|k, _| alive.contains(k)); self.last_tab_trim.retain(|k, _| alive.contains(k));
    }

    pub fn policy_p1(&mut self, s: &S) {
        if !policy_on("p1") { return; }
        let mut predicted = None;
        if s.at == self.groups_at {
            if self.seen_init { predicted = predict_launch(self, &s.groups, &self.seen, s.avail); }
            self.seen = s.groups.iter().map(|g| g.name.to_lowercase()).collect(); self.seen_init = true;
        }
        let heavy_now = s.front_kind == "jogo" || s.front_kind == "pesado";
        if crate::brain::BRAIN_FORCE.swap(false, std::sync::atomic::Ordering::SeqCst) { predicted = predicted.or(Some("cérebro: jogo sensível a paginação abrindo".into())); }
        let heavy_arrived = (heavy_now && self.last_front_kind != s.front_kind) || predicted.is_some(); self.last_front_kind = s.front_kind;
        let shortage = s.forecast_avail < 1.2e9 && s.pressure >= 55 && mins(s.at, self.last_pressure_trim) >= 10.0;
        if !heavy_arrived && !shortage { return; }
        if shortage { self.last_pressure_trim = s.at; }
        let trigger = predicted.clone().unwrap_or_else(|| if heavy_arrived { format!("{} em foco", s.front) } else { "falta de memória prevista".into() });
        let targets: Vec<Group> = s.groups.iter().filter(|g| TRIMMABLE.contains(&g.kind) && !g.front && g.idle_min >= crate::settings::num("/ram/p1_idle_min", 15.0) && g.ws > 200 << 20 && !procs::protected(&g.name)
            && !self.last_trim.get(&g.name.to_lowercase()).is_some_and(|t| mins(s.at, *t) < 30.0)).cloned().collect();
        let snap = procs::snapshot();
        for g in &targets {
            let (mut ok, mut cnt) = (0, 0);
            for p in snap.iter().filter(|p| eq_ic(&p.name, &g.name)) {
                cnt += 1; self.snap_before_trim(p.pid, net_ticks(p.create), &g.name);   // P4: what was resident, to bring back after the game
                if procs::empty_ws(p.pid) { ok += 1; }
            }
            self.last_trim.insert(g.name.to_lowercase(), s.at);
            act(s.at, &format!("P1 comprimiu {} ({} MB em RAM, {} min sem foco, {}/{} processos) — gatilho: {}", g.name, n((g.ws >> 20) as f64, 0), g.idle_min.min(9999.0) as i64, ok, cnt, trigger));
        }
        let whole: HashSet<String> = targets.iter().map(|g| g.name.to_lowercase()).collect();
        let tab_t: Vec<u32> = self.tabs.iter().filter(|(k, t)| !t.name.is_empty() && !t.rebound && !whole.contains(&t.name.to_lowercase()) && t.ws > 150 << 20
            && mins(s.at, t.active_at) >= 10.0 && !self.last_tab_trim.get(k).is_some_and(|x| mins(s.at, *x) < 30.0)).map(|(k, _)| *k).collect();
        let (mut tab_ok, mut tab_ws, mut names) = (0, 0i64, vec![]);
        for pid in tab_t {
            self.last_tab_trim.insert(pid, s.at);
            let (name, start) = { let t = &self.tabs[&pid]; (t.name.clone(), t.start) };
            self.snap_before_trim(pid, start, &name);
            if procs::empty_ws(pid) {
                let t = self.tabs.get_mut(&pid).unwrap(); tab_ok += 1; tab_ws += t.ws; t.trimmed_ws = t.ws; t.trimmed_at = s.at;
                if !names.contains(&name) { names.push(name); }
            }
        }
        if tab_ok > 0 { act(s.at, &format!("P1 comprimiu {} abas/processos ociosos de {} ({} MB em RAM, sem CPU há 10+ min; continuam abertos) — gatilho: {}", tab_ok, names.join(", "), n((tab_ws >> 20) as f64, 0), trigger)); }
        if !targets.is_empty() || tab_ok > 0 { self.groups_at = MIN; self.note_effect("P1", s); }
    }

    pub fn policy_p2(&mut self, s: &S) {
        let p2_on = policy_on("p2"); let heavy_front = s.front_kind == "jogo" || s.front_kind == "pesado";
        if heavy_front { self.heavy_name = s.front.clone(); self.heavy_left_at = MIN; }
        if !(p2_on && heavy_front) {
            if self.lowered.is_empty() { return; }
            if self.heavy_left_at == MIN { self.heavy_left_at = s.at; }
            if !p2_should_restore(p2_on, heavy_front, groups_of(s, &self.heavy_name).is_some(), secs(s.at, self.heavy_left_at)) { return; }
            let back = self.lowered.keys().filter(|p| set_mem_priority(**p, 5)).count();   // MEMORY_PRIORITY_NORMAL
            self.lowered.clear(); self.save_lowered();
            act(s.at, &format!("P2 restaurou a prioridade normal de memória de {} processos", back)); return;
        }
        let first = self.lowered.is_empty(); let (mut cnt, mut names) = (0, Vec::<String>::new());
        for g in s.groups.iter().filter(|g| TRIMMABLE.contains(&g.kind) && !g.front && !procs::protected(&g.name)) {
            for &pid in &g.pids {   // PIDs from the snapshot: one enumeration for everyone
                if self.lowered.contains_key(&pid) { continue; }
                let t = procs::start_ticks(pid);
                if t != 0 && set_mem_priority(pid, 2) { self.lowered.insert(pid, t); cnt += 1; if !names.contains(&g.name) { names.push(g.name.clone()); } }   // MEMORY_PRIORITY_LOW
            }
        }
        if cnt > 0 { self.save_lowered(); }
        if cnt > 0 && first { act(s.at, &format!("P2 baixou a prioridade de memória de {} processos ({}) — {} em foco", cnt, names.iter().take(5).cloned().collect::<Vec<_>>().join(", "), s.front)); }
    }
    pub fn save_lowered(&self) {
        let f = hf("lowered.txt");
        if self.lowered.is_empty() { let _ = std::fs::remove_file(&f); return; }
        if let Err(e) = std::fs::write(&f, self.lowered.iter().map(|(k, v)| format!("{}|{}", k, v)).collect::<Vec<_>>().join("\r\n") + "\r\n") { log(&format!("lowered.txt: {}", e)); }
    }
}
pub fn p2_should_restore(p2_on: bool, heavy_front: bool, heavy_alive: bool, secs_since_left: f64) -> bool {
    !p2_on || (!heavy_front && (!heavy_alive || secs_since_left >= 60.0))
}
pub fn set_mem_priority(pid: u32, prio: u32) -> bool {
    Proc::open(pid, PROCESS_SET_INFORMATION).map(|h| unsafe { SetProcessInformation(h.0, 0, &prio as *const u32 as _, 4) } != 0).unwrap_or(false)   // ProcessMemoryPriority
}
pub fn get_mem_priority(pid: u32) -> u32 {
    let mut p = 0u32;
    Proc::open(pid, PROCESS_QUERY_LIMITED).map(|h| if unsafe { GetProcessInformation(h.0, 0, &mut p as *mut u32 as _, 4) } != 0 { p } else { 0 }).unwrap_or(0)
}
/// after a crash/kill/update the engine forgets what it lowered; the journal lets the next start put it back
pub fn restore_leftovers(file: &std::path::Path) -> usize {
    let Ok(t) = std::fs::read_to_string(file) else { return 0 };
    let mut cnt = 0;
    for l in t.lines() {
        let a: Vec<&str> = l.trim().split('|').collect();
        let (Some(pid), Some(ticks)) = (a.first().and_then(|x| x.parse::<u32>().ok()), a.get(1).and_then(|x| x.parse::<i64>().ok())) else { continue };
        if a.len() == 2 && procs::start_ticks(pid) == ticks && set_mem_priority(pid, 5) { cnt += 1; }
    }
    let _ = std::fs::remove_file(file); cnt
}
