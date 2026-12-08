// "Cérebro único" (port of Brain.cs): memory per game + closed loops between diagnosis and action. A program that caused >= 3
// stutters in a session is CONTAINED in that game's next sessions (below-normal priority + EcoQoS), released when it closes;
// after 2 contained sessions its stutters/hour must have dropped >= 30 %, otherwise it is undone and left alone. A game whose
// stutters are mostly disk reads is memory-sensitive: P1 pre-compresses as it launches. Never contained: system, anti-cheat,
// Defender, voice/music. Journal: contained.txt. State: %USERPROFILE%\.omega\brain.json (same format as the C# wrote).
use crate::ffi::*;
use crate::procs::{self, has, NEVER_TRIM, UNTOUCHABLE};
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct GameMind {
    pub sessions: i32, pub memory_sensitive: bool, pub contain: Vec<String>, pub gave_up: Vec<String>,
    pub before: HashMap<String, f64>, pub trials: HashMap<String, Vec<f64>>, pub log: Vec<String>,
}
pub static BRAIN_FORCE: AtomicBool = AtomicBool::new(false);   // P1 pre-compresses now (memory-sensitive game launching)
static BRAIN: Mutex<Option<HashMap<String, GameMind>>> = Mutex::new(None);
static CONTAINED_NOW: Mutex<Vec<String>> = Mutex::new(Vec::new());
const CONTAIN_NEVER: &[&str] = &["system", "registry", "idle", "svchost", "csrss", "dwm", "audiodg", "wmiprvse", "explorer", "searchindexer", "msmpeng", "nissrv",
    "lsass", "services", "smss", "wininit", "winlogon", "memory compression", "presentmon", "ctfmon", "sihost", "fontdrvhost"];
pub fn brain_file() -> std::path::PathBuf { home().parent().unwrap().join("brain.json") }
pub fn contained_file() -> std::path::PathBuf { hf("contained.txt") }

pub fn why_not_contain(name: &str, game: &str) -> Option<&'static str> {
    if eq_ic(name, game) { return Some("é o próprio jogo"); }
    if has(CONTAIN_NEVER, name) || has(UNTOUCHABLE, name) { return Some("é do sistema"); }
    if has(NEVER_TRIM, name) { return Some("voz/música, overlay do jogo ou parte do Omega"); }
    if procs::protected(name) { return Some("protegido no painel de personalização"); }
    None
}
fn ci_get<'a, V>(m: &'a HashMap<String, V>, k: &str) -> Option<&'a V> { m.iter().find(|(x, _)| eq_ic(x, k)).map(|x| x.1) }
fn ci_contains(v: &[String], k: &str) -> bool { v.iter().any(|x| eq_ic(x, k)) }

/// one finished session -> update what the brain knows about this game; returns notes for the log / island
pub fn learn(m: &mut GameMind, game: &str, by_proc: &HashMap<String, i32>, diskish: i32, total: i32, mins_: f64, contained_now: &[String]) -> Vec<String> {
    let mut notes = vec![]; m.sessions += 1; let h = mins_.max(1.0) / 60.0;
    for x in contained_now {
        let c = *ci_get(by_proc, x).unwrap_or(&0);
        let tr = m.trials.entry(x.clone()).or_default(); tr.push(c as f64 / h);
        let before = *ci_get(&m.before, x).unwrap_or(&0.0);
        if tr.len() == 2 {
            let avg = tr.iter().sum::<f64>() / 2.0;
            if avg > 0.7 * before { m.contain.retain(|y| !eq_ic(y, x)); m.gave_up.push(x.clone()); notes.push(format!("conter {} não reduziu as travadas ({} → {}/h): desfeito", x, n(before, 0), n(avg, 0))); }
            else { notes.push(format!("conter {} funcionou: {} → {} travadas/h", x, n(before, 0), n(avg, 0))); }
        }
    }
    let mut procs_: Vec<(&String, &i32)> = by_proc.iter().filter(|(k, v)| **v >= 3 && !ci_contains(contained_now, k)).collect();
    procs_.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (k, v) in procs_ {
        if let Some(why) = why_not_contain(k, game) { notes.push(format!("{} causou {} travadas (não é contido: {})", k, v, why)); }
        else if !ci_contains(&m.contain, k) && !ci_contains(&m.gave_up, k) {
            m.contain.push(k.clone()); m.before.insert(k.clone(), *v as f64 / h); m.trials.insert(k.clone(), vec![]);
            notes.push(format!("{} causou {} travadas: será contido nas próximas sessões", k, v));
        }
    }
    if total >= 5 {
        let was = m.memory_sensitive; m.memory_sensitive = diskish as f64 >= 0.4 * total as f64;
        if m.memory_sensitive && !was { notes.push(format!("{} de {} travadas foram leitura de disco: memória será pré-comprimida ao abrir", diskish, total)); }
    }
    for x in &notes { m.log.push(format!("{} {}", fmt_time(now(), "dd/MM HH:mm"), x)); }
    while m.log.len() > 20 { m.log.remove(0); }
    notes
}

