// Omega GPU layer 2.0 — Rust port of gpu\agent\OmegaGpu.cs. Runs next to the official NVIDIA driver, never inside it:
// NVML for telemetry, NVAPI Driver Settings for the driver's profile database. Same CLI, files, journals and rules as the C#.
//   omega-gpu.exe --watch          background layer (logon task): driver watcher, game sessions, rules, telemetry, guardian
//   omega-gpu.exe --status         driver, capabilities, rules, last sessions
//   omega-gpu.exe --backup         full driver-settings backup (official NvAPI_DRS_SaveSettingsToFile)
//   omega-gpu.exe --restore [file] load a backup back into the driver (default: newest) — needs admin
//   omega-gpu.exe --rule <name> on|off
//   omega-gpu.exe --vrr | --vrr-apply | --vrr-revert   VRR state / sync preset by hand
//   omega-gpu.exe --exp <name> <game.exe> on|off       per-game experiment (journaled, guardian-protected); --exp list
//   omega-gpu.exe --selftest
// State: %USERPROFILE%\.omega\gpu\  (log.txt, state.txt, sessions\, backups\, rules.txt)
#![windows_subsystem = "windows"]
mod nv;
mod settings;
mod sys;

use nv::{Drs, NOT_FOUND, NO_ADMIN};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;
use sys::*;

// %USERPROFILE%\.omega\gpu, not AppData: a packaged (MSIX) caller would see a virtualized AppData
fn home() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\gpu") }
fn hf(name: &str) -> PathBuf { home().join(name) }

fn main() {
    for d in ["", "sessions", "backups"] { let _ = fs::create_dir_all(home().join(d)); }
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cmd = a.first().map(String::as_str).unwrap_or("--status");
    if cmd != "--watch" { unsafe { AttachConsole(u32::MAX) }; } // windows subsystem: CLI output to the parent console
    let arg = |i: usize| a.get(i).map(String::as_str);
    let code = match (cmd, arg(1), arg(2), arg(3)) {
        ("--watch", ..) => watch(),
        ("--status", ..) => status(),
        ("--backup", ..) => { let f = backup("manual"); println!("{}", f.clone().unwrap_or_else(|| "falhou (veja log.txt)".into())); if f.is_some() { 0 } else { 1 } }
        ("--restore", f, ..) => if restore(f) { 0 } else { 1 },
        ("--rule", Some(r), Some(v), _) => { set_rule(r, v == "on"); println!("{} = {}", r, if rule_on(r) { "on" } else { "off" }); 0 }
        ("--selftest", ..) => selftest(),
        ("--vrr", ..) => {
            let b = nv::vrr_bits();
            println!("VRR: possível={} ligado={} pedido={} emModoVRR={} | monitor {} Hz | preset aplicado: {}", (b >> 1) & 1, b & 1, (b >> 2) & 1, (b >> 4) & 1, refresh_hz(), if vrr_ledger().exists() { "sim" } else { "não" });
            0
        }
        ("--exp", Some("list"), ..) => { for l in exp_lines() { println!("{}", l); } 0 }
        ("--exp", Some(n), Some(exe), Some(v)) => if if v == "on" { exp_apply(n, exe) } else { exp_revert(n, exe, "manual") } { 0 } else { 1 },
        ("--vrr-apply", ..) => { vrr_apply("manual"); if vrr_ledger().exists() { 0 } else { 1 } }
        ("--vrr-revert", ..) => { vrr_revert("manual"); if vrr_ledger().exists() { 1 } else { 0 } }
        _ => { println!("uso: --watch | --status | --backup | --restore [arquivo] | --rule <nome> on|off | --selftest"); 2 }
    };
    std::process::exit(code);
}

