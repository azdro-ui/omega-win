// The engine's state and its 2 s sample: PDH memory counters (English names: locale-proof), process groups, pressure index,
// 60 s forecast, advice, then every policy in order. Port of OmegaRam.cs's Sample()/Advise()/StateJson().
use crate::ffi::*;
use crate::procs;
use crate::util::*;
use std::collections::{HashMap, HashSet, VecDeque};

pub struct Pdh { q: HANDLE, c: HashMap<&'static str, HANDLE> }
pub const PDH_PATHS: &[&str] = &[
    r"\Memory\Available Bytes", r"\Memory\Committed Bytes", r"\Memory\Commit Limit", r"\Memory\Modified Page List Bytes",
    r"\Memory\Standby Cache Core Bytes", r"\Memory\Standby Cache Normal Priority Bytes", r"\Memory\Standby Cache Reserve Bytes",
    r"\Memory\Free & Zero Page List Bytes", r"\Memory\Page Faults/sec", r"\Memory\Page Reads/sec", r"\Memory\Pages Input/sec",
    r"\Memory\Pages Output/sec", r"\Memory\Transition Faults/sec", r"\Memory\Cache Bytes", r"\Memory\Pool Nonpaged Bytes",
    r"\Process(Memory Compression)\Working Set", r"\Processor(_Total)\% Processor Time", r"\Paging File(_Total)\% Usage"];
impl Pdh {
    pub fn open(paths: &[&'static str]) -> Pdh {
        let mut q = std::ptr::null_mut(); unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut q) };
        let mut c = HashMap::new();
        for p in paths { let mut h = std::ptr::null_mut(); if unsafe { PdhAddEnglishCounterW(q, wide(p).as_ptr(), 0, &mut h) } == 0 { c.insert(*p, h); } }
        unsafe { PdhCollectQueryData(q) }; Pdh { q, c }
    }
    pub fn collect(&self) { unsafe { PdhCollectQueryData(self.q) }; }
    /// PDH_FMT_DOUBLE (| NOCAP100 when asked); NaN when missing, like the C#
    pub fn get(&self, p: &str, nocap: bool) -> f64 {
        let Some(h) = self.c.get(p) else { return f64::NAN };
        let mut v = PDH_FMT_COUNTERVALUE { status: 0, pad: 0, value: 0.0 };
        if unsafe { PdhGetFormattedCounterValue(*h, 0x200 | if nocap { 0x8000 } else { 0 }, std::ptr::null_mut(), &mut v) } == 0 { v.value } else { f64::NAN }
    }
}
impl Pdh {
    /// every instance of a wildcard counter: (instance name, value)
    pub fn array(&self, p: &str) -> Vec<(String, f64)> {
        let Some(h) = self.c.get(p) else { return vec![] };
        let (mut size, mut cnt) = (0u32, 0u32);
        unsafe { PdhGetFormattedCounterArrayW(*h, 0x200, &mut size, &mut cnt, std::ptr::null_mut()) };
        if size == 0 { return vec![]; }
        let mut buf = vec![0u8; size as usize + 64];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if unsafe { PdhGetFormattedCounterArrayW(*h, 0x200, &mut size, &mut cnt, items) } != 0 { return vec![]; }
        (0..cnt as usize).map(|i| unsafe {
            let it = &*items.add(i); let mut l = 0; while *it.name.add(l) != 0 { l += 1; }
            (String::from_utf16_lossy(std::slice::from_raw_parts(it.name, l)), it.value.value)
        }).collect()
    }
}
impl Drop for Pdh { fn drop(&mut self) { unsafe { PdhCloseQuery(self.q) }; } }

