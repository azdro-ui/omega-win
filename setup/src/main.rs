//! omega-setup.exe — the Omega installer and uninstaller: one file that carries every component and installs the ones
//! chosen, in a window with the brand's look where Omeguinha (the pixel Ω) walks the user through it (setup.html).
//! The window is an Edge app window on a page this program serves on 127.0.0.1 (random port; writes need the per-run
//! token and a loopback Host, like omega-ram's panel). The installing itself reuses the project's install scripts: the
//! payload is written to %USERPROFILE%\.omega\app in the repository's layout (it stays there: the backups the system
//! layer takes and the uninstaller live there too) and each script runs from it. The admin parts (Visual do Windows,
//! GPU layer, Modo Console) run together in one elevated copy of this program: a single UAC prompt. What isn't in the
//! payload is downloaded from its official source: Windhawk and Nilesoft Shell (winget). Two ways to install (2026-12-17):
//! the whole Omega, or only the deck (the dock, and Claude in it if wanted: no memory engine, Console, GPU, visual or Turbo).
//! The installed copy registers itself in Windows' installed apps, where it uninstalls with --uninstall.
//!   omega-setup.exe              install
//!   omega-setup.exe --uninstall  uninstall (with --quiet: no window, what Windows asks when it uninstalls silently)
//!   omega-setup.exe --register [repository]  only the entry in Windows' installed apps, for an Omega put on by the
//!                                repository's scripts; its original-settings backups come along, the uninstaller needs them
//!   omega-setup.exe --update     no window: reinstall what this PC has (started by the RAM engine's updater)
//!   --demo                       the whole experience (either one), nothing changed
//!   --port N                     serve on that port without opening a window
#![windows_subsystem = "windows"]
use serde_json::{json, Value};
use std::ffi::{c_void, OsStr};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- what it carries (repository paths)
macro_rules! file { ($rel:literal, $src:literal) => { ($rel, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $src)) as &[u8]) } }
const PAYLOAD: &[(&str, &[u8])] = &[
    file!("omega.ico", "../brand/logo/final/symbol/favicon.ico"),
    file!("dock/omega-dock.exe", "../dock/bin/omega-dock.exe"),
    file!("dock/omega-turbo.exe", "../turbo/bin/omega-turbo.exe"),
    file!("dock/install-dock.ps1", "steps/install-dock.ps1"),
    file!("ram/install-ram-engine.ps1", "../ram/install-ram-engine.ps1"),
    file!("ram/uninstall-ram-engine.ps1", "../ram/uninstall-ram-engine.ps1"),
    file!("ram/core/bin/omega-ram.exe", "../ram/core/bin/omega-ram.exe"),
    file!("ram/dashboard.html", "../ram/dashboard.html"),
    file!("ram/install-console.ps1", "../ram/install-console.ps1"),
    file!("ram/console/console-services.ps1", "../ram/console/console-services.ps1"),
    file!("gpu/install-gpu-layer.ps1", "../gpu/install-gpu-layer.ps1"),
    file!("gpu/uninstall-gpu-layer.ps1", "../gpu/uninstall-gpu-layer.ps1"),
    file!("gpu/core/bin/omega-gpu.exe", "../gpu/core/bin/omega-gpu.exe"),
    file!("gpu/tools/presentmon/PresentMon-2.6.0-x64.exe", "../gpu/tools/presentmon/PresentMon-2.6.0-x64.exe"),
    // Visual do Windows: the system layer, the context-menu theme and the Windhawk mods (sources, compiled on install)
    file!("steps/install-visual-admin.ps1", "steps/install-visual-admin.ps1"),
    file!("scripts/apply-system.ps1", "../scripts/apply-system.ps1"),
    file!("scripts/install-windhawk-mods.ps1", "../scripts/install-windhawk-mods.ps1"),
    file!("scripts/uninstall.ps1", "../scripts/uninstall.ps1"),
    file!("shell/theme.nss", "../shell/theme.nss"),
    file!("windhawk/omega-mods.json", "../windhawk/omega-mods.json"),
    file!("windhawk/mods/taskbar-icon-size.wh.cpp", "../windhawk/mods/taskbar-icon-size.wh.cpp"),
    file!("windhawk/mods/windows-11-taskbar-styler.wh.cpp", "../windhawk/mods/windows-11-taskbar-styler.wh.cpp"),
    file!("windhawk/mods/taskbar-auto-hide-when-maximized.wh.cpp", "../windhawk/mods/taskbar-auto-hide-when-maximized.wh.cpp"),
    file!("windhawk/mods/taskbar-dock-animation-plus.wh.cpp", "../windhawk/mods/taskbar-dock-animation-plus.wh.cpp"),
    file!("windhawk/mods/taskbar-auto-hide-speed.wh.cpp", "../windhawk/mods/taskbar-auto-hide-speed.wh.cpp"),
    file!("windhawk/mods/windows-11-settings-styler.wh.cpp", "../windhawk/mods/windows-11-settings-styler.wh.cpp"),
    file!("windhawk/mods/file-explorer-content-animation.wh.cpp", "../windhawk/mods/file-explorer-content-animation.wh.cpp"),
    file!("windhawk/mods/nilesoft-shell-animator.wh.cpp", "../windhawk/mods/nilesoft-shell-animator.wh.cpp"),
    file!("windhawk/mods/smooth-scroll-win32.wh.cpp", "../windhawk/mods/smooth-scroll-win32.wh.cpp"),
    file!("windhawk/mods/custom-corner-radius.wh.cpp", "../windhawk/mods/custom-corner-radius.wh.cpp"),
    file!("windhawk/mods/window-border-customizer.wh.cpp", "../windhawk/mods/window-border-customizer.wh.cpp"),
    file!("windhawk/mods/windows-11-file-explorer-styler.wh.cpp", "../windhawk/mods/windows-11-file-explorer-styler.wh.cpp"),
    file!("windhawk/mods/windows-11-start-menu-styler.wh.cpp", "../windhawk/mods/windows-11-start-menu-styler.wh.cpp"),
    file!("windhawk/mods/windows-11-notification-center-styler.wh.cpp", "../windhawk/mods/windows-11-notification-center-styler.wh.cpp"),
];
const PAGE: &str = include_str!("../setup.html");
/// the release's version (GitHub Actions sets OMEGA_VERSION = 1.0.<build>); a local build says its Cargo version
const VERSION: &str = match option_env!("OMEGA_VERSION") { Some(v) => v, None => env!("CARGO_PKG_VERSION") };
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Omega-Win";