// ---------------------------------------------------------------- log / state
fn log(line: &str) {
    let f = hf("log.txt");
    if fs::metadata(&f).map(|m| m.len() > 1 << 20).unwrap_or(false) { let _ = fs::copy(&f, hf("log.txt.1")); let _ = fs::remove_file(&f); }
    let text = format!("{} {}\r\n", fmt(&local_now(), "yyyy-MM-dd HH:mm:ss"), line);
    if let Err(e) = fs::OpenOptions::new().create(true).append(true).open(&f).and_then(|mut h| h.write_all(text.as_bytes())) {
        let _ = fs::OpenOptions::new().create(true).append(true).open(hf("log-error.txt"))
            .and_then(|mut h| h.write_all(format!("{} {} | {}\r\n", fmt(&local_now(), "yyyy-MM-ddTHH:mm:ss"), e, line).as_bytes()));
    }
}
fn read_lines(p: &Path) -> Vec<String> {
    fs::read_to_string(p).map(|s| s.trim_start_matches('\u{feff}').lines().map(str::to_owned).collect()).unwrap_or_default()
}
/// key=value file, in file order
fn read_kv(name: &str) -> Vec<(String, String)> {
    read_lines(&hf(name)).iter().filter_map(|l| l.find('=').filter(|&i| i > 0).map(|i| (l[..i].to_owned(), l[i + 1..].to_owned()))).collect()
}
fn kv_get<'a>(kv: &'a [(String, String)], k: &str) -> Option<&'a str> { kv.iter().rev().find(|(a, _)| a == k).map(|(_, v)| v.as_str()) }
fn kv_set(kv: &mut Vec<(String, String)>, k: &str, v: &str) {
    match kv.iter_mut().find(|(a, _)| a == k) { Some(e) => e.1 = v.to_owned(), None => kv.push((k.to_owned(), v.to_owned())) }
}
fn write_kv(name: &str, kv: &[(String, String)]) {
    let f = hf(name);
    let tmp = hf(&format!("{}.tmp", name));
    let body: String = kv.iter().map(|(k, v)| format!("{}={}\r\n", k, v)).collect();
    if fs::write(&tmp, body).is_ok() { let _ = fs::rename(&tmp, &f); }
}
// rules default ON; rules.txt holds explicit choices
fn rule_on(r: &str) -> bool { kv_get(&read_kv("rules.txt"), r) != Some("off") }
fn set_rule(r: &str, on: bool) {
    let mut d = read_kv("rules.txt");
    kv_set(&mut d, r, if on { "on" } else { "off" });
    write_kv("rules.txt", &d);
    log(&format!("regra {} -> {}", r, if on { "on" } else { "off" }));
}

// ---- events for the Omega island (the dock's agent tails this file and forwards each line)
fn emit(level: &str, title: &str, sub: &str) {
    let f = hf("events.jsonl");
    if fs::metadata(&f).map(|m| m.len() > 65536).unwrap_or(false) { let _ = fs::remove_file(&f); }
    let j = |v: &str| v.replace('\\', "\\\\").replace('"', "'").replace('\r', " ").replace('\n', " ");
    let line = format!("{{\"type\":\"gpu\",\"level\":\"{}\",\"title\":\"{}\",\"sub\":\"{}\"}}\n", j(level), j(title), j(sub));
    let _ = fs::OpenOptions::new().create(true).append(true).open(&f).and_then(|mut h| h.write_all(line.as_bytes()));
}
fn stem(exe: &str) -> &str { Path::new(exe).file_stem().and_then(|s| s.to_str()).unwrap_or(exe) }

// settings the layer may manage; validated against every new driver before any use
const MANAGED: [(&str, u32); 7] = [("PowerMode", 0x1057EB71), ("VSync", 0x00A879CF), ("MaxPreRendered", 0x007BA09E), ("FpsLimiter", 0x10835002),
    ("ShaderCache", 0x00198FFF), ("ShaderCacheMaxSize", 0x00AC8497), ("GSyncGlobal", 0x1194F158)];

