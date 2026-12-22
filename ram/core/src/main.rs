// Omega RAM Engine 2.0 — Rust port of ram\engine (C#), same behaviour, files, journals and dashboard, so either build can run.
// Monitor + P1 (pre-compression, predictive, per idle browser tab) + P2 (memory priority) + P3 (alerts: commit, VRAM, pagefile,
// leaks) + P4 (rehydration) + P5 (Modo Console) + P6 (continuous gentle compression) + the stutter detective and the brain.
// Live dashboard: http://127.0.0.1:47820/ (loopback only; writes need the per-run token and a loopback Host).
//   omega-ram.exe --watch | --once | --selftest | --policy pN on|off | --restore | --thaw | --hardware | --perito <csv> | --perito-live <app> <s>
// State: %USERPROFILE%\.omega\ram\
#![windows_subsystem = "windows"]
mod brain;
mod console;
mod engine;
mod ffi;
mod guards;
mod hw;
mod p1;
mod p7;
mod p8;
mod perito;
mod prefs;
mod procs;
mod rehydrate;
mod selftest;
mod senpai;
mod settings;
mod store;
mod updater;
mod util;

use engine::*;
use std::io::{Read, Write};
use std::sync::{Mutex, OnceLock};
use util::*;

pub const PORT: u16 = 47820;
pub static TOKEN: OnceLock<String> = OnceLock::new();
static STATE_JSON: Mutex<String> = Mutex::new(String::new());
static HIST: Mutex<std::collections::VecDeque<String>> = Mutex::new(std::collections::VecDeque::new());

fn attach_console() {
    // windows subsystem (no window from the Task Scheduler); CLI output goes to the parent console when there is one
    #[link(name = "kernel32")] unsafe extern "system" { fn AttachConsole(pid: u32) -> i32; }
    unsafe { AttachConsole(u32::MAX) };
}

fn main() {
    let _ = std::fs::create_dir_all(home());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("--once");
    if cmd != "--watch" { attach_console(); }
    let code = match cmd {
        "--watch" => watch(),
        "--selftest" => selftest::run(),
        "--thaw" => console::thaw_command(),
        "--hardware" => hw::run(),
        "--perito" if args.len() > 1 => perito::offline(&args[1]),
        "--perito-live" if args.len() > 2 => perito::live(&args[1], args[2].parse().unwrap_or(20), args.get(3).is_some_and(|x| x == "front")),
        "--restore" => { println!("restaurados: {}", p1::restore_leftovers(&hf("lowered.txt"))); 0 }
        "--policy" if args.len() > 2 => { set_policy(&args[1], args[2] == "on"); println!("{} = {}", args[1], if policy_on(&args[1]) { "on" } else { "off" }); 0 }
        _ => { let mut e = Engine::new(); e.dry_run = true; e.sample(); std::thread::sleep(std::time::Duration::from_millis(1100)); let s = e.sample(); println!("{}", e.state_json(&s, 0)); 0 }
    };
    std::process::exit(code);
}