#[derive(Clone, Default)]
pub struct Group { pub name: String, pub kind: &'static str, pub count: i32, pub private: i64, pub ws: i64, pub front: bool, pub idle_min: f64, pub pids: Vec<u32> }
#[derive(Default)]
pub struct S {
    pub at: Ft, pub total: f64, pub avail: f64, pub free: f64, pub standby: f64, pub modified: f64, pub committed: f64, pub commit_limit: f64,
    pub compressed: f64, pub cache: f64, pub nonpaged: f64, pub store_logical: f64, pub store_bytes: f64, pub store_resident: f64,
    pub faults: f64, pub hard_reads: f64, pub pages_in: f64, pub pages_out: f64, pub transition: f64, pub cpu: f64, pub pagefile_pct: f64,
    pub pressure: i32, pub forecast_avail: f64, pub front: String, pub front_kind: &'static str, pub groups: Vec<Group>, pub advice: Vec<String>,
}
impl S { pub fn at(at: Ft) -> S { S { at, ..Default::default() } } }

pub struct AppInfo { pub name: String, pub last_front: Ft, pub peak_private: i64 }

pub struct Engine {
    pub pdh: Option<Pdh>,
    pub dry_run: bool, pub policy_runs: u32,
    pub apps: HashMap<String, AppInfo>,
    pub groups: Vec<Group>, pub groups_at: Ft, pub avail_hist: VecDeque<(Ft, f64)>,
    // P1
    pub last_trim: HashMap<String, Ft>, pub last_front_kind: &'static str, pub last_pressure_trim: Ft, pub seen: HashSet<String>, pub seen_init: bool,
    pub tabs: HashMap<u32, crate::p1::TabCpu>, pub last_tab_trim: HashMap<u32, Ft>, pub tabs_at: Ft,
    // P2
    pub lowered: HashMap<u32, i64>, pub heavy_name: String, pub heavy_left_at: Ft,
    // P3
    pub last_commit_alert: Ft, pub last_spill_alert: Ft, pub pf_info: String, pub pf_warn: String, pub last_pf_check: Ft, pub last_pf_alert: Ft,
    pub trends: HashMap<String, crate::guards::Trend>, pub last_trend_at: Ft,
    // P4
    pub snaps: Vec<crate::rehydrate::Snap>, pub episode_app: Option<String>,
    // P6
    pub p6: crate::senpai::P6,
    // effects of actions (Store.cs)
    pub notes: Vec<crate::store::Note>,
}

impl Engine {
    pub fn new() -> Engine {
        Engine { pdh: None, dry_run: false, policy_runs: 0, apps: HashMap::new(), groups: vec![], groups_at: MIN, avail_hist: VecDeque::new(),
            last_trim: HashMap::new(), last_front_kind: "", last_pressure_trim: MIN, seen: HashSet::new(), seen_init: false,
            tabs: HashMap::new(), last_tab_trim: HashMap::new(), tabs_at: MIN, lowered: HashMap::new(), heavy_name: String::new(), heavy_left_at: MIN,
            last_commit_alert: MIN, last_spill_alert: MIN, pf_info: String::new(), pf_warn: String::new(), last_pf_check: MIN, last_pf_alert: MIN,
            trends: HashMap::new(), last_trend_at: MIN, snaps: vec![], episode_app: None, p6: Default::default(), notes: vec![] }
    }

    // per-app learning: last time in front + peak private bytes ever seen (apps.txt, survives restarts)
    pub fn load_apps(&mut self) {
        let Ok(t) = std::fs::read_to_string(hf("apps.txt")) else { return };
        for l in t.lines() {
            let a: Vec<&str> = l.split('|').collect(); if a.len() < 3 { continue; }
            self.apps.insert(a[0].to_lowercase(), AppInfo { name: a[0].into(), last_front: parse_s(a[1]), peak_private: a[2].trim().parse().unwrap_or(0) });
        }
    }
    pub fn save_apps(&self) {
        let lines: Vec<String> = self.apps.values().map(|a| format!("{}|{}|{}", a.name, if a.last_front == MIN { "0001-01-01T00:00:00".into() } else { fmt_s(a.last_front) }, a.peak_private)).collect();
        let _ = std::fs::write(hf("apps.txt"), lines.join("\r\n") + "\r\n");
    }