// ---------------------------------------------------------------- rule "vrr-sync"
// With VRR confirmed by the driver: VSync forced in the driver + FPS cap at refresh-3, so frames never leave the VRR window.
// Previous values journaled in vrr-ledger.txt; reverted if VRR stays absent for 2 sessions or the guardian fires.
const VSYNC_ID: u32 = 0x00A879CF;
const VSYNC_FORCE_ON: u32 = 0x47814940;
const FRL_ID: u32 = 0x10835002;
fn vrr_ledger() -> PathBuf { hf("vrr-ledger.txt") }
fn hex_or_default(v: Option<u32>) -> String { v.map(|x| format!("{:08X}", x)).unwrap_or_else(|| "default".into()) }
fn vrr_apply(why: &str) {
    if vrr_ledger().exists() { return; }
    let hz = refresh_hz();
    if hz < 100 { log(&format!("vrr-sync: monitor a {} Hz, preset não se aplica", hz)); return; }
    let cap = (hz - 3) as u32;
    backup("pre-vrr");
    let r = || -> Result<(), String> {
        let s = Drs::open()?;
        let g = s.global()?;
        let (v0, f0) = (s.own(g, VSYNC_ID)?, s.own(g, FRL_ID)?);
        let (a, b) = (s.set_dword(g, VSYNC_ID, VSYNC_FORCE_ON)?, s.set_dword(g, FRL_ID, cap)?);
        if a != 0 || b != 0 { log(&format!("vrr-sync: escrita recusada (VSync rc={}, FPS rc={}); nada foi gravado", a, b)); return Ok(()); } // closing without commit discards
        let c = s.commit()?;
        if c != 0 { log(&format!("vrr-sync: commit rc={}; nada foi gravado", c)); return Ok(()); }
        let body = format!("at={}\r\nVSync={}\r\nFpsLimiter={}\r\ncap={}\r\n", fmt(&local_now(), "yyyy-MM-ddTHH:mm:ss"), hex_or_default(v0), hex_or_default(f0), cap);
        fs::write(vrr_ledger(), body).map_err(|e| e.to_string())?;
        log(&format!("regra vrr-sync aplicada ({}): VSync forçado no driver + limite de {} FPS", why, cap));
        emit("info", "G-SYNC ativo", &format!("VSync no driver + limite de {} FPS: imagem lisa, sem rasgo", cap));
        Ok(())
    };
    if let Err(e) = r() { log(&format!("vrr-sync: {}", e)); }
}
fn vrr_revert(why: &str) {
    if !vrr_ledger().exists() { return; }
    let kv = read_kv("vrr-ledger.txt");
    let r = || -> Result<(), String> {
        let s = Drs::open()?;
        let g = s.global()?;
        for (key, id) in [("VSync", VSYNC_ID), ("FpsLimiter", FRL_ID)] {
            let rc = match kv_get(&kv, key) {
                None | Some("default") => s.restore_default(g, id)?,
                Some(old) => s.set_dword(g, id, u32::from_str_radix(old, 16).map_err(|e| e.to_string())?)?,
            };
            if rc != 0 && rc != NOT_FOUND { log(&format!("vrr-sync: reverter {} rc={}", key, rc)); }
        }
        let c = s.commit()?;
        if c != 0 { log(&format!("vrr-sync: commit da reversão rc={}", c)); return Ok(()); }
        let _ = fs::remove_file(vrr_ledger());
        log(&format!("regra vrr-sync revertida ({})", why));
        emit("warn", "Ajuste de G-SYNC desfeito", why);
        Ok(())
    };
    if let Err(e) = r() { log(&format!("vrr-sync revert: {}", e)); }
}

// ---------------------------------------------------------------- per-game experiments (experiments.txt: name|exe|id|old|at)
// "rbar": Resizable BAR on (0x000F00BA = 1), the value NVIDIA's own profiles use for whitelisted games. Takes effect the next
// time the game starts; kept only if measured better.
const EXPERIMENTS: [(&str, u32, u32); 1] = [("rbar", 0x000F00BA, 1)];
fn exp_file() -> PathBuf { hf("experiments.txt") }
fn exp_lines() -> Vec<String> { read_lines(&exp_file()).into_iter().filter(|l| !l.trim().is_empty()).collect() }
fn exp_apply(name: &str, exe: &str) -> bool {
    let Some(&(_, id, val)) = EXPERIMENTS.iter().find(|e| e.0 == name) else { println!("experimento desconhecido: {}", name); return false };
    let exe = exe.to_lowercase();
    if exp_lines().iter().any(|l| l.starts_with(&format!("{}|{}|", name, exe))) { println!("já ativo"); return true; }
    backup(&format!("pre-exp-{}", name));
    let r = || -> Result<bool, String> {
        let s = Drs::open()?;
        let Some(prof) = s.find_app(&exe)? else { println!("o driver não tem perfil para {}", exe); return Ok(false) };
        let old = s.own(prof, id)?;
        let a = s.set_dword(prof, id, val)?;
        if a == NO_ADMIN { println!("perfis de jogos exigem administrador: rode este comando elevado (UAC)"); log(&format!("exp {}: sem privilégio de admin", name)); return Ok(false); }
        if a != 0 { log(&format!("exp {}: escrita rc={}", name, a)); println!("escrita recusada rc={}", a); return Ok(false); }
        let c = s.commit()?;
        if c != 0 { log(&format!("exp {}: commit rc={}", name, c)); return Ok(false); }
        let line = format!("{}|{}|{:08X}|{}|{}\r\n", name, exe, id, hex_or_default(old), fmt(&local_now(), "yyyy-MM-ddTHH:mm:ss"));
        fs::OpenOptions::new().create(true).append(true).open(exp_file()).and_then(|mut h| h.write_all(line.as_bytes())).map_err(|e| e.to_string())?;
        log(&format!("experimento {} ligado em {} (vale na próxima abertura do jogo)", name, exe));
        emit("info", &format!("Experimento {} ligado", name), &format!("{} · vale na próxima vez que o jogo abrir", stem(&exe)));
        println!("ok");
        Ok(true)
    };
    r().unwrap_or_else(|e| { log(&format!("exp {}: {}", name, e)); println!("{}", e); false })
}
fn exp_revert(name: &str, exe: &str, why: &str) -> bool {
    let exe = exe.to_lowercase();
    let mut lines = exp_lines();
    let Some(pos) = lines.iter().position(|l| l.starts_with(&format!("{}|{}|", name, exe))) else { println!("não está ativo"); return true };
    let f: Vec<String> = lines[pos].split('|').map(str::to_owned).collect();
    let mut r = || -> Result<bool, String> {
        let id = u32::from_str_radix(&f[2], 16).map_err(|e| e.to_string())?;
        let s = Drs::open()?;
        if let Some(prof) = s.find_app(&exe)? {
            let rc = if f[3] == "default" { s.restore_default(prof, id)? } else { s.set_dword(prof, id, u32::from_str_radix(&f[3], 16).map_err(|e| e.to_string())?)? };
            if rc == NO_ADMIN {
                // the layer runs without admin: it can't undo a per-game change by itself, so it asks the user (island)
                log(&format!("exp {}: reverter exige admin ({})", name, why));
                emit("error", &format!("Experimento {} suspeito", name), &format!("{} · {} · peça para desfazer (precisa de UAC)", stem(&exe), why));
                println!("desfazer exige administrador: rode elevado");
                return Ok(false);
            }
            if rc != 0 && rc != NOT_FOUND { log(&format!("exp {}: reverter rc={}", name, rc)); return Ok(false); }
            let c = s.commit()?;
            if c != 0 { log(&format!("exp {}: commit rc={}", name, c)); return Ok(false); }
        }
        lines.remove(pos);
        fs::write(exp_file(), lines.iter().map(|l| format!("{}\r\n", l)).collect::<String>()).map_err(|e| e.to_string())?;
        log(&format!("experimento {} desligado em {} ({})", name, exe, why));
        emit(if why == "manual" { "info" } else { "warn" }, &format!("Experimento {} desligado", name), &format!("{} · {}", stem(&exe), why));
        println!("ok");
        Ok(true)
    };
    r().unwrap_or_else(|e| { log(&format!("exp {}: {}", name, e)); false })
}

