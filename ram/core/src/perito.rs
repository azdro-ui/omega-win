// "Perito de travadas" (port of Perito.cs). While a game is in front, PresentMon streams every frame (ETW, no admin for a
// member of Performance Log Users) and a sampler records the system 10x/s. A stutter (frame > 2.5x the median AND +20 ms) is
// matched against what spiked in the same instant: disk reads, driver time (DPC/ISR), another process's CPU or hard faults —
// or, with no outside culprit, the frame itself (CPU busy = shaders/loading, GPU busy = heavy scene). Periodic stutters are
// reported with their period. Only frames with the game in front count (2026-12-22): in the background Valorant caps itself at
// ~30 FPS, and that read as stutters until the session closed. Per-process data comes from the kernel snapshot: no handle on the game or its anti-cheat.
//   omega-ram.exe --perito <frames.csv>      analyse a recorded PresentMon capture
//   omega-ram.exe --perito-live <app> <s> [front]   smoke test against any app (front: only while it is in front)
use crate::engine::*;
use crate::ffi::*;
use crate::procs;
use crate::util::*;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Default)] pub struct Stutter { pub t: f64, pub ms: f64, pub cpu_busy: f64, pub gpu_busy: f64, pub kind: String, pub text: String }
#[derive(Clone, Default)] pub struct SysSample { pub t: f64, pub page_reads: f64, pub disk_mb: f64, pub dpc: f64, pub isr: f64, pub disks: Vec<(String, f64)> }   // per physical disk: (its letters, read MB/s)
#[derive(Clone, Default)] pub struct ProcSample { pub t: f64, pub cpu: HashMap<String, f64>, pub faults: HashMap<String, f64> }

/// rolling median of the last 240 frame times, kept sorted
#[derive(Default)]
pub struct Detector { win: VecDeque<f64>, sorted: Vec<f64> }
impl Detector {
    pub fn median(&self) -> f64 { if self.sorted.is_empty() { 0.0 } else { self.sorted[self.sorted.len() / 2] } }
    pub fn feed(&mut self, ft: f64) -> bool {
        let m = self.median(); let spike = self.win.len() >= 60 && ft > (2.5 * m).max(m + 20.0);
        self.win.push_back(ft); let i = self.sorted.partition_point(|x| *x < ft); self.sorted.insert(i, ft);
        if self.win.len() > 240 { let old = self.win.pop_front().unwrap(); if let Some(j) = self.sorted.iter().position(|x| *x == old) { self.sorted.remove(j); } }
        spike
    }
}
/// When the game was in front, looked at 10x/s. Leaving and coming back have hitches of their own: they don't count either.
#[derive(Default)]
pub struct Focus { cuts: Vec<(f64, bool)>, last: f64, pub front_ms: f64 }
const SETTLE_MS: f64 = 2000.0;
impl Focus {
    pub fn see(&mut self, t: f64, front: bool) {
        if self.cuts.last().is_some_and(|c| c.1) != front { self.cuts.push((t, front)); }
        if self.steady(t, t) { self.front_ms += t - self.last; }
        self.last = t;
    }
    /// in front all the way from SETTLE_MS before `from` to `to`
    pub fn steady(&self, from: f64, to: f64) -> bool {
        let i = self.cuts.partition_point(|c| c.0 <= from - SETTLE_MS);
        i > 0 && self.cuts[i - 1].1 && self.cuts.get(i).is_none_or(|c| c.0 > to)
    }
}
pub fn med(xs: impl Iterator<Item = f64>) -> f64 { let mut s: Vec<f64> = xs.collect(); s.sort_by(|a, b| a.total_cmp(b)); if s.is_empty() { 0.0 } else { s[s.len() / 2] } }
fn val(d: &HashMap<String, f64>, k: &str) -> f64 { *d.get(k).unwrap_or(&0.0) }

/// event times (s) -> period in s, or 0; each interval is tried as the base period, missed stutters show up as 2x-3x
pub fn periodicity(t: &[f64]) -> f64 {
    if t.len() < 5 { return 0.0; }
    let iv: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    let (mut best, mut best_hits) = (0.0, 0usize);
    for &cand in &iv {
        if !(0.5..=120.0).contains(&cand) { continue; }
        let fits: Vec<f64> = iv.iter().copied().filter(|x| { let k = (x / cand).round(); (1.0..=3.0).contains(&k) && (x - k * cand).abs() <= 0.06 * cand }).collect();
        if fits.len() > best_hits { best_hits = fits.len(); best = fits.iter().map(|x| x / (x / cand).round()).sum::<f64>() / fits.len() as f64; }
    }
    if best_hits >= 4 && best_hits as f64 >= 0.6 * iv.len() as f64 { best } else { 0.0 }
}