    pub fn sample(&mut self) -> S {
        let pdh = self.pdh.get_or_insert_with(|| Pdh::open(PDH_PATHS)); pdh.collect();
        let mut m = MEMORYSTATUSEX { len: 64, ..Default::default() }; unsafe { GlobalMemoryStatusEx(&mut m) };
        let mut s = S::at(now()); s.total = m.total as f64;
        let g = |p: &str| pdh.get(p, false);
        s.avail = g(r"\Memory\Available Bytes"); s.committed = g(r"\Memory\Committed Bytes"); s.commit_limit = g(r"\Memory\Commit Limit");
        s.modified = g(r"\Memory\Modified Page List Bytes"); s.free = g(r"\Memory\Free & Zero Page List Bytes");
        s.standby = g(r"\Memory\Standby Cache Core Bytes") + g(r"\Memory\Standby Cache Normal Priority Bytes") + g(r"\Memory\Standby Cache Reserve Bytes");
        s.faults = g(r"\Memory\Page Faults/sec"); s.hard_reads = g(r"\Memory\Page Reads/sec"); s.pages_in = g(r"\Memory\Pages Input/sec");
        s.pages_out = g(r"\Memory\Pages Output/sec"); s.transition = g(r"\Memory\Transition Faults/sec"); s.cache = g(r"\Memory\Cache Bytes");
        s.nonpaged = g(r"\Memory\Pool Nonpaged Bytes"); s.compressed = g(r"\Process(Memory Compression)\Working Set");
        s.cpu = g(r"\Processor(_Total)\% Processor Time"); s.pagefile_pct = g(r"\Paging File(_Total)\% Usage");

        // process groups every 10 s — every 30 s while a game is in front (one kernel snapshot: names + memory, no handles)
        let fpid = procs::fg_pid();
        let in_game = self.groups.iter().any(|x| x.front && x.kind == "jogo");
        if secs(s.at, self.groups_at) >= if in_game { 30.0 } else { 10.0 } {
            self.groups_at = s.at;
            let snap = procs::snapshot(); let mut by: HashMap<String, Group> = HashMap::new(); let mut alive = HashSet::new();
            for p in &snap {
                if p.pid == 0 { continue; }
                alive.insert(p.pid);
                let gr = by.entry(p.name.to_lowercase()).or_insert_with(|| Group { name: p.name.clone(), kind: procs::classify(&p.name, &procs::image_path(p.pid)), ..Default::default() });
                gr.count += 1; gr.pids.push(p.pid); gr.private += p.private; gr.ws += p.ws; if p.pid == fpid { gr.front = true; }
            }
            procs::forget_paths(&alive);
            for gr in by.values_mut() {
                let ai = self.apps.entry(gr.name.to_lowercase()).or_insert_with(|| AppInfo { name: gr.name.clone(), last_front: MIN, peak_private: 0 });
                if gr.front { ai.last_front = s.at; } if gr.private > ai.peak_private { ai.peak_private = gr.private; }
                gr.idle_min = if ai.last_front == MIN { 9999.0 } else { mins(s.at, ai.last_front) };
            }
            let mut v: Vec<Group> = by.into_values().collect(); v.sort_by(|a, b| b.private.cmp(&a.private));
            self.groups = v;
        }
        s.groups = self.groups.clone();
        if let Some(f) = s.groups.iter().find(|x| x.front) { s.front = f.name.clone(); s.front_kind = f.kind; }

        s.pressure = pressure_index(s.avail, s.total, s.committed / s.commit_limit, s.hard_reads);
        self.avail_hist.push_back((s.at, s.avail)); while self.avail_hist.len() > 30 { self.avail_hist.pop_front(); }
        s.forecast_avail = forecast(&self.avail_hist.iter().copied().collect::<Vec<_>>(), 60.0);
        advise(&mut s);
        crate::store::read_store(&mut s);
        // --selftest and --once only look: before 2026-12-04 a build could trim, freeze or pause services through this path
        if self.dry_run { return s; }
        self.policy_runs += 1;
        let snap_tick = s.at == self.groups_at;
        guard("efeito", || self.effect_tick(&s));
        guard("P1", || self.policy_p1(&s));
        if snap_tick { guard("P2", || self.policy_p2(&s)); }   // with each 10 s process snapshot
        guard("guardas", || self.guards(&s));
        guard("perito", || crate::perito::tick(self, &s));
        guard("P5", || crate::console::tick(self, &s));   // before P4: thaw first, then rehydrate
        guard("P8", || crate::p8::tick(&s, snap_tick));
        if snap_tick { guard("P6", || self.senpai_tick(&s)); }
        if snap_tick { guard("P4", || self.p4_tick(&s)); }
        if snap_tick { guard("vazamentos", || self.leak_watch(&s)); }
        if snap_tick && s.front_kind != "jogo" { guard("abas", || self.track_tabs(&s)); }   // opens a handle per browser process: never mid-game
        if mins(s.at, self.last_pf_check) >= 60.0 { let at = s.at; guard("pagefile", || self.check_pagefile(&s)); if self.last_pf_check == MIN { self.last_pf_check = at; } }
        s
    }