// ---------------------------------------------------------------- backups
/// backups newest first
fn backups() -> Vec<(PathBuf, std::time::SystemTime)> {
    let mut v: Vec<_> = fs::read_dir(hf("backups")).into_iter().flatten().flatten()
        .filter(|e| { let n = e.file_name().to_string_lossy().to_string(); n.starts_with("drs-") && n.ends_with(".nvx") })
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?))).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}
fn backup(why: &str) -> Option<String> {
    let r = || -> Result<Option<String>, String> {
        let s = Drs::open()?;
        let f = hf("backups").join(format!("drs-{}-{}-{}.nvx", nv::driver_version().unwrap_or_else(|| "x".into()), fmt(&local_now(), "yyyyMMdd-HHmmss"), why));
        let fs_ = f.to_string_lossy().to_string();
        let rc = s.save_to_file(&fs_)?;
        if rc != 0 || !f.exists() { log(&format!("backup falhou rc={}", rc)); return Ok(None); }
        // keep the 12 newest; "-original"/"-inicial" (the state before the layer ever acted) are never pruned
        for (old, _) in backups().into_iter().filter(|(p, _)| { let n = p.to_string_lossy(); !n.contains("-original") && !n.contains("-inicial") }).skip(12) { let _ = fs::remove_file(old); }
        log(&format!("backup {} -> {} ({} KB)", why, f.file_name().unwrap().to_string_lossy(), fs::metadata(&f).map(|m| m.len()).unwrap_or(0) / 1024));
        Ok(Some(fs_))
    };
    r().unwrap_or_else(|e| { log(&format!("backup falhou: {}", e)); None })
}
fn restore(file: Option<&str>) -> bool {
    let file = match file { Some(f) => PathBuf::from(f), None => match backups().first() { Some(b) => b.0.clone(), None => { println!("nenhum backup"); return false } } };
    if !file.exists() { println!("nenhum backup"); return false; }
    let r = || -> Result<bool, String> {
        let s = Drs::open()?;
        let rc = s.load_from_file_and_commit(&file.to_string_lossy())?;
        log(&format!("restore {} rc={}", file.file_name().unwrap_or_default().to_string_lossy(), rc));
        println!("restore rc={}{}", rc, if rc == 0 { " (ok)" } else { " (precisa de admin?)" });
        Ok(rc == 0)
    };
    r().unwrap_or_else(|e| { log(&format!("restore falhou: {}", e)); println!("{}", e); false })
}