/// (id, name, what it does, needs admin), in the order they're shown and installed (the admin ones run together)
const COMPONENTS: &[(&str, &str, &str, bool)] = &[
    ("dock", "Dock", "A pílula que substitui a barra de tarefas: apps, música, rede, som, baterias e o Claude trabalhando. Arraste qualquer item para mudar de lugar.", false),
    ("ram", "Motor de memória", "Comprime a memória dos apps parados e libera RAM para o que você está usando. Guarda e confere os Ajustes do dock.", false),
    ("claude", "Claude no dock", "Mostra no dock o que o Claude Code está fazendo (hooks em ~/.claude/settings.json).", false),
    ("gpu", "Camada da placa de vídeo", "Acompanha a GPU NVIDIA nos jogos e aplica ajustes com backup e reversão.", true),
    ("console", "Modo Console", "Pausa serviços e apps de fundo enquanto você joga; tudo volta ao sair do jogo.", true),
    ("visual", "Visual do Windows", "Modo escuro no azul do Omega, Explorer, Iniciar e Notificações redesenhados, cantos, animações e menus. Instala o Windhawk e o Nilesoft Shell.", true),
];
const ADMIN: [&str; 3] = ["visual", "gpu", "console"];

fn home() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()) }
/// where the installed copy, the payload and the system layer's backups live
fn appdir() -> PathBuf { home().join(r".omega\app") }
/// Rusty Files: no longer installed (2026-12-17), but an older Omega may have put it there: the uninstaller still removes it
fn rusty_dir() -> PathBuf { PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("rustyfiles") }
fn available(id: &str) -> Result<(), &'static str> {
    match id {
        "gpu" if !Path::new(r"C:\Windows\System32\nvml.dll").exists() => Err("Nenhuma placa NVIDIA encontrada"),
        "claude" if !home().join(".claude").exists() => Err("Claude Code não encontrado neste usuário"),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------- state the page polls
struct State { steps: Vec<(String, String, String)>, log: String, running: bool, finished: bool, uac: bool }
static ST: Mutex<State> = Mutex::new(State { steps: Vec::new(), log: String::new(), running: false, finished: false, uac: false });
static DEMO: AtomicBool = AtomicBool::new(false);
static UNINSTALL: AtomicBool = AtomicBool::new(false);
static REMOVE_APPDIR: AtomicBool = AtomicBool::new(false); // set once uninstalled: the folder goes after this program exits
static QUIT: AtomicBool = AtomicBool::new(false);
static TOKEN: OnceLock<String> = OnceLock::new();
/// the quiz's answers, as panel settings (pointer -> value), written to settings.json when installing
static PREFS: Mutex<Option<Value>> = Mutex::new(None);
fn st() -> std::sync::MutexGuard<'static, State> { ST.lock().unwrap_or_else(|e| e.into_inner()) }
fn set(id: &str, state: &str) { if let Some(s) = st().steps.iter_mut().find(|s| s.0 == id) { s.2 = state.into(); } }
fn log(line: &str) { let mut s = st(); s.log.push_str(line.trim_end()); s.log.push('\n'); }
fn pause(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--admin") { std::process::exit(admin_main(&args[1..])); }
    if args.iter().any(|a| a == "--update") { std::process::exit(update_main()); }
    if args.first().map(String::as_str) == Some("--register") { std::process::exit(register_main(args.get(1).map(Path::new))); }
    DEMO.store(args.iter().any(|a| a == "--demo"), Relaxed);
    UNINSTALL.store(args.iter().any(|a| a == "--uninstall"), Relaxed);
    if UNINSTALL.load(Relaxed) && args.iter().any(|a| a == "--quiet") {
        begin(uninstall_steps(false, false));
        uninstall(false, false);
        let bad = st().steps.iter().any(|s| s.2 != "done");
        leave();
        std::process::exit(bad as i32);
    }
    TOKEN.get_or_init(token);
    // --port N: a fixed port and no window (for previewing the page in a browser)
    let fixed = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u16>().ok());
    let Ok(l) = std::net::TcpListener::bind(("127.0.0.1", fixed.unwrap_or(0))) else { return };
    let port = l.local_addr().map(|a| a.port()).unwrap_or(0);
    if fixed.is_none() { open_window(&format!("http://127.0.0.1:{port}/")); }
    let _ = l.set_nonblocking(true);
    let mut seen = Instant::now();
    while !QUIT.load(Relaxed) {
        match l.accept() {
            Ok((c, _)) => { seen = Instant::now(); let _ = c.set_nonblocking(false); handle(c, port); }
            Err(_) => pause(25),
        }
        // the window was closed (the page pings every 3 s): leave, unless something is being installed
        if seen.elapsed() > Duration::from_secs(45) && !st().running { break; }
    }
    leave();
}
fn leave() {
    if REMOVE_APPDIR.load(Relaxed) {
        // this program runs from that folder: a detached cmd deletes it a few seconds after we're gone
        let cmd = format!("ping -n 5 127.0.0.1 >nul & rd /s /q \"{}\"", appdir().display());
        let _ = std::process::Command::new("cmd.exe").arg("/c").raw_arg(cmd).current_dir(std::env::temp_dir()).creation_flags(0x0800_0000 | 0x0000_0008).spawn();
    }
}

