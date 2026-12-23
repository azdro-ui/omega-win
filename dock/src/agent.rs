//! The agent, in-process since 2026-12-07: everything the omega-battery.exe helper (C#/.NET, ~33 MB, its own process) did
//! for the dock — pinned/open apps and their icons, maximized/full-screen/game state and performance mode, the commands
//! (activate, launch, menus, pin...), batteries, drives, Recycle Bin, brightness, audio output and its habits, Windows
//! notifications — now threads of the dock. Same `Msg`s and the same one-line commands as the old stdin/stdout protocol.
//! agent_win.rs: apps, windows, performance mode, hooks, previews · agent_sys.rs: devices, drives, trash, brightness,
//! audio output, habits, toasts. The dock is built with panic = "abort": every Windows failure here is "no result".
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub key: String,
    pub name: String,
    /// index in the pin list ("launch <i>"), if pinned
    pub pin: Option<usize>,
    /// window handles ("activate <hwnd>" only accepts these)
    pub wins: Vec<i64>,
    pub active: bool,
}

/// A battery-powered device (Bluetooth, BLE, Compx 2.4G receivers), every 30 s and on device changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// headphones, mouse, keyboard, gamepad, pen, phone, device
    pub kind: String,
    pub level: Option<u8>,
    pub charging: bool,
    pub online: bool,
}

#[derive(Debug, PartialEq)]
pub enum Msg {
    Apps(Vec<App>),
    /// the shell's own 64 px icon, premultiplied BGRA, top-down
    Icon { key: String, w: u32, h: u32, px: Vec<u8> },
    /// one of Omega's own pages (an Edge app window, whose own icon is a 32 px favicon): the dock draws the logo itself
    OmegaIcon(String),
    Chrome { maxed: bool },
    Fullscreen(bool),
    Perf { on: bool, game: bool },
    /// an app's jump-list tasks (id, title) for its right-click menu
    Menu { key: String, tasks: Vec<(String, String)>, pinned: bool, wins: usize, can_pin: bool },
    /// the Recycle Bin: how many items, how many bytes
    Trash { items: i64, bytes: i64 },
    /// the Start panel's files for `q` (answers.rs); `listing`: the disks are being listed for the first time
    Files { q: String, found: Vec<(String, bool)>, listing: bool },
    /// the disks were listed again
    Listed,
    /// what a command typed in the Start panel said, and its exit code once it is over
    Ran { id: u32, lines: Vec<String>, code: Option<i32> },
    /// the shelf's files: still there, zipped, converted (shelf.rs)
    Shelf(crate::shelf::News),
    /// the Omega settings (omega-ram's /api/prefs), the open apps (/api/state) and the update status, as JSON text
    Prefs { prefs: String, state: String, update: String },
    /// a settings write ("prefs", "policy", "gpu", "habits", "action ...") went through or not
    PrefsDone { what: String, ok: bool },
    /// Windows' own settings the deck shows (dark, notif, night, power, bt, wifi), as JSON
    WinState(String),
    /// a window flashed for attention (taskbar flash)
    Attn(i64),
    /// monitor brightness over DDC/CI: None = the monitor doesn't answer
    Brightness(Option<u8>),
    /// an ejectable drive plugged in (`added`) or gone
    Drive { letter: char, label: String, added: bool },
    Batteries(Vec<Device>),
    /// the bottom-edge hot zone, from edge.rs
    Hot(bool),
    /// the cursor is over the dock's own area (edge.rs, from the mouse itself: true even when another window covers it)
    Near(bool),
    /// Start's "All apps" (shell:AppsFolder): display name, parsing name (to launch it and get its icon)
    AllApps(Vec<(String, String)>),
    /// what Claude Code is doing (claude.rs); None = nothing
    Claude(Option<crate::claude::Status>),
    /// Claude asking you (claude.rs), oldest first
    ClaudeAsks(Vec<crate::claude::Ask>),
    /// a game came to the front: the "Modo Omega" pill (anim.rs)
    Omega,
    /// settings.json changed (the customization panel saved)
    Settings,
    /// apps' badges (badges.rs): lowercase AUMID -> count, "" = a dot
    Badges(std::collections::HashMap<String, String>),
    /// notifications still in the Action Center, per app (badges.rs)
    Toasts(crate::badges::Toasts),
    /// the Win key pressed alone: the dock's Start panel opens (agent_win.rs on_key)
    StartKey,
    /// browser downloads in progress (pendencias.rs)
    Downloads(Vec<crate::pendencias::Dl>),
    /// what an app's window shows on its taskbar button (taskband.rs): its progress, its overlay icon (premultiplied BGRA)
    Progress { win: i64, now: crate::taskband::Progress },
    Overlay { win: i64, icon: Option<(u32, u32, Vec<u8>)> },
}