// ---------------------------------------------------------------- capability validation (per driver version)
fn capabilities() -> String {
    let mut parts = vec![format!("nvml={}", if nv::nvml().is_some() { "ok" } else { "falhou" })];
    let r = |parts: &mut Vec<String>| -> Result<(), String> {
        let s = Drs::open()?;
        let b = s.base()?;
        parts.push(format!("drs=ok({} perfis)", s.num_profiles()?));
        for (name, id) in MANAGED {
            let rc = s.probe(b, id)?.0;
            parts.push(format!("{}={}", name, if rc == 0 || rc == NOT_FOUND { "ok".to_string() } else { format!("incompat({})", rc) }));
        }
        Ok(())
    };
    if let Err(e) = r(&mut parts) { parts.push(format!("drs=falhou({})", e)); }
    parts.join(" ")
}
fn check_driver() {
    let mut st = read_kv("state.txt");
    let ver = nv::driver_version().unwrap_or_else(|| "desconhecido".into());
    let known = kv_get(&st, "driver").map(str::to_owned);
    if known.as_deref() == Some(ver.as_str()) && kv_get(&st, "caps").is_some() { return; }
    match &known {
        None => log(&format!("driver detectado: {}", ver)),
        Some(k) => {
            log(&format!("DRIVER ATUALIZADO: {} -> {} (cache de shaders foi zerado; jogos vão recompilar na 1ª vez)", k, ver));
            emit("info", "Driver NVIDIA atualizado", &format!("{} → {} · a 1ª partida de cada jogo pode travar (cache de shaders zerado)", k, ver));
        }
    }
    let caps = capabilities();
    log(&format!("revalidação: {}", caps));
    backup(&if known.is_none() { "inicial".to_string() } else { format!("pos-driver-{}", ver) });
    kv_set(&mut st, "driver", &ver);
    kv_set(&mut st, "caps", &caps);
    kv_set(&mut st, "capsAt", &fmt(&local_now(), "yyyy-MM-ddTHH:mm:ss"));
    kv_set(&mut st, "drsUsable", if caps.contains("drs=ok") && !caps.contains("incompat") { "yes" } else { "no" }); // DRS rules stay suspended when "no"
    write_kv("state.txt", &st);
}