fn token() -> String {
    let mut b = [0u8; 16];
    #[link(name = "advapi32")]
    unsafe extern "system" { #[link_name = "SystemFunction036"] fn RtlGenRandom(buf: *mut u8, len: u32) -> u8; }
    unsafe { RtlGenRandom(b.as_mut_ptr(), 16) };
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---------------------------------------------------------------- the window: an Edge app window, else the browser
#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(h: isize, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
    fn ShellExecuteExW(info: *mut Sei) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
    fn GetExitCodeProcess(h: isize, code: *mut u32) -> i32;
    fn CloseHandle(h: isize) -> i32;
}
fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
/// the dock's Ajustes (its WM_AJUSTES = WM_APP + 9)
fn open_dock_ajustes() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> isize;
        fn PostMessageW(h: isize, msg: u32, w: usize, l: isize) -> i32;
    }
    unsafe { let h = FindWindowW(w("OmegaDock").as_ptr(), std::ptr::null()); if h != 0 { PostMessageW(h, 0x8000 + 9, 0, 0); } }
}
fn open_window(url: &str) {
    let args = w(&format!("--app={url} --window-size=860,720"));
    let r = unsafe { ShellExecuteW(0, w("open").as_ptr(), w("msedge.exe").as_ptr(), args.as_ptr(), std::ptr::null(), 1) };
    if r <= 32 { unsafe { ShellExecuteW(0, w("open").as_ptr(), w(url).as_ptr(), std::ptr::null(), std::ptr::null(), 1) }; }
}
#[repr(C)]
struct Sei { cb: u32, mask: u32, hwnd: isize, verb: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32, inst: isize, idlist: *mut c_void, class: *const u16, hkey: isize, hotkey: u32, icon: isize, process: isize }

// ---------------------------------------------------------------- HTTP
fn read_request(c: &mut std::net::TcpStream) -> String {
    let (mut buf, mut chunk) = (Vec::with_capacity(4096), [0u8; 4096]);
    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
    loop {
        let k = c.read(&mut chunk).unwrap_or(0);
        if k == 0 { break; }
        buf.extend_from_slice(&chunk[..k]);
        if let Some(end) = buf.windows(4).position(|x| x == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
            let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(16 << 10);
            if buf.len() >= end + 4 + len { break; }
        }
        if buf.len() > 32 << 10 { break; }
    }
    String::from_utf8_lossy(&buf).into_owned()
}
fn handle(mut c: std::net::TcpStream, port: u16) {
    let req = read_request(&mut c);
    let (head, body) = req.split_once("\r\n\r\n").unwrap_or((&req, ""));
    let lines: Vec<&str> = head.split("\r\n").collect();
    let first: Vec<&str> = lines.first().unwrap_or(&"").split(' ').collect();
    let (method, path) = (first.first().copied().unwrap_or(""), first.get(1).copied().unwrap_or("/"));
    let header = |h: &str| lines.iter().skip(1).find_map(|x| x.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(h)).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
    let host_ok = header("Host") == format!("127.0.0.1:{port}");
    let authed = host_ok && TOKEN.get().is_some_and(|t| *t == header("X-Omega-Token"));
    let mut ty = "application/json";
    let mut status = "200 OK";
    let out: String = match (method, path) {
        _ if !host_ok => String::new(),
        ("GET", "/") => { ty = "text/html; charset=utf-8"; PAGE.replace("__TOKEN__", TOKEN.get().map(String::as_str).unwrap_or("")) }
        ("GET", "/api/info") => info(),
        ("GET", "/api/status") => status_json(),
        ("POST", "/api/ping") => "{}".into(),
        ("POST", "/api/install") if authed && !UNINSTALL.load(Relaxed) => start(body),
        ("POST", "/api/uninstall") if authed && UNINSTALL.load(Relaxed) => start_uninstall(body),
        // the settings live in the dock since 2026-12-11 (its Ajustes): the dock opens them (WM_APP + 9)
        ("POST", "/api/open") if authed => { open_dock_ajustes(); "{}".into() }
        // closing the window: not while installing
        ("POST", "/api/quit") => { if !st().running { QUIT.store(true, Relaxed); } "{}".into() }
        _ => String::new(),
    };
    if out.is_empty() { status = "403 Forbidden"; ty = "application/json"; }
    let body = if out.is_empty() { "{}".to_string() } else { out };
    let _ = c.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {ty}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
    let _ = c.write_all(body.as_bytes());
}
fn info() -> String {
    let comps: Vec<Value> = COMPONENTS.iter().map(|(id, name, desc, admin)| {
        let a = available(id);
        json!({ "id": id, "name": name, "desc": desc, "admin": admin, "available": a.is_ok(), "why": a.err().unwrap_or("") })
    }).collect();
    let mode = if UNINSTALL.load(Relaxed) { "uninstall" } else { "install" };
    json!({ "components": comps, "mode": mode, "demo": DEMO.load(Relaxed), "user": std::env::var("USERNAME").unwrap_or_default() }).to_string()
}
fn status_json() -> String {
    let s = st();
    let steps: Vec<Value> = s.steps.iter().map(|(id, label, state)| json!({ "id": id, "label": label, "state": state })).collect();
    json!({ "steps": steps, "running": s.running, "finished": s.finished, "uac": s.uac, "log": s.log }).to_string()
}
fn begin(steps: Vec<(&str, &str)>) -> bool {
    let mut s = st();
    if s.running { return false; }
    s.steps = steps.into_iter().map(|(id, label)| (id.to_string(), label.to_string(), "pending".to_string())).collect();
    s.running = true; s.finished = false; s.uac = false; s.log.clear();
    true
}
fn finish() { let mut s = st(); s.running = false; s.finished = true; }