static OUT: OnceLock<(Mutex<Sender<Msg>>, fn())> = OnceLock::new();
/// where say() goes: set before the tray spy starts, whose messages may come before the agent does
pub fn listen(tx: Sender<Msg>, wake: fn()) { let _ = OUT.set((Mutex::new(tx), wake)); }
/// one message to the dock (its UI thread is woken)
pub fn say(m: Msg) {
    if let Some((tx, wake)) = OUT.get() {
        if tx.lock().map(|t| t.send(m).is_ok()).unwrap_or(false) { wake(); }
    }
}

/// an auto-reset event (the C# AutoResetEvent): set() wakes one wait; wait() is true when set, false on timeout
pub struct Wake { m: Mutex<bool>, c: Condvar }
impl Wake {
    pub const fn new() -> Wake { Wake { m: Mutex::new(false), c: Condvar::new() } }
    pub fn set(&self) { if let Ok(mut g) = self.m.lock() { *g = true; self.c.notify_one(); } }
    pub fn wait(&self, ms: u64) -> bool {
        let Ok(g) = self.m.lock() else { return false };
        let Ok((mut g, _)) = self.c.wait_timeout_while(g, Duration::from_millis(ms), |set| !*set) else { return false };
        std::mem::replace(&mut *g, false)
    }
}

/// "refresh": every state otherwise sent only on change goes out again
pub static RESEND_MAIN: AtomicBool = AtomicBool::new(false);
static MAIN_WAKE: Wake = Wake::new();
/// the window in front, the full screen or a device changed: the main loop looks now instead of at its next turn
pub fn poke() { MAIN_WAKE.set(); }
/// a device came or went: batteries are re-read at this time (ms since START), 0 = nothing pending
pub static DEV_DUE: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<Instant> = OnceLock::new();
pub fn now_ms() -> u64 { START.get_or_init(Instant::now).elapsed().as_millis() as u64 }

pub struct Agent { cmds: Sender<String> }

impl Agent {
    /// Starts every watcher; messages go to `tx`, then `wake` posts to the dock's UI thread.
    pub fn start(tx: Sender<Msg>, wake: fn()) -> Agent {
        listen(tx, wake);
        now_ms();
        crate::agent_win::start();
        crate::claude::watch();
        watch_settings();
        crate::badges::watch();
        crate::pendencias::watch();
        let (ctx, crx) = channel::<String>();
        // commands run here, never on the UI thread: some wait on the shell (jump lists, shortcuts, launching)
        spawn("agent-cmd", move || {
            crate::agent_win::com_init(true);
            for cmd in crx { run(cmd.trim()); }
        });
        spawn("agent-main", main_loop);
        Agent { cmds: ctx }
    }
    /// One command line, as the old agent read them from stdin.
    pub fn send(&mut self, cmd: &str) { let _ = self.cmds.send(cmd.to_string()); }
}
// the dock closing: never leave Windows without its animations/transparency (performance mode applied during a game)
impl Drop for Agent { fn drop(&mut self) { crate::agent_win::perf_restore(); } }