// ---------------------------------------------------------------- game detection (no handle ever opened on the game)
const GAME_DIRS: [&str; 8] = [r"\steamapps\common\", r"\epic games\", r"\riot games\", r"\xboxgames\", r"\gog galaxy\games\", r"\ubisoft game launcher\games\", r"\ea games\", r"\games\"];
const LAUNCHER_DIRS: [&str; 6] = [r"\riot client\", r"\epic games\launcher\", r"\epic online services\", r"\wallpaper_engine\", r"\battle.net\", r"\minecraft launcher\"];
/// + the folders and programs added (or excluded) in the customization panel
fn is_game_path(p: &str) -> bool { settings::is_game(p, &GAME_DIRS, &LAUNCHER_DIRS) }
/// the game exe in front (lowercase file name), if any
fn foreground_game() -> Option<String> {
    let pid = foreground_pid();
    if pid == 0 { return None; }
    let p = image_path(pid);
    if is_game_path(&p) { p.rsplit('\\').next().map(str::to_owned) } else { None }
}

// ---------------------------------------------------------------- telemetry of a game session (1 sample / 2 s)
// Measured 2026-11-27 (The Last of Us Part I, 5 runs): without GameBarPresenceWriter avg FPS +8 %, 0.1 % low +16 %,
// stutters -35 %. Windows starts it when a game launches; it only publishes "playing X" to the Xbox profile.
#[derive(Default)]
struct Session {
    game: String, start: String, start_file: String, t0: Option<Instant>,
    samples: u32, power_cap: u32, thermal: u32, vram_high: u32, presence_kills: usize,
    clock_sum: f64, power_sum: f64, power_max: f64, temp_max: f64, util_sum: f64, vram_max: u64, vram_total: u64, pcie_min: u32,
    vrr_seen: bool, vrr_checks: u32,
}
impl Session {
    fn new(game: &str) -> Session {
        let t = local_now();
        Session { game: game.into(), start: fmt(&t, "yyyy-MM-ddTHH:mm:ss"), start_file: fmt(&t, "yyyyMMdd-HHmmss"), t0: Some(Instant::now()), pcie_min: 99, ..Default::default() }
    }
    fn minutes(&self) -> f64 { self.t0.map(|t| t.elapsed().as_secs_f64() / 60.0).unwrap_or(0.0) }
    fn add(&mut self, x: &nv::Sample) {
        self.samples += 1;
        self.clock_sum += x.clock as f64;
        self.power_sum += x.power_mw as f64 / 1000.0;
        self.power_max = self.power_max.max(x.power_mw as f64 / 1000.0);
        self.temp_max = self.temp_max.max(x.temp as f64);
        self.util_sum += x.util as f64;
        if x.reasons & 0x4 != 0 { self.power_cap += 1; }
        if x.reasons & 0x60 != 0 { self.thermal += 1; }
        self.vram_max = self.vram_max.max(x.used);
        self.vram_total = x.total;
        if x.total > 0 && x.used * 100 / x.total >= 95 { self.vram_high += 1; }
        if x.util > 50 { self.pcie_min = self.pcie_min.min(x.pcie_gen); }
    }
}
fn warnings(s: &Session) -> Vec<String> {
    let n = s.samples as f64;
    let pct = |k: u32| (100.0 * k as f64 / n) as i32;
    let mut w = Vec::new();
    if s.vram_high as f64 / n > 0.10 { w.push(format!("VRAM >= 95% em {}% do tempo: texturas/resolução acima dos 8 GB (risco de travadas)", pct(s.vram_high))); }
    if s.power_cap as f64 / n > 0.25 { w.push(format!("limite de energia em {}% do tempo", pct(s.power_cap))); }
    if s.thermal as f64 / n > 0.05 { w.push(format!("limite térmico em {}% do tempo", pct(s.thermal))); }
    if s.pcie_min < 4 && s.pcie_min != 99 { w.push(format!("PCIe caiu para Gen{} sob carga", s.pcie_min)); }
    w
}
fn end_session(s: &Session) {
    if s.samples < 5 { return; }
    let n = s.samples as f64;
    let warn = warnings(s);
    if s.vram_high as f64 / n > 0.10 {
        emit("warn", &format!("VRAM no limite em {}", stem(&s.game)), &format!("{}% do tempo acima de 95% dos 8 GB · baixe as texturas", (100.0 * s.vram_high as f64 / n) as i32));
    }
    // VRR absent for 2 sessions in a row (monitor swapped, G-SYNC turned off): undo the sync preset
    if s.vrr_checks >= 3 {
        let mut st = read_kv("state.txt");
        let miss = if s.vrr_seen { 0 } else { kv_get(&st, "vrrMiss").and_then(|m| m.parse::<i32>().ok()).unwrap_or(0) + 1 };
        kv_set(&mut st, "vrrMiss", &miss.to_string());
        write_kv("state.txt", &st);
        if miss >= 2 { vrr_revert("o VRR não apareceu em 2 sessões seguidas"); }
    }
    let line = format!("{{\"game\":\"{}\",\"start\":\"{}\",\"minutes\":{:.1},\"clockMHz\":{:.0},\"powerW\":{:.1},\"powerMaxW\":{:.1},\"tempMaxC\":{:.0},\"gpuUtil\":{:.0},\"vramMaxMB\":{},\"vramTotalMB\":{},\"presenceKills\":{},\"warnings\":[{}]}}",
        s.game, s.start, s.minutes(), s.clock_sum / n, s.power_sum / n, s.power_max, s.temp_max, s.util_sum / n, s.vram_max >> 20, s.vram_total >> 20, s.presence_kills,
        warn.iter().map(|w| format!("\"{}\"", w.replace('"', "'"))).collect::<Vec<_>>().join(","));
    let _ = fs::write(hf("sessions").join(format!("{}-{}.json", s.start_file, s.game)), line);
    log(&format!("sessão {} {} min: {}", s.game, s.minutes() as i32, if warn.is_empty() { "sem alertas".into() } else { warn.join(" | ") }));
    let mut all: Vec<_> = fs::read_dir(hf("sessions")).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?))).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1));
    for (p, _) in all.into_iter().skip(60) { let _ = fs::remove_file(p); }
}