// ---------------------------------------------------------------- running things
/// runs a program, its output into the log
fn run(exe: impl AsRef<OsStr>, args: &[&OsStr]) -> Result<(), String> {
    let name = Path::new(exe.as_ref()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let out = std::process::Command::new(exe.as_ref()).args(args).creation_flags(0x0800_0000) // no console window
        .output().map_err(|e| format!("{name}: {e}"))?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if !text.trim().is_empty() { log(&text); }
    if out.status.success() { Ok(()) } else { Err(format!("{name} terminou com erro ({})", out.status.code().unwrap_or(-1))) }
}
/// runs one of the payload's PowerShell scripts
fn ps(script: &Path, args: &[&str]) -> Result<(), String> {
    let mut a: Vec<&OsStr> = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"].iter().map(OsStr::new).collect();
    a.push(script.as_os_str());
    a.extend(args.iter().map(OsStr::new));
    run("powershell.exe", &a)
}
/// one elevated copy of this program for the admin parts; their results come back in a file
fn elevated(dir: &Path, admin: &[&str]) -> Vec<(String, bool)> {
    let result = dir.join("admin-result.txt");
    let _ = std::fs::remove_file(&result);
    let exe = std::env::current_exe().unwrap_or_default();
    let params = w(&format!("--admin \"{}\" {}", dir.display(), admin.join(",")));
    let (verb, file) = (w("runas"), w(&exe.to_string_lossy()));
    let mut sei = Sei { cb: size_of::<Sei>() as u32, mask: 0x40 | 0x100, hwnd: 0, verb: verb.as_ptr(), file: file.as_ptr(), params: params.as_ptr(), dir: std::ptr::null(), show: 0,
        inst: 0, idlist: std::ptr::null_mut(), class: std::ptr::null(), hkey: 0, hotkey: 0, icon: 0, process: 0 };
    st().uac = true;
    let started = unsafe { ShellExecuteExW(&mut sei) } != 0 && sei.process != 0;
    st().uac = false;
    if !started {
        log("permissão de administrador negada");
        return admin.iter().map(|a| (a.to_string(), false)).collect();
    }
    let mut code = 1u32;
    unsafe { WaitForSingleObject(sei.process, u32::MAX); GetExitCodeProcess(sei.process, &mut code); CloseHandle(sei.process); }
    let text = std::fs::read_to_string(&result).unwrap_or_default();
    let _ = std::fs::remove_file(&result);
    log(text.trim());
    admin.iter().map(|a| (a.to_string(), text.lines().any(|l| l == format!("{a}=ok")))).collect()
}
/// the elevated side: `--admin <dir> visual,gpu,console` or `--admin <dir> uninstall|uninstall-tools`
fn admin_main(a: &[String]) -> i32 {
    let (Some(dir), Some(list)) = (a.first(), a.get(1)) else { return 2 };
    let dir = PathBuf::from(dir);
    let mut out = String::new();
    for id in list.split(',') {
        let r = match id {
            "visual" => ps(&dir.join(r"steps\install-visual-admin.ps1"), &[]),
            "gpu" => ps(&dir.join(r"gpu\install-gpu-layer.ps1"), &[]),
            "console" => ps(&dir.join(r"ram\install-console.ps1"), &[]),
            "uninstall" => ps(&dir.join(r"scripts\uninstall.ps1"), &[]),
            "uninstall-tools" => ps(&dir.join(r"scripts\uninstall.ps1"), &["-RemoveTools"]),
            _ => continue,
        };
        out.push_str(&format!("{id}={}\n", if r.is_ok() { "ok".into() } else { r.err().unwrap_or_default() }));
    }
    out.push_str(&st().log);
    let _ = std::fs::write(dir.join("admin-result.txt"), out);
    0
}

// ---------------------------------------------------------------- installing
fn start(body: &str) -> String {
    let req = serde_json::from_str::<Value>(body).unwrap_or(json!({}));
    let deck = req.get("mode").and_then(Value::as_str) == Some("deck");
    let chosen: Vec<String> = req.get("components").and_then(Value::as_array).cloned().unwrap_or_default()
        .iter().filter_map(Value::as_str).map(String::from)
        // only the deck: the dock, and Claude in it if chosen; nothing else, whatever the page sent
        .filter(|c| !deck || c == "dock" || c == "claude").collect();
    let steps = std::iter::once(("prep", "Preparando"))
        .chain(COMPONENTS.iter().filter(|c| chosen.iter().any(|x| x == c.0) && available(c.0).is_ok()).map(|c| (c.0, c.1)))
        .collect();
    if !begin(steps) { return "{\"ok\":false}".into(); }
    let mut prefs = req.get("prefs").cloned().unwrap_or(json!({}));
    if deck && prefs.is_object() {
        // the deck alone: none of the Omega's game side switches on by itself
        for k in ["/turbo/enabled", "/games/perf_mode", "/dock/omega_pill"] { prefs[k] = json!(false); }
    }
    *PREFS.lock().unwrap_or_else(|e| e.into_inner()) = Some(prefs);
    std::thread::spawn(install);
    "{\"ok\":true}".into()
}
fn install() {
    let ids: Vec<String> = st().steps.iter().map(|s| s.0.clone()).collect();
    let has = |id: &str| ids.iter().any(|i| i == id);
    let demo = DEMO.load(Relaxed);
    let dir = appdir();
    set("prep", "running");
    let r = if demo { pause(900); Ok(()) } else { prepare(&dir) };
    if let Err(e) = &r { log(&e.to_string()); }
    set("prep", if r.is_ok() { "done" } else { "error" });
    if r.is_err() { finish(); return; }
    // the quiz's answers, before the dock and the engine start reading them
    let prefs = PREFS.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let (Some(p), false) = (prefs, demo) {
        let f = home().join(r".omega\settings.json");
        let cur = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()).unwrap_or(json!({}));
        let _ = std::fs::create_dir_all(home().join(".omega"));
        if let Err(e) = std::fs::write(&f, serde_json::to_string_pretty(&merge_prefs(cur, &p)).unwrap_or_default()) { log(&format!("preferências: {e}")); }
    }
    for id in ids.iter().filter(|i| ["dock", "ram", "claude"].contains(&i.as_str())) {
        set(id, "running");
        let r = if demo { pause(1400); Ok(()) } else {
            match id.as_str() {
                "dock" => ps(&dir.join(r"dock\install-dock.ps1"), &[]),
                "ram" => ps(&dir.join(r"ram\install-ram-engine.ps1"), &[]),
                _ => claude_hooks(),
            }
        };
        if let Err(e) = &r { log(&format!("{id}: {e}")); }
        set(id, if r.is_ok() { "done" } else { "error" });
    }
    // the admin parts together: one UAC prompt
    let admin: Vec<&str> = ADMIN.iter().copied().filter(|a| has(a)).collect();
    if !admin.is_empty() {
        for id in &admin { set(id, "running"); }
        let results = if demo { st().uac = true; pause(2200); st().uac = false; admin.iter().map(|a| (a.to_string(), true)).collect() } else { elevated(&dir, &admin) };
        for (id, ok) in results {
            // the visual layer's user half (dark mode, accent: this user's registry) after the elevated one; it restarts Explorer
            let ok = ok && (id != "visual" || demo || ps(&dir.join(r"scripts\apply-system.ps1"), &[]).map_err(|e| log(&format!("visual: {e}"))).is_ok());
            if demo && id == "visual" { pause(1200); }
            set(&id, if ok { "done" } else { "error" });
        }
    }
    if !demo { record(); }
    finish();
}

