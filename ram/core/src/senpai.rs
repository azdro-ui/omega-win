// P6 — continuous gentle compression (port of Senpai.cs; after Meta's TMO/Senpai, ASPLOS 2022, and Google's far memory,
// ASPLOS 2019). Compresses the cold memory of idle processes a little at a time and learns per app how much comes back:
// re-measured >= 5 min after; the rebound EMA stretches the cooldown, > 70 % = left alone for 2 h. Acts only while available
// RAM < 35 % of total, never with a game/heavy app in front, CPU > 60 % or disk paging; at most 1.5 GB/min, halved while the
// trimmed apps grow back > 50 MB/min. "Comes back" = private working-set regrowth (page-fault counts also include brand-new
// memory: 9.8 GB/min of noise that pinned the pace at 25 %, lab 2026-12-04).
use crate::engine::*;
use crate::procs::{self, TRIMMABLE};
use crate::util::*;
use std::collections::{HashMap, HashSet};

pub struct Trimmed { pub name: String, pub create: Ft, pub priv_ws: i64, pub now: i64, pub at: Ft, pub judged: bool }
#[derive(Clone, Copy)] pub struct AppRebound { pub ema: f64, pub banned_until: Ft }
pub struct P6 {
    pub trimmed: HashMap<u32, Trimmed>, pub apps: HashMap<String, AppRebound>, pub last: Option<HashMap<u32, (Ft, i64)>>,
    pub at: Ft, pub report_at: Ft, pub k: f64, pub refault_mb: f64, pub held: i64, pub trims: i32, pub avail: Vec<f64>,
}
impl Default for P6 { fn default() -> P6 { P6 { trimmed: HashMap::new(), apps: HashMap::new(), last: None, at: MIN, report_at: MIN, k: 1.0, refault_mb: 0.0, held: 0, trims: 0, avail: vec![] } } }

pub fn p6_need(avail: f64, total: f64) -> f64 { (0.35 * total - avail).max(0.0) }
pub fn p6_cooldown(rebound: f64) -> f64 { if rebound < 0.0 { 10.0 } else if rebound > 0.7 { f64::INFINITY } else { 10.0 * (1.0 + 8.0 * rebound) } }
pub fn p6_pace(k: f64, refault_mb_min: f64) -> f64 { if refault_mb_min > 50.0 { (k / 2.0).max(0.25) } else { (k + 0.1).min(1.0) } }
pub fn ema(prev: f64, x: f64) -> f64 { if prev < 0.0 { x } else { 0.6 * prev + 0.4 * x } }