// ---------------------------------------------------------------- stability guardian
// Driver resets (Display 4101, nvlddmkm errors) and game crashes (Application Error 1000). The driver changes the layer makes
// (vrr-sync, experiments) are journaled with their previous values and undone here when something breaks.
fn guard(since_utc: &str, recent: &HashSet<String>) {
    let mut hits: Vec<String> = Vec::new();
    let q = |log_: &str, xp: String, tag: &str, hits: &mut Vec<String>| {
        for (id, msg) in events(log_, &xp) { hits.push(format!("{} {} {}", tag, id, msg.chars().take(160).collect::<String>())); }
    };
    q("System", format!("*[System[((Provider[@Name='Display'] and EventID=4101) or (Provider[@Name='nvlddmkm'] and (Level=1 or Level=2))) and TimeCreated[@SystemTime>='{}']]]", since_utc), "driver", &mut hits);
    q("Application", format!("*[System[Provider[@Name='Application Error'] and EventID=1000 and TimeCreated[@SystemTime>='{}']]]", since_utc), "crash", &mut hits);
    for h in &hits { log(&format!("GUARDIÃO: {}", h)); }
    if hits.is_empty() { return; }
    let driver_reset = hits.iter().any(|h| h.starts_with("driver"));
    for l in exp_lines() {
        let f: Vec<&str> = l.split('|').collect();
        if f.len() < 2 { continue; }
        if driver_reset || hits.iter().any(|h| h.starts_with("crash") && h.to_lowercase().contains(f[1])) { exp_revert(f[0], f[1], "falha detectada depois do experimento"); }
    }
    if !vrr_ledger().exists() { return; }
    // a driver reset, or a crash of a game played since the preset was applied, undoes it and switches the rule off
    let game_crash = hits.iter().any(|h| h.starts_with("crash") && recent.iter().any(|g| h.to_lowercase().contains(g.as_str())));
    if driver_reset || game_crash {
        vrr_revert(if driver_reset { "o driver reiniciou depois do ajuste" } else { "um jogo travou depois do ajuste" });
        set_rule("vrr-sync", false);
        emit("error", "Ajuste de G-SYNC desligado", "falha detectada; configurações originais restauradas");
    }
}
fn utc_stamp() -> String { fmt(&utc_now(), "yyyy-MM-ddTHH:mm:ss.fffZ") }

// ---------------------------------------------------------------- main loop
fn watch() -> i32 {
    let m = unsafe { CreateMutexW(std::ptr::null_mut(), 1, wide(r"Local\OmegaGpuLayer").as_ptr()) };
    if m.is_null() || unsafe { GetLastError() } == 183 { return 0; } // one layer (C# and Rust share the name)
    log(&format!("camada iniciada (Rust, pid {})", unsafe { GetCurrentProcessId() }));
    unsafe { SetPriorityClass(GetCurrentProcess(), 0x4000) }; // below normal
    std::panic::set_hook(Box::new(|i| log(&format!("laço: {}", i))));
    check_driver();
    let (mut s, mut tick, mut since) = (None::<Session>, 0u64, utc_stamp());
    let mut recent: HashSet<String> = HashSet::new();
    loop {
        // = the C# try/catch around each pass: a bug in one pass is logged (panic hook) and the layer goes on
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let game = foreground_game();
            match (&game, &mut s) {
                (Some(g), cur) if cur.as_ref().is_none_or(|c| &c.game != g) => {
                    if let Some(c) = cur.take() { end_session(&c); }
                    *cur = Some(Session::new(g));
                    log(&format!("jogo em foco: {}", g));
                }
                (None, cur) if cur.as_ref().is_some_and(|c| c.minutes() * 60.0 > 10.0) => {
                    // the game left the foreground: end only if it really closed (alt-tab keeps the session)
                    if !running(&cur.as_ref().unwrap().game) { end_session(cur.as_ref().unwrap()); *cur = None; }
                }
                _ => {}
            }
            if let Some(c) = s.as_mut() {
                if rule_on("gamebar-presence") {
                    let k = kill_all("GameBarPresenceWriter.exe");
                    if k > 0 { c.presence_kills += k; log(&format!("regra gamebar-presence: GameBarPresenceWriter encerrado ({})", c.game)); }
                }
                if let Some(g) = &game {
                    if let Some(x) = nv::sample() { c.add(&x); }
                    if tick % 5 == 0 {
                        // every ~10 s with the game in front
                        recent.insert(g.to_lowercase());
                        let vb = nv::vrr_bits();
                        if vb >= 0 { c.vrr_checks += 1; if vb & 2 != 0 { c.vrr_seen = true; } }
                        if c.vrr_seen && rule_on("vrr-sync") && !vrr_ledger().exists() && kv_get(&read_kv("state.txt"), "drsUsable") == Some("yes") {
                            vrr_apply(&format!("VRR confirmado pelo driver em {}", g));
                        }
                    }
                }
            }
            if tick % 30 == 0 {
                // every ~60 s
                check_driver();
                let now = utc_stamp();
                guard(&std::mem::replace(&mut since, now), &recent);
            }
        }));
        tick += 1;
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