/// The settings the quiz may set (the panel's own keys, prefs.rs ranges): only these, and only as a bool or a number in
/// range, go into settings.json; everything else already there stays.
const QUIZ_KEYS: &[(&str, f64, f64)] = &[
    ("/dock/autohide", 0.0, 0.0), ("/dock/magnify", 0.0, 60.0), ("/dock/previews", 0.0, 0.0), ("/dock/preview_ms", 150.0, 2000.0),
    ("/dock/omega_pill", 0.0, 0.0), ("/dock/show_media", 0.0, 0.0), ("/dock/show_brightness", 0.0, 0.0), ("/dock/show_drives", 0.0, 0.0),
    ("/dock/show_capture", 0.0, 0.0), ("/dock/show_desktop", 0.0, 0.0), ("/dock/show_batteries", 0.0, 0.0), ("/notify/low_battery", 0.0, 0.0),
    ("/games/perf_mode", 0.0, 0.0), ("/dock/show_claude", 0.0, 0.0), ("/dock/show_media", 0.0, 0.0), ("/dock/badges", 0.0, 0.0),
    ("/dock/pendencias", 0.0, 0.0), ("/dock/win_start", 0.0, 0.0), ("/turbo/enabled", 0.0, 0.0), ("/games/perf_animations", 0.0, 0.0),
];
fn merge_prefs(mut cur: Value, prefs: &Value) -> Value {
    if !cur.is_object() { cur = json!({}); }
    for (k, lo, hi) in QUIZ_KEYS {
        let Some(v) = prefs.get(*k) else { continue };
        let ok = if lo == hi { v.is_boolean() } else { v.as_f64().is_some_and(|n| n >= *lo && n <= *hi && n.fract() == 0.0) };
        if !ok { continue; }
        let Some((sec, key)) = k[1..].split_once('/') else { continue };
        if !cur[sec].is_object() { cur[sec] = json!({}); }
        cur[sec][key] = v.clone();
    }
    cur
}