/// what spiked in the same instant as the stutter ending at T (ms) lasting `ms`? -> (kind, text)
pub fn attribute(t: f64, ms: f64, cpu_busy: f64, gpu_busy: f64, game: &str, sys: &[SysSample], procs_: &[ProcSample]) -> (String, String) {
    let (w0, w1, b0, b1) = (t - ms - 150.0, t + 100.0, t - 8000.0, t - ms - 400.0);
    let win: Vec<&SysSample> = sys.iter().filter(|x| x.t >= w0 && x.t <= w1).collect(); let bas: Vec<&SysSample> = sys.iter().filter(|x| x.t >= b0 && x.t <= b1).collect();
    let mut cands: Vec<(f64, String, String)> = vec![];
    if !win.is_empty() && bas.len() >= 10 {
        let pr = win.iter().map(|x| x.page_reads).fold(f64::MIN, f64::max); let prb = med(bas.iter().map(|x| x.page_reads));
        if pr >= 150f64.max(6.0 * prb) { cands.push((pr / prb.max(25.0), "disco".into(), format!("leitura de disco: {} páginas/s ({} MB/s) — memória paginada ou o jogo carregando dados", n(pr, 0), n(win.iter().map(|x| x.disk_mb).fold(f64::MIN, f64::max), 0)))); }
        let d = win.iter().map(|x| x.dpc.max(x.isr)).fold(f64::MIN, f64::max); let db = med(bas.iter().map(|x| x.dpc.max(x.isr)));
        if d >= 3f64.max(3.0 * db) { cands.push((d / db.max(1.0), "driver".into(), format!("driver: {}% do tempo em DPC/interrupção (rede, áudio ou USB)", n(d, 1)))); }
    }
    let pw: Vec<&ProcSample> = procs_.iter().filter(|x| x.t >= t - ms - 600.0 && x.t <= t + 350.0).collect();
    let pb: Vec<&ProcSample> = procs_.iter().filter(|x| x.t >= b0 && x.t <= t - ms - 700.0).collect();
    if !pw.is_empty() && pb.len() >= 4 {
        let mut names: Vec<&String> = pw.iter().flat_map(|x| x.cpu.keys()).collect(); names.sort(); names.dedup();
        for name in names {
            if eq_ic(name, game) || name == "Idle" { continue; }
            let c = pw.iter().map(|x| val(&x.cpu, name)).fold(0.0, f64::max); let cb = med(pb.iter().map(|x| val(&x.cpu, name)));
            if c >= 30.0 && c >= 4.0 * (cb + 5.0) { cands.push((c / (cb + 5.0), format!("proc:{}", name), format!("{} usou {}% de um núcleo", name, n(c, 0)))); }
            let f = pw.iter().map(|x| val(&x.faults, name)).fold(0.0, f64::max); let fb = med(pb.iter().map(|x| val(&x.faults, name)));
            if f >= 100.0 && f >= 6.0 * (fb + 10.0) { cands.push((f / (fb + 10.0), format!("faltas:{}", name), format!("{} leu {} páginas/s do disco", name, n(f, 0)))); }
        }
    }
    if let Some(top) = cands.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)) { return (top.1, top.2); }
    if cpu_busy >= 0.6 * ms { return ("jogo-cpu".into(), "no próprio jogo (CPU): compilação de shader ou carregamento de área".into()); }
    if gpu_busy >= 0.6 * ms { return ("jogo-gpu".into(), "no próprio jogo (GPU): cena pesada ou troca de recursos".into()); }
    ("espera".into(), "espera de sincronização (VSync / fila de frames), sem culpado externo".into())
}
const DISK_READS: &str = r"\PhysicalDisk(*)\Disk Read Bytes/sec";
/// where the pagefile lives and where the game is installed: tells a paging stutter from the game streaming its own files
#[derive(Clone, Default)] pub struct Drives { pub pagefile: Vec<char>, pub game: Option<char> }
pub fn drives_for(game: &str) -> Drives {
    let pagefile = crate::guards::pagefiles().iter().filter_map(|f| f.0.chars().next()).map(|c| c.to_ascii_uppercase()).collect();
    let game = procs::snapshot().into_iter().find(|p| eq_ic(&p.name, game)).and_then(|p| nt_drive(&procs::image_path(p.pid)));
    Drives { pagefile, game }
}
/// a "disco" verdict gets the physical disk that read the most in the stutter's window and what lives there (2026-12-04: Rocket
/// League's stutters were 43 % disk reads with the game on the SATA SSD and the pagefile on the NVMe; this tells them apart)
pub fn attribute_disks(v: (String, String), t: f64, ms: f64, sys: &[SysSample], d: &Drives) -> (String, String) {
    if v.0 != "disco" { return v; }
    let mut top: Option<(String, f64)> = None;
    for s in sys.iter().filter(|x| x.t >= t - ms - 150.0 && x.t <= t + 100.0) {
        for (letters, mbs) in &s.disks { if top.as_ref().is_none_or(|x| *mbs > x.1) { top = Some((letters.clone(), *mbs)); } }
    }
    let Some((letters, mbs)) = top.filter(|x| x.1 >= 1.0) else { return v };
    let has = |c: char| letters.contains(&format!("{}:", c));
    let role = if d.pagefile.iter().any(|c| has(*c)) && d.game.is_some_and(has) { " — disco do pagefile e do jogo" }
        else if d.pagefile.iter().any(|c| has(*c)) { " — onde fica o pagefile: memória paginada" }
        else if d.game.is_some_and(has) { " — onde está o jogo: o jogo lendo os próprios arquivos" } else { "" };
    let head = v.1.split(" — ").next().unwrap_or(&v.1).to_string();
    (format!("disco:{}", letters), format!("{} · {} lendo {} MB/s{}", head, letters, n(mbs, 0), role))
}
pub fn kind_label(k: &str) -> String {
    if let Some(x) = k.strip_prefix("proc:") { return format!("{} usando CPU", x); }
    if let Some(x) = k.strip_prefix("faltas:") { return format!("{} lendo do disco", x); }
    if let Some(x) = k.strip_prefix("disco:") { return format!("leitura de disco ({})", x); }
    match k { "disco" => "leitura de disco", "driver" => "driver (DPC/interrupção)", "jogo-cpu" => "o próprio jogo (CPU)", "jogo-gpu" => "o próprio jogo (GPU)", _ => "sincronização" }.into()
}