fn status() -> i32 {
    let st = read_kv("state.txt");
    println!("driver atual: {} | registrado: {}", nv::driver_version().unwrap_or_else(|| "?".into()), kv_get(&st, "driver").unwrap_or("-"));
    println!("capacidades: {}", kv_get(&st, "caps").map(str::to_owned).unwrap_or_else(capabilities));
    println!("regras DRS utilizáveis: {}", kv_get(&st, "drsUsable").unwrap_or("?"));
    println!("regra gamebar-presence: {}", if rule_on("gamebar-presence") { "on" } else { "off" });
    let vb = nv::vrr_bits();
    let ledger = fs::read_to_string(vrr_ledger()).map(|t| t.replace("\r\n", " ").replace('\n', " ")).unwrap_or_else(|_| "não".into());
    println!("regra vrr-sync: {} | VRR possível={} ligado={} | preset aplicado: {}", if rule_on("vrr-sync") { "on" } else { "off" }, (vb >> 1) & 1, vb & 1, ledger);
    for l in exp_lines() { println!("experimento ativo: {}", l); }
    println!("último backup: {}", backups().first().map(|b| b.0.file_name().unwrap().to_string_lossy().to_string()).unwrap_or_else(|| "-".into()));
    let mut ss: Vec<_> = fs::read_dir(hf("sessions")).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?))).collect();
    ss.sort_by(|a, b| b.1.cmp(&a.1));
    for (p, _) in ss.into_iter().take(3) { println!("sessão: {}", fs::read_to_string(p).unwrap_or_default()); }
    0
}

fn selftest() -> i32 {
    let mut fail = 0;
    let mut ok = |c: bool, m: &str| { println!("{}{}", if c { "ok   " } else { "FALHA " }, m); if !c { fail += 1; } };
    ok(is_game_path(r"\device\harddiskvolume2\games\the last of us part i\tlou-i.exe"), r"jogo em D:\Games reconhecido");
    ok(is_game_path(r"\device\x\program files (x86)\steam\steamapps\common\rocket league\rl.exe"), "jogo da Steam reconhecido");
    ok(!is_game_path(r"\device\x\games\epic games\launcher\portal\binaries\win64\epicgameslauncher.exe"), "launcher da Epic ignorado");
    ok(!is_game_path(r"\device\x\games\battle.net\battle.net.exe"), "Battle.net ignorado");
    ok(!is_game_path(r"\device\x\program files\opera\opera.exe"), "navegador ignorado");
    let dv = nv::driver_version();
    ok(dv.is_some(), &format!("NVML responde (driver {})", dv.unwrap_or_default()));
    let caps = capabilities();
    ok(caps.contains("drs=ok") && !caps.contains("incompat"), &format!("NVAPI DRS: {}", caps));
    ok(nv::vrr_bits() >= 0, "NvAPI_Disp_GetVRRInfo responde");
    ok(refresh_hz() >= 60, &format!("taxa do monitor lida ({} Hz)", refresh_hz()));
    let tmp = std::env::temp_dir().join("omega-gpu-selftest.nvx");
    let b = Drs::open().and_then(|s| s.save_to_file(&tmp.to_string_lossy()));
    ok(b == Ok(0) && fs::metadata(&tmp).map(|m| m.len() > 100_000).unwrap_or(false), &format!("backup oficial gera arquivo{}", b.err().map(|e| format!(": {}", e)).unwrap_or_default()));
    let _ = fs::remove_file(&tmp);
    // what only the port has to get right: process list, the event parser, the session warnings
    ok(processes().iter().any(|(p, _)| *p == unsafe { GetCurrentProcessId() }), "lista de processos inclui este processo");
    let (id, data) = parse_event("<Event><System><EventID Qualifiers='0'>1000</EventID></System><EventData><Data>RocketLeague.exe</Data><Data/><Data Name='x'>0xc0000005</Data></EventData></Event>");
    ok(id == 1000 && data == "RocketLeague.exe 0xc0000005", "evento de travamento: ID e exe lidos do XML");
    let mut se = Session::new("x.exe");
    for i in 0..10 { se.add(&nv::Sample { clock: 1800, temp: 70, power_mw: 200_000, util: 99, reasons: if i < 4 { 0x4 } else { 0 }, used: if i < 2 { 7_900 } else { 4_000 }, total: 8_000, pcie_gen: 3 }); }
    let w = warnings(&se);
    ok(w.len() == 3 && w[0].starts_with("VRAM >= 95% em 20%") && w[1] == "limite de energia em 40% do tempo" && w[2] == "PCIe caiu para Gen3 sob carga", "sessão: alertas de VRAM, energia e PCIe");
    let ev = events("System", "*[System[EventID=6005]]"); // event log started: a few per boot
    ok(ev.len() < 100_000, &format!("log de eventos consultável ({} eventos de teste)", ev.len()));
    println!("{}", if fail == 0 { "selftest ok".to_string() } else { format!("{} falha(s)", fail) });
    if fail == 0 { 0 } else { 1 }
}