/// settings.json written by the panel: one change notification on %USERPROFILE%\.omega (the folder), then a look at the
/// file's time; the dock redraws, the agent's own readers pick the new values up by themselves (settings.rs re-reads)
fn watch_settings() {
    spawn("settings-watch", || unsafe {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::Storage::FileSystem::*;
        use windows::Win32::System::Threading::WaitForSingleObject;
        let dir = crate::settings::path().parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let Ok(h) = FindFirstChangeNotificationW(&windows::core::HSTRING::from(dir.to_string_lossy().as_ref()), false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME) else { return };
        let stamp = || std::fs::metadata(crate::settings::path()).and_then(|m| m.modified()).ok();
        let mut last = stamp();
        crate::settings::watched();
        say(Msg::Settings); // the values in force at start (hot zone, magnification)
        loop {
            if WaitForSingleObject(h, u32::MAX) == WAIT_OBJECT_0 {
                std::thread::sleep(Duration::from_millis(60));
                let now = stamp();
                // read here, off the UI thread, before the dock asks
                if now != last { last = now; crate::settings::reload(); let _ = crate::settings::get(); say(Msg::Settings); }
                if FindNextChangeNotification(h).is_err() { return; }
            }
        }
    });
}

pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) { let _ = std::thread::Builder::new().name(name.into()).spawn(f); }

/// Performance mode, the audio-output habits, drives, the Recycle Bin, RAM/GPU alerts, batteries: on what poke() tells it,
/// else every 3 s (every second while a drive may be mounting or a game has just left).
fn main_loop() {
    use crate::{agent_sys as s, agent_win as w};
    w::com_init(false);
    w::perf_restore(); // values left behind by a run that was killed while a game was open
    s::toast_register();
    let mut perf = w::PerfState::default();
    let (mut trash_at, mut next_batt, mut quick) = (0u64, 0u64, 0u64);
    loop {
        let force = RESEND_MAIN.swap(false, Relaxed);
        if force { perf.announced = false; s::trash_resend(); }
        w::perf_tick(&mut perf);
        s::habit_tick();
        s::check_drives();
        if now_ms() >= trash_at && !perf.game && s::DOCK_UP.load(Relaxed) { s::check_trash(); trash_at = now_ms() + 2900; }
        s::check_events();
        let due = DEV_DUE.load(Relaxed);
        if due != 0 { quick = now_ms() + 8000; }
        let dev_due = due != 0 && now_ms() >= due;
        if dev_due { let _ = DEV_DUE.compare_exchange(due, 0, Relaxed, Relaxed); }
        if force || dev_due || now_ms() >= next_batt {
            if !w::FULLSCREEN.load(Relaxed) && !perf.on { say(Msg::Batteries(s::batteries())); } // no device I/O while gaming
            next_batt = now_ms() + 30_000;
        }
        MAIN_WAKE.wait(if perf.settling() || now_ms() < quick { 1000 } else { 3000 });
    }
}

fn arg<'a>(cmd: &'a str, verb: &str, max: usize) -> Option<&'a str> {
    if cmd.len() >= max { return None; }
    cmd.strip_prefix(verb)?.strip_prefix(' ')
}
fn letter(s: &str) -> Option<char> { let c = s.chars().next()?; (s.len() == 1 && c.is_ascii_uppercase()).then_some(c) }