    pub fn state_json(&self, s: &S, frozen: usize) -> String {
        let mut o = format!("{{\"at\":\"{}\",\"total\":{:.0},\"avail\":{:.0},\"free\":{:.0},\"standby\":{:.0},\"modified\":{:.0},\"committed\":{:.0},\"commitLimit\":{:.0},\"compressed\":{:.0},\"cache\":{:.0},\"nonpaged\":{:.0},",
            fmt_s(s.at), s.total, s.avail, s.free, s.standby, s.modified, s.committed, s.commit_limit, s.compressed, s.cache, s.nonpaged);
        o += &format!("\"faults\":{:.0},\"hardReads\":{:.0},\"pagesIn\":{:.0},\"pagesOut\":{:.0},\"transition\":{:.0},\"cpu\":{:.1},\"pagefilePct\":{:.1},\"pressure\":{},\"forecastAvail\":{:.0},\"front\":\"{}\",\"frontKind\":\"{}\",",
            s.faults, s.hard_reads, s.pages_in, s.pages_out, s.transition, s.cpu, s.pagefile_pct, s.pressure, s.forecast_avail, j(&s.front), s.front_kind);
        let gs: Vec<String> = s.groups.iter().take(18).map(|g| format!("{{\"name\":\"{}\",\"kind\":\"{}\",\"count\":{},\"private\":{},\"ws\":{},\"front\":{},\"idleMin\":{}}}",
            j(&g.name), g.kind, g.count, g.private, g.ws, g.front, g.idle_min.min(9999.0) as i64)).collect();
        o += &format!("\"groups\":[{}],\"advice\":[{}]", gs.join(","), s.advice.iter().map(|a| format!("\"{}\"", j(a))).collect::<Vec<_>>().join(","));
        let acts: Vec<String> = ACTIONS.lock().unwrap().iter().map(|a| format!("\"{}\"", j(a))).collect();
        o += &format!(",\"actions\":[{}],\"p1\":{},\"p2\":{},\"p3\":{},\"p4\":{},\"p5\":{},\"frozen\":{},\"storeLogical\":{:.0},\"storeBytes\":{:.0},\"storeResident\":{:.0},\"p6\":{},\"p6Held\":{},\"p6RefaultMB\":{:.1},\"p6Pace\":{:.2},\"p7\":{},\"capped\":{},\"lowered\":{},\"pf\":\"{}\",\"pfWarn\":\"{}\",\"engine\":\"rust\"}}",
            acts.join(","), policy_on("p1"), policy_on("p2"), policy_on("p3"), policy_on("p4"), policy_on("p5"), frozen, s.store_logical, s.store_bytes, s.store_resident,
            policy_on("p6"), self.p6.held, self.p6.refault_mb, self.p6.k, policy_on("p7"), crate::p7::count(), self.lowered.len(), j(&self.pf_info), j(&self.pf_warn));
        o.replace("NaN", "0")
    }
}
pub fn hist_line(s: &S) -> String {
    format!("{{\"t\":\"{}\",\"avail\":{:.0},\"committed\":{:.0},\"compressed\":{:.0},\"standby\":{:.0},\"hard\":{:.0},\"pressure\":{},\"forecast\":{}}}",
        fmt_time(s.at, "HH:mm:ss"), s.avail, s.committed, s.compressed, s.standby, s.hard_reads, s.pressure, s.forecast_avail as i64).replace("NaN", "0")
}

fn clamp(v: f64) -> f64 { v.clamp(0.0, 1.0) }
/// least-squares slope over the last 60 s, projected `ahead` seconds
pub fn forecast(h: &[(Ft, f64)], ahead: f64) -> f64 {
    if h.len() < 5 { return h.last().map(|x| x.1).unwrap_or(0.0); }
    let t0 = h[0].0; let n = h.len() as f64; let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
    for p in h { let x = secs(p.0, t0); sx += x; sy += p.1; sxx += x * x; sxy += x * p.1; }
    let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx).max(1e-9);
    (h[h.len() - 1].1 + slope * ahead).max(0.0)
}
// pressure index 0-100: physical use beyond 70 %, commit beyond 60 % of limit, hard faults (disk reads) per second.
// Never below the physical term alone: the weighted mix capped full RAM at ~55.
pub fn pressure_index(avail: f64, total: f64, commit: f64, hard: f64) -> i32 {
    let p_use = clamp((1.0 - avail / total - 0.70) / 0.25); let p_commit = clamp((commit - 0.60) / 0.35); let p_hard = clamp(hard / 300.0);
    (100.0 * clamp(p_use.max(0.55 * p_use + 0.20 * p_commit + 0.25 * p_hard))).round() as i32
}
// advisory: what P1/P2/P3 would do (dashboard + decisions.log)
pub fn advise(s: &mut S) {
    let heavy = s.front_kind == "jogo" || s.front_kind == "pesado";
    let idle: Vec<&Group> = s.groups.iter().filter(|g| procs::TRIMMABLE.contains(&g.kind) && !g.front && g.idle_min >= 10.0 && g.ws > 200 << 20).collect();
    let idle_ws: i64 = idle.iter().map(|g| g.ws).sum();
    let mut adv = vec![];
    if (s.pressure >= 55 || s.forecast_avail < 1.5e9 || heavy) && idle_ws > 300 << 20 {
        let list: Vec<String> = idle.iter().take(4).map(|g| format!("{} ({} MB, {})", g.name, g.ws >> 20, if g.idle_min > 9000.0 { "nunca em foco".into() } else { format!("{} min sem foco", g.idle_min as i64) })).collect();
        adv.push(format!("P1 comprimiria {} MB ociosos de {}{}", n((idle_ws >> 20) as f64, 0), list.join(", "), if heavy { format!(" — {} em foco", s.front) } else { String::new() }));
    }
    if heavy {
        let bg: Vec<&str> = s.groups.iter().filter(|g| procs::TRIMMABLE.contains(&g.kind) && !g.front && g.private > 100 << 20).map(|g| g.name.as_str()).take(6).collect();
        if !bg.is_empty() { adv.push(format!("P2 baixaria a prioridade de memória de {} enquanto {} roda", bg.join(", "), s.front)); }
    }
    if s.committed / s.commit_limit > 0.90 { adv.push(format!("P3 commit em {}% do limite: salvar trabalhos (o Windows vai crescer o pagefile)", n(100.0 * s.committed / s.commit_limit, 0))); }
    s.advice = adv;
}

pub fn groups_of<'a>(s: &'a S, name: &str) -> Option<&'a Group> { s.groups.iter().find(|g| eq_ic(&g.name, name)) }