impl Engine {
    pub fn senpai_tick(&mut self, s: &S) {
        if secs(s.at, self.p6.at) < 60.0 { return; }
        let m = if self.p6.at == MIN { 1.0 } else { mins(s.at, self.p6.at) }; self.p6.at = s.at;
        let snap = procs::snapshot();
        let now_t: HashMap<u32, &procs::P> = snap.iter().map(|p| (p.pid, p)).collect();
        let prev = self.p6.last.replace(snap.iter().map(|p| (p.pid, (p.create, p.cpu))).collect());
        self.p6.avail.push(s.avail);

        // 1. re-measure what was trimmed: how much stayed out, how fast it grows back; learn each app's rebound
        let (mut held, mut refault) = (0i64, 0.0f64);
        let pids: Vec<u32> = self.p6.trimmed.keys().copied().collect();
        for pid in pids {
            let Some(pi) = now_t.get(&pid).filter(|pi| pi.create == self.p6.trimmed[&pid].create) else { self.p6.trimmed.remove(&pid); continue };   // exited / reused
            let t = self.p6.trimmed.get_mut(&pid).unwrap();
            held += (t.priv_ws - pi.priv_ws).max(0); refault += (pi.priv_ws - t.now).max(0) as f64 / 1048576.0 / m; t.now = pi.priv_ws;
            if !t.judged && mins(s.at, t.at) >= 5.0 {
                t.judged = true;
                let a = self.p6.apps.entry(t.name.to_lowercase()).or_insert(AppRebound { ema: -1.0, banned_until: MIN });
                a.ema = ema(a.ema, (pi.priv_ws as f64 / (t.priv_ws.max(1)) as f64).min(1.0));
                if a.ema > 0.7 { a.banned_until = add_secs(s.at, 7200.0); act(s.at, &format!("P6 aprendeu: {} puxa de volta {} do que é comprimido — fica de fora por 2 h", t.name, p0(a.ema))); }
            }
        }
        self.p6.held = held; self.p6.refault_mb = refault; self.p6.k = p6_pace(self.p6.k, refault);
        if mins(s.at, self.p6.report_at) >= 10.0 && !self.p6.avail.is_empty() {
            log(&format!("P6 resumo: disponível médio {} GB · {} GB mantidos fora da RAM · volta {} MB/min · {} compressões · ritmo {}",
                n(gb(self.p6.avail.iter().sum::<f64>() / self.p6.avail.len() as f64), 1), n(gb(held as f64), 2), n(refault, 0), self.p6.trims, p0(self.p6.k)));
            self.p6.avail.clear(); self.p6.trims = 0; self.p6.report_at = s.at;
        }

        // P7 caps: released when gone/in front/busy/off, widened when too tight; an app that needs all its memory is left alone
        if let Some(pv) = &prev {
            let front: Vec<u32> = s.groups.iter().filter(|g| g.front).flat_map(|g| g.pids.clone()).collect();
            for name in crate::p7::maintain(&snap, pv, &front, m) {
                self.p6.apps.insert(name.to_lowercase(), AppRebound { ema: 1.0, banned_until: add_secs(s.at, 7200.0) });
            }
        }

        // 2. act only when free RAM is short, the user is not gaming/editing and the machine is calm
        let need = p6_need(s.avail, s.total);
        let Some(prev) = prev else { return };
        if !policy_on("p6") || need <= 0.0 || s.front_kind == "jogo" || s.front_kind == "pesado" || s.cpu > 60.0 || s.hard_reads > 150.0 { return; }
        let budget = need.min(1.5e9 * self.p6.k);
        let idle: HashSet<String> = s.groups.iter().filter(|g| !g.front && g.idle_min >= crate::settings::num("/ram/p6_idle_min", 10.0) && (TRIMMABLE.contains(&g.kind) || g.kind == "dev") && !procs::protected(&g.name)).map(|g| g.name.to_lowercase()).collect();
        let mut cands: Vec<&procs::P> = snap.iter().filter(|p| {
            if !idle.contains(&p.name.to_lowercase()) || p.priv_ws < 64 << 20 || crate::p7::is_capped(p.pid) { return false; }
            let Some(&(c, cpu)) = prev.get(&p.pid) else { return false }; if c != p.create { return false; }   // new process: wait a minute
            if (p.cpu - cpu) as f64 / 1e4 / m > 600.0 { return false; }   // > 1 % of a core: busy (e.g. a transcription)
            let a = self.p6.apps.get(&p.name.to_lowercase()).copied();
            if a.is_some_and(|a| a.banned_until > s.at) { return false; }
            !self.p6.trimmed.get(&p.pid).is_some_and(|t| mins(s.at, t.at) < p6_cooldown(a.map(|a| a.ema).unwrap_or(-1.0)))
        }).collect();
        cands.sort_by(|a, b| b.priv_ws.cmp(&a.priv_ws));
        let (mut done, mut names) = (0.0f64, Vec::<String>::new()); let cap = policy_on("p7");
        for p in cands {
            if done >= budget { break; }
            if !(if cap { crate::p7::apply(p) } else { procs::empty_ws(p.pid) }) { continue; }
            self.p6.trimmed.insert(p.pid, Trimmed { name: p.name.clone(), create: p.create, priv_ws: p.priv_ws, now: 0, at: s.at, judged: false });   // ~0 right after the trim
            done += p.priv_ws as f64; self.p6.trims += 1; if !names.contains(&p.name) { names.push(p.name.clone()); }
        }
        if done > 0.0 {
            self.note_effect("P6", s);
            act(s.at, &format!("{} {} MB frios da memória ativa de {} (disponível {} GB, alvo {} GB, ritmo {})", if cap { "P6+P7 pôs teto de 30% em" } else { "P6 tirou" }, n(mb(done), 0),
                names.iter().take(5).cloned().collect::<Vec<_>>().join(", "), n(gb(s.avail), 1), n(gb(0.35 * s.total), 1), p0(self.p6.k)));
        }
    }
}