// ---------------------------------------------------------------- what is installed, and updating it
/// %USERPROFILE%\.omega\app\installed.json: the version, the components this PC has, and a fingerprint of each admin
/// part's files (an update only asks for the administrator when one of them changed)
fn installed() -> Value { std::fs::read_to_string(appdir().join("installed.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({})) }
fn record() {
    let old = installed();
    let mut comps: Vec<String> = old["components"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    let mut hashes = old["hashes"].as_object().cloned().unwrap_or_default();
    for (id, _, _) in st().steps.iter().filter(|s| s.0 != "prep" && s.2 == "done") {
        if !comps.contains(id) { comps.push(id.clone()); }
        if ADMIN.contains(&id.as_str()) { hashes.insert(id.clone(), json!(fingerprint(id))); }
    }
    let v = json!({ "version": VERSION, "components": comps, "hashes": hashes });
    let _ = std::fs::write(appdir().join("installed.json"), serde_json::to_string_pretty(&v).unwrap_or_default());
}
/// FNV-1a over the payload files an admin component installs
fn fingerprint(id: &str) -> String {
    let mine = |rel: &str| match id {
        "gpu" => rel.starts_with("gpu/"),
        "console" => rel == "ram/install-console.ps1" || rel.starts_with("ram/console/"),
        "visual" => rel.starts_with("windhawk/") || rel.starts_with("shell/") || ["steps/install-visual-admin.ps1", "scripts/apply-system.ps1", "scripts/install-windhawk-mods.ps1"].contains(&rel),
        _ => false,
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (rel, bytes) in PAYLOAD.iter().filter(|p| mine(p.0)) {
        for b in rel.as_bytes().iter().chain(bytes.iter()) { h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3); }
    }
    format!("{h:016x}")
}
fn event(level: &str, title: &str, sub: &str) {
    let line = json!({ "type": "update", "level": level, "title": title, "sub": sub }).to_string() + "\n";
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(appdir().join("events.jsonl")).and_then(|mut f| f.write_all(line.as_bytes()));
}
/// `--update`, started by the RAM engine's updater: no window. The components this PC has are installed again from this
/// newer copy; an admin part only when its files changed (then one UAC prompt). The dock announces the result.
fn update_main() -> i32 {
    let have = installed();
    let comps: Vec<String> = have["components"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    if comps.is_empty() { return 1; }
    let changed = |id: &str| have["hashes"][id].as_str() != Some(fingerprint(id).as_str());
    let steps: Vec<(&str, &str)> = std::iter::once(("prep", "Preparando"))
        .chain(COMPONENTS.iter().filter(|c| comps.iter().any(|x| x == c.0) && available(c.0).is_ok() && (!c.3 || changed(c.0))).map(|c| (c.0, c.1)))
        .collect();
    begin(steps);
    install();
    let s = st();
    let bad: Vec<&str> = s.steps.iter().filter(|x| x.2 != "done").map(|x| x.1.as_str()).collect();
    let _ = std::fs::write(appdir().join("update.log"), &s.log);
    if bad.is_empty() { event("info", &format!("Omega atualizado para {VERSION}"), "Tudo instalado. As novidades já estão valendo."); 0 }
    else { event("warn", &format!("A atualização para {VERSION} ficou incompleta"), &format!("Não instalou: {}. Detalhes em .omega\\app\\update.log", bad.join(", "))); 1 }
}

/// the payload in the repository's layout under %USERPROFILE%\.omega\app, this program next to it, and the entry in
/// Windows' installed apps
fn prepare(dir: &Path) -> Result<(), String> {
    write_payload(dir)?;
    backup_taskbar(dir);
    list_in_windows(dir)
}
/// `--register`: no installed.json, so the updater doesn't put a release over what the repository's scripts installed
fn register_main(repo: Option<&Path>) -> i32 {
    let dir = appdir();
    let kept = repo.map_or(Ok(()), |r| keep_backups(&r.join("backup"), &dir.join("backup")));
    match kept.and_then(|_| prepare(&dir)) { Ok(()) => 0, Err(e) => { let _ = std::fs::write(dir.join("register.log"), e); 1 } }
}
/// the settings saved before the Omega changed them: what isn't in `to` yet (never over an older copy)
fn keep_backups(from: &Path, to: &Path) -> Result<(), String> {
    if !from.is_dir() { return Ok(()); }
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let new = to.join(e.file_name());
        if e.path().is_file() && !new.exists() { std::fs::copy(e.path(), new).map_err(|e| format!("backup: {e}"))?; }
    }
    Ok(())
}
/// This program next to the payload, and the entry in Windows' installed apps (Settings, Control Panel, winget).
fn list_in_windows(dir: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let installed = dir.join("omega-setup.exe");
    if !same_file(&me, &installed) { std::fs::copy(&me, &installed).map_err(|e| format!("omega-setup.exe: {e}"))?; }
    let size_kb = (PAYLOAD.iter().map(|(_, b)| b.len()).sum::<usize>() + std::fs::metadata(&me).map(|m| m.len() as usize).unwrap_or(0)) / 1024;
    let uninstall = format!("\"{}\" --uninstall", installed.display());
    let quiet = format!("{uninstall} --quiet");
    let day = today();
    for (name, ty, value) in [
        ("DisplayName", "REG_SZ", "Omega-Win".to_string()),
        ("DisplayVersion", "REG_SZ", VERSION.to_string()),
        ("Publisher", "REG_SZ", "Omega".to_string()),
        ("DisplayIcon", "REG_SZ", dir.join("omega.ico").display().to_string()),
        ("InstallLocation", "REG_SZ", dir.display().to_string()),
        ("UninstallString", "REG_SZ", uninstall),
        ("QuietUninstallString", "REG_SZ", quiet),
        ("InstallDate", "REG_SZ", day),
        ("URLInfoAbout", "REG_SZ", "https://github.com/azdro-ui/omega-win".to_string()),
        ("EstimatedSize", "REG_DWORD", size_kb.to_string()),
        ("NoModify", "REG_DWORD", "1".to_string()),
        ("NoRepair", "REG_DWORD", "1".to_string()),
    ] {
        let args = ["add", UNINSTALL_KEY, "/v", name, "/t", ty, "/d", value.as_str(), "/f"];
        run("reg.exe", &args.map(OsStr::new))?;
    }
    Ok(())
}
/// "20261223", as Windows wants it
fn today() -> String {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetLocalTime(t: *mut [u16; 8]); }
    let mut t = [0u16; 8];
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}", t[0], t[1], t[3])
}
/// The taskbar's pinned apps as they were before the Omega: the dock reads and edits the same pin folder, and Windows
/// keeps its own list (order, which pins are live) in the Taskband key. Saved once, on the first install; put back by
/// scripts\uninstall.ps1. shortcut: an install made before this existed saves the pins as they are at its next update.
fn backup_taskbar(dir: &Path) {
    let b = dir.join("backup");
    let pins = b.join("taskbar-pins");
    if pins.exists() { return; }
    if std::fs::create_dir_all(&pins).is_err() { return; }
    let src = PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    for e in std::fs::read_dir(&src).into_iter().flatten().flatten() { let _ = std::fs::copy(e.path(), pins.join(e.file_name())); }
    let reg = b.join("taskband.reg").to_string_lossy().into_owned();
    if let Err(e) = run("reg.exe", &["export", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband", &reg, "/y"].map(OsStr::new)) { log(&format!("barra de tarefas: {e}")); }
}
/// tools the Omega installed itself (not ones the PC already had): only these go when uninstalling with the tools
fn tools_file() -> PathBuf { appdir().join(r"backup\tools-installed.txt") }
/// was this tool installed by the Omega? With no record (an install older than the record), yes: the old behaviour
fn omega_tool(id: &str) -> bool { std::fs::read_to_string(tools_file()).map_or(true, |t| t.lines().any(|l| l.trim() == id)) }

fn write_payload(dir: &Path) -> Result<(), String> {
    for (rel, bytes) in PAYLOAD {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap_or(dir)).and_then(|_| std::fs::write(&p, bytes)).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::create_dir_all(dir.join(r"gpu\results")).map_err(|e| e.to_string())
}
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) { (Ok(x), Ok(y)) => x == y, _ => false }
}
// ---------------------------------------------------------------- uninstalling
fn start_uninstall(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    let (tools, purge) = (v["tools"].as_bool().unwrap_or(false), v["purge"].as_bool().unwrap_or(false));
    if !begin(uninstall_steps(tools, purge)) { return "{\"ok\":false}".into(); }
    std::thread::spawn(move || uninstall(tools, purge));
    "{\"ok\":true}".into()
}
fn uninstall_steps(tools: bool, purge: bool) -> Vec<(&'static str, &'static str)> {
    let mut steps = vec![("system", "Dock, memória, placa de vídeo, visual e barra de tarefas"), ("hooks", "Claude no dock")];
    if tools { steps.push(("tools", "Ferramentas que vieram com o Omega")); }
    steps.push(("files", if purge { "Arquivos e preferências" } else { "Arquivos do Omega" }));
    steps
}
fn uninstall(tools: bool, purge: bool) {
    let demo = DEMO.load(Relaxed);
    let step = |id: &str, f: &dyn Fn() -> Result<(), String>| {
        set(id, "running");
        let r = f();
        if let Err(e) = &r { log(&format!("{id}: {e}")); }
        set(id, if r.is_ok() { "done" } else { "error" });
    };
    // everything that was installed, reverted by the project's own script, elevated once (it also restarts Explorer).
    // shortcut: run elevated, its HKCU is the user's only when the admin is the same account (the usual setup); with a
    // separate admin account the dark mode/accent values would need a second, non-elevated pass
    set("system", "running");
    // installed by hand from the repository (no installer folder): the scripts it needs are written there first
    if !demo && !appdir().join(r"scripts\uninstall.ps1").exists() { if let Err(e) = write_payload(&appdir()) { log(&e); } }
    let ok = if demo { st().uac = true; pause(2200); st().uac = false; true }
        else { elevated(&appdir(), &[if tools { "uninstall-tools" } else { "uninstall" }]).first().is_some_and(|r| r.1) };
    set("system", if ok { "done" } else { "error" });
    if !ok {
        // the permission refused, or the revert failed: the Omega is still on. Nothing of it is deleted and it stays in
        // Windows' list, so it can be uninstalled again (it used to vanish from there, still installed)
        log("Nada foi apagado: o Omega continua instalado e na lista de aplicativos do Windows. Tente de novo e aceite o pedido de permissão.");
        let rest: Vec<String> = st().steps.iter().filter(|s| s.2 == "pending").map(|s| s.0.clone()).collect();
        for id in rest { set(&id, "error"); }
        finish();
        return;
    }
    step("hooks", &|| if demo { pause(1400); Ok(()) } else { claude_unhooks() });
    if tools {
        step("tools", &|| {
            if demo { pause(1200); return Ok(()); }
            let up = rusty_dir().join("Update.exe");
            if up.exists() && omega_tool("rustyfiles") { run(&up, &["--uninstall".as_ref()]) } else { Ok(()) }
        });
    }
    step("files", &|| {
        if demo { pause(1000); return Ok(()); }
        let h = home().join(".omega");
        let _ = std::fs::remove_dir_all(h.join("dock"));
        if purge {
            // everything under ~/.omega but the folder this program runs from (it goes once we exit)
            for e in std::fs::read_dir(&h).into_iter().flatten().flatten() {
                if e.file_name() != "app" { let p = e.path(); let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) }; }
            }
        }
        let _ = run("reg.exe", &["delete".as_ref(), UNINSTALL_KEY.as_ref(), "/f".as_ref()]);
        REMOVE_APPDIR.store(true, Relaxed);
        Ok(())
    });
    finish();
}