/// image -> (cpu time 100 ns, hard faults), summed over instances
pub fn proc_totals() -> HashMap<String, (f64, f64)> {
    let mut r: HashMap<String, (f64, f64)> = HashMap::new();
    for p in procs::snapshot() { let e = r.entry(p.name).or_default(); e.0 += p.cpu as f64; e.1 += p.hard_faults as f64; }
    r
}

// ---------------------------------------------------------------- live session
#[derive(Default)]
struct Per {
    det: Detector, cols: Option<[usize; 4]>, clock_offset: f64, frames: u64, pending: Vec<Stutter>, session: Vec<Stutter>,
    sys: Vec<SysSample>, procs: Vec<ProcSample>, last_t: Option<f64>, fts: Vec<f32>, drives: Drives, game: String, disk_hits: Vec<f64>, last_disk_force: Option<Instant>,
    focus: Focus, any_focus: bool,   // any_focus: recorded captures and --perito-live, where focus is unknown or doesn't matter
}
static PER: Mutex<Option<Per>> = Mutex::new(None);
static PM: Mutex<Option<Child>> = Mutex::new(None);
static SAMPLER_ON: AtomicBool = AtomicBool::new(false);
static SESSION: Mutex<(Ft, Ft)> = Mutex::new((MIN, MIN));   // start, last in front
static CLOCK: OnceLock<Instant> = OnceLock::new();
fn clock_ms() -> f64 { CLOCK.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0 }
fn per<R>(f: impl FnOnce(&mut Per) -> R) -> R { f(PER.lock().unwrap().get_or_insert_with(Default::default)) }
fn reset(game: &str) { per(|p| { *p = Per { clock_offset: f64::MAX, game: game.into(), ..Default::default() }; }); }
fn set_drives(d: Drives) { per(|p| p.drives = d); }