/// the old agent's commands (OmegaBattery.cs Watch), minus Zebar's place/region/raise
pub fn run(cmd: &str) {
    use crate::{agent_sys as s, agent_win as w};
    match cmd {
        "refresh" => { w::refresh(); RESEND_MAIN.store(true, Relaxed); MAIN_WAKE.set(); }
        "nohot" | "noart" => {} // the dock owns the hot zone and the album art since 2026-12-04
        "quick" => w::win_key(0x41),
        "notif" => w::win_key(0x4E),
        "showdesktop" => w::win_key(0x44),
        "startmenu" => w::start_menu(),
        "habitundo" => s::habit_undo(),
        "trashopen" => w::shell_open("explorer.exe", Some("shell:RecycleBinFolder"), None),
        "trashempty" => s::trash_empty(),
        "trashempty!" => s::trash_empty_now(),
        "shown" => { s::DOCK_UP.store(true, Relaxed); s::check_trash(); }
        "hidden" => s::DOCK_UP.store(false, Relaxed),
        "taskmgr" => w::shell_open("taskmgr.exe", None, None),
        "apps" => say(Msg::AllApps(w::all_apps())),
        "prefsget" => s::prefs_get(),
        "winstate" => s::win_state(),
        "files" => w::shell_open("explorer.exe", None, None),
        _ => {
            if let Some(a) = arg(cmd, "activate", 40) { w::activate(a, true) }
            else if let Some(a) = arg(cmd, "focus", 40) { w::activate(a, false) }
            else if let Some(a) = arg(cmd, "launch", 20) { w::launch_pin(a) }
            else if let Some(a) = arg(cmd, "menu", 500) { w::menu_for(a) }
            else if let Some(a) = arg(cmd, "prefspost", 200_000) { s::prefs_post(a) }
            else if let Some(a) = arg(cmd, "winset", 60) { s::win_set(a) }
            else if let Some(a) = arg(cmd, "jl", 10) { w::run_jump(a) }
            else if let Some(a) = arg(cmd, "open", 500) { w::open_new(a, false) }
            else if let Some(a) = arg(cmd, "runas", 500) { w::open_new(a, true) }
            else if let Some(a) = arg(cmd, "close", 500) { w::close_app(a) }
            else if let Some(a) = arg(cmd, "pin", 500) { w::pin_app(a, true) }
            else if let Some(a) = arg(cmd, "unpin", 500) { w::pin_app(a, false) }
            else if let Some(a) = arg(cmd, "order", 400) { w::set_order(a) }
            else if let Some(a) = arg(cmd, "dropopen", usize::MAX) { w::drop_open(a) }
            else if let Some(a) = arg(cmd, "appicon", 2000) { w::app_icon(a) }
            else if let Some(a) = arg(cmd, "mediaapp", 500) { w::media_app(a) }
            else if let Some(a) = arg(cmd, "openapp", 2000) { w::shell_open(&format!("shell:AppsFolder\\{a}"), None, None) }
            // the Start panel (2026-12-17): a file's icon (recent files), any file, URI or search to open, an app as admin
            else if let Some(a) = arg(cmd, "fileicon", 2000) { w::file_icon(a) }
            else if let Some(a) = arg(cmd, "shellopen", 4000) { w::shell_open(a, None, None) }
            else if let Some(a) = arg(cmd, "showfile", 4000) { w::shell_open("explorer.exe", Some(&format!("/select,\"{a}\"")), None) }
            else if let Some(a) = arg(cmd, "openwith", 4000) { let (f, p) = a.split_once('\t').unwrap_or((a, "")); w::shell_open(f, Some(p), None) }
            else if let Some(a) = arg(cmd, "runapp", 2000) { w::shell_open(&format!("shell:AppsFolder\\{a}"), None, Some("runas")) }
            else if let Some(a) = arg(cmd, "power", 20) { w::power(a) }
            else if let Some(a) = arg(cmd, "brightness", 20) { s::brightness_cmd(a) }
            else if let Some(a) = arg(cmd, "audioout", 200) { s::set_audio_output(a); }
            else if let Some(a) = arg(cmd, "trash", usize::MAX) { s::trash_paths(a) }
            else if let Some(a) = arg(cmd, "toast", 500) { let (t, b) = a.split_once('\t').unwrap_or((a, "")); s::toast(t, b) }
            else if let Some(l) = arg(cmd, "eject", 8).and_then(letter) { s::eject(l) }
            else if let Some(l) = arg(cmd, "opendrive", 12).and_then(letter) { s::open_drive(l) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_parse_like_the_old_agent() {
        assert_eq!(arg("activate 1234", "activate", 40), Some("1234"));
        assert_eq!(arg("activatex 1", "activate", 40), None);
        assert_eq!(arg("pin opera", "pin", 500), Some("opera"));
        assert_eq!(arg("pin opera", "pinx", 500), None);
        assert_eq!(arg(&format!("menu {}", "x".repeat(600)), "menu", 500), None); // the C# length caps
        assert_eq!(arg("eject E", "eject", 8).and_then(letter), Some('E'));
        assert_eq!(arg("eject e", "eject", 8).and_then(letter), None);
        assert_eq!(arg("opendrive EF", "opendrive", 12).and_then(letter), None);
    }
    #[test]
    fn wake_is_auto_reset() {
        let w = Wake::new();
        assert!(!w.wait(1));
        w.set();
        assert!(w.wait(1) && !w.wait(1));
    }
}