fn with_mind<R>(game: &str, f: impl FnOnce(&mut GameMind) -> R) -> R {
    let mut b = BRAIN.lock().unwrap();
    let map = b.get_or_insert_with(|| match std::fs::read_to_string(brain_file()) {
        Ok(t) => serde_json::from_str(&t).unwrap_or_else(|e| { log(&format!("cérebro: brain.json ilegível ({}), começando do zero", e)); HashMap::new() }),
        Err(_) => HashMap::new(),
    });
    let key = map.keys().find(|k| eq_ic(k, game)).cloned().unwrap_or_else(|| game.to_string());
    f(map.entry(key).or_default())
}
fn save_brain() {
    if let Some(m) = BRAIN.lock().unwrap().as_ref() { if let Err(e) = std::fs::write(brain_file(), serde_json::to_string(m).unwrap_or_default()) { log(&format!("cérebro: {}", e)); } }
}

#[repr(C)] struct PowerThrottling { version: u32, control: u32, state: u32 }
pub fn eco_qos(h: HANDLE, on: bool) -> bool {
    let s = PowerThrottling { version: 1, control: on as u32, state: on as u32 };
    unsafe { SetProcessInformation(h, 4, &s as *const _ as _, 12) != 0 }   // ProcessPowerThrottling, EXECUTION_SPEED
}
pub fn contain_process(name: &str) -> usize {
    let mut lines = vec![];
    for p in procs::by_name(&procs::snapshot(), name) {
        let Some(h) = Proc::open(p.pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED) else { continue };
        let prev = unsafe { GetPriorityClass(h.0) }; let ticks = procs::start_ticks(p.pid); if ticks == 0 { continue; }
        let lowered = matches!(prev, 0x20 | 0x8000 | 0x80 | 0x100) && unsafe { SetPriorityClass(h.0, 0x4000) } != 0;   // normal-or-above -> BELOW_NORMAL
        if eco_qos(h.0, true) || lowered { lines.push(format!("{}|{}|{}", p.pid, ticks, if lowered { prev } else { 0 })); }
    }
    if !lines.is_empty() { append(&contained_file(), &(lines.join("\r\n") + "\r\n")); }
    lines.len()
}
/// undo every journaled containment whose process is still the same one (PID + start time)
pub fn release_contained(file: &std::path::Path) -> usize {
    let Ok(t) = std::fs::read_to_string(file) else { return 0 };
    let mut cnt = 0;
    for l in t.lines() {
        let a: Vec<&str> = l.trim().split('|').collect(); if a.len() != 3 { continue; }
        let (Ok(pid), Ok(ticks), Ok(prev)) = (a[0].parse::<u32>(), a[1].parse::<i64>(), a[2].parse::<u32>()) else { continue };
        if procs::start_ticks(pid) != ticks { continue; }
        let Some(h) = Proc::open(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED) else { continue };
        eco_qos(h.0, false); if prev != 0 { unsafe { SetPriorityClass(h.0, prev) }; } cnt += 1;
    }
    let _ = std::fs::remove_file(file); cnt
}

/// game session starts (perito): apply what the brain learned about this game
pub fn prepare(game: &str) {
    let mind = with_mind(game, |m| m.clone());
    let mut acts = vec![]; let mut now_c = CONTAINED_NOW.lock().unwrap(); now_c.clear();
    for x in mind.contain.iter().filter(|x| why_not_contain(x, game).is_none()) { if contain_process(x) > 0 { now_c.push(x.clone()); acts.push(format!("{} contido", x)); } }
    if mind.memory_sensitive { BRAIN_FORCE.store(true, std::sync::atomic::Ordering::SeqCst); acts.push("memória pré-comprimida (jogo sensível a paginação)".into()); }
    if acts.is_empty() { return; }
    emit("info", &format!("{} · preparado pelo cérebro", game), &acts.join(" · "));
    act(now(), &format!("cérebro: {} · {}", game, acts.join(" · ")));
}
/// game session ends: release, then learn from the session's verdicts (kinds like "proc:X", "faltas:X", "disco")
pub fn finish(game: &str, kinds: &[String], mins_: f64) {
    let released = release_contained(&contained_file());
    if released > 0 { log(&format!("cérebro: {} processos liberados ao fim de {}", released, game)); }
    let contained: Vec<String> = CONTAINED_NOW.lock().unwrap().drain(..).collect();
    if mins_ < 3.0 { return; }
    let mut by_proc: HashMap<String, i32> = HashMap::new();
    for k in kinds { if let Some(i) = k.find(':') { if k.starts_with("proc:") || k.starts_with("faltas:") { *by_proc.entry(k[i + 1..].to_string()).or_default() += 1; } } }
    let diskish = kinds.iter().filter(|k| k.starts_with("disco") || k.starts_with("faltas:")).count() as i32;
    let notes = with_mind(game, |m| learn(m, game, &by_proc, diskish, kinds.len() as i32, mins_, &contained));
    save_brain();
    for x in &notes { act(now(), &format!("cérebro: {} · {}", game, x)); }
    if !notes.is_empty() { emit("info", &format!("{} · o cérebro aprendeu", game), &notes.iter().take(2).cloned().collect::<Vec<_>>().join(" · ")); }
}
pub fn brain_json_text() -> String {
    std::fs::read_to_string(brain_file()).ok().filter(|t| t.trim().starts_with('{')).unwrap_or_else(|| "{}".into())
}