fn watch() -> i32 {
    let name = ffi::wide(r"Local\OmegaRamEngine");
    let m = unsafe { ffi::CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if m.is_null() || unsafe { ffi::GetLastError() } == 183 { return 0; }   // ERROR_ALREADY_EXISTS: one engine (C# and Rust share the name)
    unsafe { ffi::SetPriorityClass(ffi::GetCurrentProcess(), 0x4000) };   // below normal
    TOKEN.get_or_init(new_token);
    log(&format!("engine v2.0 (Rust) iniciado (P1 {}, P2 {}, P3 {}) — painel em http://127.0.0.1:{}/",
        if policy_on("p1") { "ativa" } else { "desligada" }, if policy_on("p2") { "ativa" } else { "desligada" }, if policy_on("p3") { "ativa" } else { "desligada" }, PORT));
    let left = p1::restore_leftovers(&hf("lowered.txt"));
    let freed = brain::release_contained(&brain::contained_file());
    console::recover(); console::start_foreground_watch();
    let caps = p7::recover(&p7::journal());
    let slowed = p8::recover(&p8::journal());
    if slowed > 0 { log(&format!("recuperação: {} processos com o disco em segundo plano (P8) voltaram ao normal", slowed)); }
    if caps > 0 { log(&format!("recuperação: {} tetos de memória da P7 deixados por uma parada foram soltos", caps)); }
    if freed > 0 { log(&format!("recuperação: {} processos contidos pelo cérebro antes de uma parada voltaram ao normal", freed)); }
    if left > 0 { log(&format!("recuperação: {} processos rebaixados pela P2 antes de uma parada voltaram à prioridade normal", left)); }
    std::panic::set_hook(Box::new(|i| log(&format!("ERRO: {}", i))));
    let mut e = Engine::new(); e.load_apps();
    std::thread::spawn(serve);
    updater::start();
    let (mut last_advice, mut tick) = (String::new(), 0u64);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        guard("laço", || {
            let s = e.sample(); let js = e.state_json(&s, console::frozen_count());
            *STATE_JSON.lock().unwrap() = js.clone();
            let hl = hist_line(&s);
            { let mut h = HIST.lock().unwrap(); h.push_back(hl.clone()); while h.len() > 900 { h.pop_front(); } }   // 30 min in memory
            if tick % 15 == 0 { append(&hf("history.jsonl"), &(hl + "\n")); }   // every 30 s on disk
            let adv = s.advice.join(" | ");
            if !adv.is_empty() && adv != last_advice { append(&hf("decisions.log"), &format!("{} [monitor] {}\r\n", fmt_time(s.at, "yyyy-MM-dd HH:mm:ss"), adv)); }
            last_advice = adv;
            if tick % 150 == 0 { e.save_apps(); let _ = std::fs::write(hf("state.json"), &js); }   // every 5 min
            if tick % 1800 == 0 { rotate_history(); }
        });
        tick += 1;
    }
}
fn rotate_history() {
    let f = hf("history.jsonl");
    if std::fs::metadata(&f).map(|m| m.len() > 8 << 20).unwrap_or(false) { let _ = std::fs::copy(&f, hf("history.jsonl.1")); let _ = std::fs::remove_file(&f); }
}
fn new_token() -> String {
    let mut b = [0u8; 16];
    #[link(name = "advapi32")] unsafe extern "system" { #[link_name = "SystemFunction036"] fn RtlGenRandom(buf: *mut u8, len: u32) -> u8; }
    unsafe { RtlGenRandom(b.as_mut_ptr(), 16) };
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

// ---------------------------------------------------------------- loopback dashboard (+ policy switches)
// Writes need the per-run token (only served inside the dashboard page) in a custom header (a cross-site request with one
// needs a CORS preflight, never granted) and a loopback Host (blocks DNS rebinding).
pub const SWITCHABLE: &[&str] = &["p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8"];
pub fn host_ok(h: &str) -> bool { h == format!("127.0.0.1:{}", PORT) || h == format!("localhost:{}", PORT) }
pub fn write_allowed(h: &str, token: &str) -> bool { host_ok(h) && TOKEN.get().is_some_and(|t| t == token) }
/// one HTTP request: the head, then the body by Content-Length (at most 64 KB; a slow or larger request gets what arrived)
fn read_request(c: &mut std::net::TcpStream) -> String {
    let (mut buf, mut chunk) = (Vec::with_capacity(4096), [0u8; 4096]);
    loop {
        let k = c.read(&mut chunk).unwrap_or(0);
        if k == 0 { break; }
        buf.extend_from_slice(&chunk[..k]);
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
            let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(64 << 10);
            if buf.len() >= end + 4 + len { break; }
        }
        if buf.len() > 80 << 10 { break; }
    }
    String::from_utf8_lossy(&buf).into_owned()
}
fn serve() {
    let Ok(l) = std::net::TcpListener::bind(("127.0.0.1", PORT)) else { log("painel: porta 47820 ocupada"); return };
    for c in l.incoming().flatten() {
        let mut c = c; let _ = c.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let req = read_request(&mut c);
        let (head, req_body) = req.split_once("\r\n\r\n").unwrap_or((&req, ""));
        let lines: Vec<&str> = head.split("\r\n").collect();
        let first: Vec<&str> = lines.first().unwrap_or(&"").split(' ').collect();
        let (method, path) = (first.first().copied().unwrap_or(""), first.get(1).copied().unwrap_or("/"));
        let header = |h: &str| lines.iter().skip(1).find(|x| x.to_lowercase().starts_with(&format!("{}:", h.to_lowercase()))).map(|x| x[h.len() + 1..].trim().to_string()).unwrap_or_default();
        let (body, mut ty, mut status): (String, &str, &str);  ty = "application/json"; status = "200 OK";
        if !host_ok(&header("Host")) { status = "403 Forbidden"; body = "{}".into(); }
        else if method == "POST" && path.starts_with("/api/policy?") {
            let qs: std::collections::HashMap<&str, &str> = path[12..].split('&').filter_map(|x| x.split_once('=')).collect();
            match (qs.get("p"), qs.get("on")) {
                (Some(p), Some(on)) if write_allowed(&header("Host"), &header("X-Omega-Token")) && SWITCHABLE.contains(p) => { set_policy(p, *on == "1"); body = "{\"ok\":true}".into(); }
                _ => { status = "403 Forbidden"; body = "{}".into(); }
            }
        }
        else if method == "POST" && ["/api/prefs", "/api/gpu?", "/api/habits", "/api/action?"].iter().any(|p| path.starts_with(p)) {
            // the customization panel (prefs.rs): same token and loopback Host as the policy switches
            let qs: std::collections::HashMap<&str, &str> = path.split_once('?').map(|x| x.1).unwrap_or("").split('&').filter_map(|x| x.split_once('=')).collect();
            let ok = write_allowed(&header("Host"), &header("X-Omega-Token")) && if path.starts_with("/api/prefs") { prefs::save(req_body) }
                else if path.starts_with("/api/gpu?") { qs.get("r").is_some_and(|r| prefs::set_gpu_rule(r, qs.get("on") == Some(&"1"))) }
                else if path.starts_with("/api/habits") { prefs::set_habits(req_body) }
                else { qs.get("a").is_some_and(|a| prefs::action(a)) };
            if ok { body = "{\"ok\":true}".into(); } else { status = "403 Forbidden"; body = "{}".into(); }
        }
        else if method != "GET" { status = "405 Method Not Allowed"; body = "{}".into(); }
        else if path.starts_with("/api/prefs") { body = prefs::get_json(); }
        // the dock's Ajustes (its settings, 2026-12-11) write with this run's token: same loopback Host check as every write,
        // and a browser page elsewhere can't read a cross-origin answer
        else if path.starts_with("/api/token") { body = format!("{{\"token\":\"{}\"}}", TOKEN.get().map(String::as_str).unwrap_or("")); }
        else if path.starts_with("/api/state") { body = STATE_JSON.lock().unwrap().clone(); }
        else if path.starts_with("/api/sessions") { body = perito::sessions_json(); }
        else if path.starts_with("/api/update") { body = updater::status_json(); }
        else if path.starts_with("/api/history") { body = format!("[{}]", HIST.lock().unwrap().iter().cloned().collect::<Vec<_>>().join(",")); }
        else {
            // the customization page moved into the dock (its Ajustes, 2026-12-11): an old link says where it went
            if path.starts_with("/settings") {
                body = "<!doctype html><meta charset=utf-8><title>Omega</title><body style=\"font:16px system-ui;margin:3em;max-width:36em\"><h1>Os ajustes agora ficam no dock</h1><p>Clique no logo do Windows no dock e depois na engrenagem (ou botão direito no logo → Personalizar o Omega…).</p>".into();
                ty = "text/html; charset=utf-8";
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ty}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = c.write_all(body.as_bytes());
                continue;
            }
            let page = "dashboard.html";
            let f = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(page))).unwrap_or_default();
            body = std::fs::read_to_string(f).map(|t| t.replace("__OMEGA_TOKEN__", TOKEN.get().map(String::as_str).unwrap_or(""))).unwrap_or_else(|_| format!("{page} ausente"));
            ty = "text/html; charset=utf-8";
        }
        let _ = c.write_all(format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", status, ty, body.len()).as_bytes());
        let _ = c.write_all(body.as_bytes());
    }
}