pub fn tick(_e: &mut Engine, s: &S) {
    let in_game = s.front_kind == "jogo";
    if in_game { SESSION.lock().unwrap().1 = now(); }
    let running = { let mut pm = PM.lock().unwrap(); pm.as_mut().map(|c| c.try_wait().ok().flatten().is_none()) };
    if let Some(alive) = running {
        let game = per(|p| p.game.clone()); let last = SESSION.lock().unwrap().1;
        if !alive || secs(now(), last) > 30.0 || (in_game && !eq_ic(&s.front, &game)) { end_session(); }
    }
    if in_game && PM.lock().unwrap().is_none() && policy_on("p3") { start_session(&s.front); }
    per(|p| process_pending(p, false));
}

fn exe_dir() -> std::path::PathBuf { std::env::current_exe().ok().and_then(|p| p.parent().map(|x| x.to_path_buf())).unwrap_or_default() }
static PM_MISSING: AtomicBool = AtomicBool::new(false);
pub fn start_session(game: &str) {
    let exe = exe_dir().join("PresentMon.exe");
    if !exe.exists() { if !PM_MISSING.swap(true, Ordering::SeqCst) { log(&format!("perito: PresentMon.exe ausente em {}", exe.display())); } return; }
    reset(game); set_drives(drives_for(game));
    let child = Command::new(&exe).args(["--process_name", &format!("{}.exe", game), "--output_stdout", "--v2_metrics", "--no_console_stats", "--stop_existing_session", "--session_name", "OmegaPerito", "--terminate_on_proc_exit"])
        .stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null()).creation_flags(0x08000000).spawn();   // CREATE_NO_WINDOW
    let Ok(mut child) = child else { log("perito: PresentMon não iniciou"); return };
    kill_with_us(child.as_raw_handle() as HANDLE);
    let out = child.stdout.take().unwrap();
    std::thread::spawn(move || { for l in BufReader::new(out).lines().map_while(Result::ok) { on_frame_line(&l, false); } });
    *PM.lock().unwrap() = Some(child); *SESSION.lock().unwrap() = (now(), now());
    SAMPLER_ON.store(true, Ordering::SeqCst); std::thread::spawn(sampler_loop);
    log(&format!("perito: sessão iniciada em {} (políticas: {})", game, policies_on()));
    guard("cérebro", || crate::brain::prepare(game));
}
// PresentMon is killed with us: a job object with KILL_ON_JOB_CLOSE
fn kill_with_us(h: HANDLE) {
    static JOB: Mutex<usize> = Mutex::new(0);
    let mut j = JOB.lock().unwrap();
    if *j == 0 {
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) }; let mut info = [0u8; 144];
        info[16..20].copy_from_slice(&0x2000u32.to_le_bytes());   // BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        unsafe { SetInformationJobObject(job, 9, info.as_ptr() as _, 144) }; *j = job as usize;
    }
    unsafe { AssignProcessToJobObject(*j as HANDLE, h) };
}
fn num(s: &str) -> Option<f64> { s.trim().parse().ok() }
/// one PresentMon CSV line; `offline` = a recorded capture (times as recorded, shorter warm-up)
pub fn on_frame_line(line: &str, offline: bool) {
    // recorded captures start with a UTF-8 BOM (C#'s File.ReadLines dropped it silently; here it hid the header: 0 frames read)
    let now_ms = clock_ms(); let f: Vec<&str> = line.trim_start_matches('\u{feff}').split(',').collect();
    per(|p| {
        let Some(c) = p.cols else {
            if f[0] == "Application" { let ix = |n: &str| f.iter().position(|x| *x == n); if let (Some(a), Some(b), Some(c), Some(d)) = (ix("CPUStartTime"), ix("FrameTime"), ix("CPUBusy"), ix("GPUBusy")) { p.cols = Some([a, b, c, d]); } }
            return;
        };
        if f.len() <= *c.iter().max().unwrap() { return; }
        let (Some(cs), Some(ft)) = (num(f[c[0]]), num(f[c[1]])) else { return };
        let (cb, gb_) = (num(f[c[2]]).unwrap_or(0.0), num(f[c[3]]).unwrap_or(0.0));
        if ft >= 1000.0 { return; }   // a gap with no frames (alt-tab, minimized, loading) is not a stutter
        if !offline { p.clock_offset = p.clock_offset.min(now_ms - (cs + ft)); }   // lowest latency seen = best alignment
        let t = cs + ft + if offline { 0.0 } else { p.clock_offset };
        if !offline && !p.any_focus && !p.focus.steady(t - ft, t) { p.det = Detector::default(); return; }   // its pace out of focus is not its pace
        p.frames += 1;
        if p.frames > if offline { 120 } else { 600 } { p.fts.push(ft as f32); }   // benchmark: every frame after the loading seconds
        if p.det.feed(ft) && p.frames > if offline { 120 } else { 600 } {   // skip the loading seconds
            let merged = p.last_t.filter(|lt| t - lt < 250.0).and_then(|lt| p.pending.iter_mut().find(|x| x.t == lt));
            match merged {
                Some(st) => { if ft > st.ms { st.ms = ft; st.cpu_busy = cb; st.gpu_busy = gb_; st.t = t; p.last_t = Some(t); } }
                None => { p.pending.push(Stutter { t, ms: ft, cpu_busy: cb, gpu_busy: gb_, ..Default::default() }); p.last_t = Some(t); }
            }
        }
    });
}
pub fn is_game(path: &str, game: &str) -> bool { let f = path.rsplit('\\').next().unwrap_or(""); eq_ic(f, game) || eq_ic(f, &format!("{}.exe", game)) }
fn sampler_loop() {
    let q = Pdh::open(&[r"\Memory\Page Reads/sec", r"\PhysicalDisk(_Total)\Disk Read Bytes/sec", r"\Processor(_Total)\% DPC Time", r"\Processor(_Total)\% Interrupt Time", DISK_READS]);
    let game = per(|p| p.game.clone()); let mut fg = (0, false);
    let mut prev: Option<HashMap<String, (f64, f64)>> = None; let mut prev_t = 0.0; let mut k = 0u64;
    while SAMPLER_ON.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(100)); q.collect(); let t = clock_ms();
        let g = |p: &str| { let v = q.get(p, true); if v.is_nan() { 0.0 } else { v } };
        let disks = q.array(DISK_READS).into_iter().filter(|(n, _)| n != "_Total").map(|(n, v)| (n.split_once(' ').map(|x| x.1.to_string()).unwrap_or(n), v / 1048576.0)).collect();
        let smp = SysSample { t, page_reads: g(r"\Memory\Page Reads/sec"), disk_mb: g(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec") / 1048576.0, dpc: g(r"\Processor(_Total)\% DPC Time"), isr: g(r"\Processor(_Total)\% Interrupt Time"), disks };
        let mut ps = None; k += 1;
        if k % 3 == 0 {
            let cur = proc_totals();
            if let Some(pv) = &prev {
                let dt = (t - prev_t) / 1000.0; let mut s = ProcSample { t, ..Default::default() };
                for (name, v) in &cur { if let Some(o) = pv.get(name) {
                    let c = (v.0 - o.0).max(0.0) / (dt * 1e7) * 100.0; let fl = (v.1 - o.1).max(0.0) / dt;
                    if c >= 1.0 { s.cpu.insert(name.clone(), c); } if fl >= 1.0 { s.faults.insert(name.clone(), fl); }
                } }
                ps = Some(s);
            }
            prev = Some(cur); prev_t = t;
        }
        let pid = procs::fg_pid(); if pid != fg.0 { fg = (pid, is_game(&procs::image_path(pid), &game)); }
        per(|p| { p.focus.see(t, fg.1); p.sys.push(smp); p.sys.retain(|x| x.t >= t - 15000.0); if let Some(s) = ps { p.procs.push(s); p.procs.retain(|x| x.t >= t - 15000.0); } });
    }
}
/// stutters whose window is fully sampled (1 s later) get their verdict; `all` at session end
fn process_pending(p: &mut Per, all: bool) {
    let now_ms = clock_ms();
    let (due, keep): (Vec<Stutter>, Vec<Stutter>) = std::mem::take(&mut p.pending).into_iter().partition(|x| all || x.t + 1000.0 < now_ms);
    p.pending = keep;
    for mut st in due {
        if !p.any_focus && !p.focus.steady(st.t - st.ms, st.t + 500.0) { continue; }   // the hitch of leaving the game
        let (k, t) = attribute_disks(attribute(st.t, st.ms, st.cpu_busy, st.gpu_busy, &p.game, &p.sys, &p.procs), st.t, st.ms, &p.sys, &p.drives); st.kind = k; st.text = t;
        // memory running short mid-game: 3 disk-read stutters in 5 min -> P1 compresses idle apps NOW
        if st.kind.starts_with("disco") || st.kind.starts_with("faltas:") {
            p.disk_hits.push(now_ms); p.disk_hits.retain(|x| *x >= now_ms - 300000.0);
            if p.disk_hits.len() >= 3 && p.last_disk_force.is_none_or(|x| x.elapsed().as_secs() >= 600) {
                p.last_disk_force = Some(Instant::now()); crate::brain::BRAIN_FORCE.store(true, Ordering::SeqCst);
                log(&format!("perito: {} travadas de leitura de disco em 5 min → P1 agora", p.disk_hits.len()));
            }
        }
        append(&hf("stutters.log"), &format!("{} {} {} ms · {}\r\n", fmt_time(now(), "yyyy-MM-dd HH:mm:ss"), p.game, n(st.ms, 0), st.text));
        p.session.push(st);
    }
}
pub fn end_session() {
    if let Some(mut c) = PM.lock().unwrap().take() { let _ = c.kill(); let _ = c.wait(); }
    SAMPLER_ON.store(false, Ordering::SeqCst);
    let (game, all, fts, m) = per(|p| { process_pending(p, true); (p.game.clone(), p.session.clone(), std::mem::take(&mut p.fts), p.focus.front_ms / 60000.0) });
    let start = SESSION.lock().unwrap().0;
    guard("cérebro", || crate::brain::finish(&game, &all.iter().map(|x| x.kind.clone()).collect::<Vec<_>>(), m));   // always releases what it contained
    if m < 3.0 && all.is_empty() { return; }   // a quick look at the game: nothing to say
    let title = if all.is_empty() { format!("{}: sessão lisa", game) } else { format!("{}: {} travada{} em {} min", game, all.len(), if all.len() == 1 { "" } else { "s" }, n(m, 0)) };
    let sub = summary(&all, m) + &fps_text(&fts);
    emit(if all.is_empty() { "info" } else { "warn" }, &title, &sub);
    act(now(), &format!("perito: {} · {}", title, sub));
    let mut lines = vec![title, sub, format!("políticas: {}", policies_on()), "medidor: só com o jogo na frente".into(), String::new()];
    if let Some(t0) = all.first().map(|x| x.t) { lines.extend(all.iter().map(|x| format!("{:>8} s  {:>6} ms  {}", n((x.t - t0) / 1000.0, 1), n(x.ms, 0), x.text))); }
    let _ = std::fs::write(hf(&format!("stutter-{}-{}.txt", game, fmt_time(start, "yyyyMMdd-HHmm"))), lines.join("\r\n") + "\r\n");
}
/// benchmark numbers from the session's frame times: average FPS, 1 % low and 0.1 % low (FPS at the 99th / 99.9th
/// percentile frame time, the PresentMon/CapFrameX "P1"/"P0.1" convention); None with fewer than 1000 frames
pub fn fps_stats(fts: &[f32]) -> Option<(f64, f64, f64)> {
    if fts.len() < 1000 { return None; }
    let mut s: Vec<f32> = fts.to_vec(); s.sort_by(|a, b| a.total_cmp(b));
    let pct = |q: f64| s[((s.len() as f64 * q) as usize).min(s.len() - 1)] as f64;
    let mean = s.iter().map(|x| *x as f64).sum::<f64>() / s.len() as f64;
    Some((1000.0 / mean, 1000.0 / pct(0.99), 1000.0 / pct(0.999)))
}
fn fps_text(fts: &[f32]) -> String {
    fps_stats(fts).map(|(a, l1, l01)| format!(" · {} FPS médio, 1% low {}, 0.1% low {}", n(a, 0), n(l1, 0), n(l01, 0))).unwrap_or_default()
}
/// which policies were on: what an A/B between sessions groups by
pub fn policies_on() -> String {
    ["p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8"].iter().filter(|p| policy_on(p)).map(|p| p.to_uppercase()).collect::<Vec<_>>().join(" ")
}
pub fn summary(all: &[Stutter], m: f64) -> String {
    if all.is_empty() { return format!("nenhuma travada em {} min de jogo", n(m, 0)); }
    let mut by: HashMap<&str, usize> = HashMap::new(); for x in all { *by.entry(&x.kind).or_default() += 1; }
    let top = by.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).unwrap();
    let p = periodicity(&all.iter().map(|x| x.t / 1000.0).collect::<Vec<_>>());
    format!("mais comum: {} ({}x){} · pior {} ms", kind_label(top.0), top.1,
        if p > 0.0 { format!(" · periódica a cada {} s (software consultando hardware?)", n(p, 1)) } else { String::new() }, n(all.iter().map(|x| x.ms).fold(0.0, f64::max), 0))
}
/// dashboard: the last game sessions + what the brain knows per game
pub fn sessions_json() -> String {
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(home()).into_iter().flatten().flatten()
        .filter(|e| { let n = e.file_name().to_string_lossy().to_string(); n.starts_with("stutter-") && n.ends_with(".txt") })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let rows: Vec<String> = files.iter().take(8).map(|(t, f)| {
        let text = std::fs::read_to_string(f).unwrap_or_default(); let mut l = text.lines();
        let ft = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64 / 100 + 116444736000000000).unwrap_or(0);
        format!("{{\"at\":\"{}\",\"title\":\"{}\",\"sub\":\"{}\"}}", fmt_time(ft, "dd/MM HH:mm"), j(l.next().unwrap_or("")), j(l.next().unwrap_or("")))
    }).collect();
    format!("{{\"sessions\":[{}],\"brain\":{}}}", rows.join(","), crate::brain::brain_json_text())
}
/// frames read and stutters found in a capture's text (self-test)
pub fn analyse_text(name: &str, text: &str) -> (u64, usize) {
    reset(name); per(|p| p.any_focus = true);
    for l in text.lines() { on_frame_line(l, true); }
    per(|p| { process_pending(p, true); (p.frames, p.session.len()) })
}
pub fn offline(csv: &str) -> i32 {
    let game = std::path::Path::new(csv).canonicalize().ok().and_then(|p| p.parent().and_then(|d| d.file_name()).map(|x| x.to_string_lossy().to_string())).unwrap_or_default();
    reset(&game); per(|p| p.any_focus = true);
    for l in std::fs::read_to_string(csv).unwrap_or_default().lines() { on_frame_line(l, true); }
    let (all, frames, median, fts) = per(|p| { process_pending(p, true); (p.session.clone(), p.frames, p.det.median(), p.fts.clone()) });
    println!("{}: {} quadros · mediana {} ms · {} travadas{}", game, frames, n(median, 1), all.len(), fps_text(&fts));
    if !all.is_empty() { println!("  {}", summary(&all, 0.0)); }
    let mut by: HashMap<String, usize> = HashMap::new(); for x in &all { *by.entry(x.kind.clone()).or_default() += 1; }
    for (k, v) in by { println!("  {}: {}", kind_label(&k), v); }
    0
}
/// `front`: count as in a game session, only while `app` is in front
pub fn live(app: &str, secs_: u64, front: bool) -> i32 {
    start_session(app); per(|p| p.any_focus = !front); if PM.lock().unwrap().is_none() { println!("PresentMon não iniciou"); return 1; }
    for _ in 0..secs_ { std::thread::sleep(std::time::Duration::from_secs(1)); per(|p| process_pending(p, false)); }
    if let Some(mut c) = PM.lock().unwrap().take() { let _ = c.kill(); }
    SAMPLER_ON.store(false, Ordering::SeqCst); std::thread::sleep(std::time::Duration::from_millis(300));
    per(|p| {
        process_pending(p, true);
        let line = format!("{}: {} quadros em {} s · mediana {} ms · alinhamento {} ms · amostras do sistema {} (15 s) · retratos de processos {} ({} apps com CPU) · {} travadas{} · {} s na frente",
            app, p.frames, secs_, n(p.det.median(), 1), n(if p.clock_offset == f64::MAX { 0.0 } else { p.clock_offset }, 0), p.sys.len(), p.procs.len(),
            p.procs.last().map(|x| x.cpu.len()).unwrap_or(0), p.session.len(), fps_text(&p.fts), n(p.focus.front_ms / 1000.0, 1));
        println!("{}", line); log(&format!("perito-live: {}", line));   // also in the log: a run from a scheduled task has no console
        for s in p.session.iter().take(5) { println!("  {} ms · {}", n(s.ms, 0), s.text); }
    });
    0
}