// ---------------------------------------------------------------- Claude Code hooks
// PermissionRequest: Claude asking you, answered on the dock (dock/src/claude_ask.rs); its hook waits for that answer
// StopFailure, Interrupt, PostToolUseFailure: the turn or tool ended without Stop / PostToolUse; without them a question or
// "Pensando…" stays on the dock. An event an older Claude Code doesn't know is skipped by it, the rest of the file holds.
const HOOK_EVENTS: [&str; 14] = ["UserPromptSubmit", "PreToolUse", "PostToolUse", "PostToolUseFailure", "Notification", "PermissionRequest", "Stop",
    "StopFailure", "Interrupt", "SessionStart", "SessionEnd", "PreCompact", "PostCompact", "SubagentStart"];
fn claude_settings() -> PathBuf { home().join(r".claude\settings.json") }
/// the dock's status hooks in ~/.claude/settings.json, pointing at the installed dock; older Omega hooks are replaced,
/// everything else in the file is kept (a copy of the file before goes to settings.json.omega-bak)
fn claude_hooks() -> Result<(), String> {
    edit_claude(|v| with_hooks(v, &home().join(r".omega\dock\bin\omega-dock.exe").to_string_lossy().replace('\\', "/")))
}
fn claude_unhooks() -> Result<(), String> {
    if !claude_settings().exists() { return Ok(()); }
    edit_claude(without_hooks)
}
fn edit_claude(f: impl FnOnce(&mut Value)) -> Result<(), String> {
    let path = claude_settings();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{}".into());
    let mut v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("~/.claude/settings.json inválido: {e}"))?;
    f(&mut v);
    let _ = std::fs::write(path.with_extension("json.omega-bak"), &text);
    std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| e.to_string())
}
fn with_hooks(v: &mut Value, exe: &str) {
    if !v.is_object() { *v = json!({}); }
    let hooks = v.as_object_mut().map(|o| o.entry("hooks").or_insert_with(|| json!({}))).filter(|h| h.is_object());
    let Some(hooks) = hooks else { return };
    for ev in HOOK_EVENTS {
        let list = hooks.as_object_mut().map(|o| o.entry(ev).or_insert_with(|| json!([])));
        let Some(Value::Array(list)) = list else { continue };
        list.retain(|e| !e.to_string().contains("omega-dock")); // an older Omega hook (another path)
        let timeout = if ev == "PermissionRequest" { 600 } else { 5 };
        let mut entry = json!({ "hooks": [{ "type": "command", "command": exe, "args": ["--claude-hook"], "timeout": timeout }] });
        if ev.ends_with("ToolUse") || ev == "PermissionRequest" { entry["matcher"] = json!("*"); }
        list.push(entry);
    }
}
/// only the Omega entries go; events left empty go with them
fn without_hooks(v: &mut Value) {
    let Some(hooks) = v.get_mut("hooks").and_then(Value::as_object_mut) else { return };
    for list in hooks.values_mut() { if let Value::Array(l) = list { l.retain(|e| !e.to_string().contains("omega-dock")); } }
    hooks.retain(|_, l| !l.as_array().is_some_and(|a| a.is_empty()));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hooks_are_merged_not_duplicated_and_removed_cleanly() {
        let mut v = json!({ "model": "x", "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "D:/old/omega-dock.exe", "args": ["--claude-hook"] }] }, { "hooks": [{ "type": "command", "command": "other" }] }] } });
        with_hooks(&mut v, "C:/u/.omega/dock/bin/omega-dock.exe");
        with_hooks(&mut v, "C:/u/.omega/dock/bin/omega-dock.exe");
        assert_eq!(v["model"], "x", "the rest of the file is kept");
        let stop = v["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2, "the other hook stays, the old Omega one is replaced, no duplicates");
        assert!(stop.iter().any(|e| e.to_string().contains("C:/u/.omega")));
        assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], "*");
        assert_eq!(v["hooks"].as_object().unwrap().len(), HOOK_EVENTS.len());
        for ev in ["StopFailure", "Interrupt", "PostToolUseFailure"] { assert!(v["hooks"][ev][0].to_string().contains("--claude-hook"), "{ev} clears a question left on the dock"); }
        assert_eq!(v["hooks"]["PermissionRequest"][0]["hooks"][0]["timeout"], 600, "it waits for the dock's answer");
        without_hooks(&mut v);
        assert_eq!(v["model"], "x");
        assert_eq!(v["hooks"], json!({ "Stop": [{ "hooks": [{ "type": "command", "command": "other" }] }] }), "only the user's own hook is left");
    }
    #[test]
    fn the_first_backups_are_never_replaced() {
        let d = std::env::temp_dir().join(format!("omega-setup-{}", std::process::id()));
        let (from, to) = (d.join("repo"), d.join("app"));
        for p in [&from, &to] { std::fs::create_dir_all(p).unwrap(); }
        for (p, t) in [(from.join("a.reg"), "novo"), (from.join("b.reg"), "b"), (to.join("a.reg"), "original")] { std::fs::write(p, t).unwrap(); }
        keep_backups(&from, &to).unwrap();
        assert_eq!([std::fs::read_to_string(to.join("a.reg")).unwrap(), std::fs::read_to_string(to.join("b.reg")).unwrap()], ["original", "b"]);
        assert!(keep_backups(&d.join("nada"), &to).is_ok());
        std::fs::remove_dir_all(d).unwrap();
        assert!(today().len() == 8 && today().starts_with("20"));
    }
    #[test]
    fn quiz_answers_go_into_the_panel_settings() {
        let cur = json!({ "dock": { "magnify": 26, "aliases": { "a": "Mouse" } }, "ram": { "p7_pct": 30 } });
        let prefs = json!({ "/dock/magnify": 45, "/dock/autohide": false, "/games/perf_mode": true, "/dock/preview_ms": 99999, "/ram/p7_pct": 99, "/dock/previews": "yes" });
        let v = merge_prefs(cur, &prefs);
        assert_eq!((v["dock"]["magnify"].clone(), v["dock"]["autohide"].clone(), v["games"]["perf_mode"].clone()), (json!(45), json!(false), json!(true)));
        assert_eq!(v["dock"]["aliases"]["a"], "Mouse", "what was there stays");
        assert!(v["dock"].get("preview_ms").is_none() && v["dock"].get("previews").is_none(), "out of range / wrong type dropped");
        assert_eq!(v["ram"]["p7_pct"], 30, "keys the quiz doesn't own are never touched");
        assert_eq!(merge_prefs(json!(null), &json!({ "/dock/magnify": 0 })), json!({ "dock": { "magnify": 0 } }));
    }
    #[test]
    fn the_payload_is_all_there() {
        assert!(PAYLOAD.iter().all(|(_, b)| b.len() > 100));
        // every admin part has files behind its fingerprint (else an update would never reinstall it)
        for id in ADMIN { assert_ne!(fingerprint(id), fingerprint("nothing"), "{id} has no files in the payload"); }
        assert!(PAGE.contains("__TOKEN__"));
        // every mod omega-mods.json installs travels with the installer
        let cfg: Value = serde_json::from_slice(PAYLOAD.iter().find(|p| p.0 == "windhawk/omega-mods.json").unwrap().1.strip_prefix(b"\xef\xbb\xbf").unwrap_or(PAYLOAD.iter().find(|p| p.0 == "windhawk/omega-mods.json").unwrap().1)).unwrap();
        for m in cfg["mods"].as_array().unwrap() {
            let rel = format!("windhawk/mods/{}.wh.cpp", m["id"].as_str().unwrap());
            assert!(PAYLOAD.iter().any(|p| p.0 == rel), "{rel} is missing from the payload");
        }
    }
}
