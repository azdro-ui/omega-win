// Omega dock (native). Replaces the Zebar/WebView2 dock pill with Windows.UI.Composition, everything tray.html had:
// start, pinned and open apps (previews with a close X, jump lists, drag to reorder, file drops), Recycle Bin, now playing,
// background apps' tray icons (Zebar's systray-util), network, sound (panel with outputs), brightness, drives, Snipping
// Tool, clock (notifications), battery rings of the peripherals, show desktop.
//   - real blur behind the pill (HostBackdropBrush; impossible through WebView2),
//   - the living shape of tray.js: one outline whose top edge swells under the cursor, icons growing under it and
//     neighbours making room, driven by closed-form springs that keep their velocity (spring.js),
//   - the agent (agent*.rs, in-process since 2026-12-07): apps, icons, batteries, hiding over maximized/full-screen/games.
// Idle it blocks on messages (0 CPU); in motion it steps once per display frame (DwmFlush) until everything rests.
#![windows_subsystem = "windows"]

mod agent;
mod agent_sys;
mod agent_win;
mod anim;
mod answers;
mod claude;
mod clawd;
mod omega;
mod order;
mod pixel;
mod settings;
mod audio;
mod badges;
mod pendencias;
mod dock;
mod drop;
mod edge;
mod gfx;
mod icons;
mod media;
mod net;
mod shape;
mod shelf;
mod spring;
mod systray;
mod taskband;
mod tray;
mod when;

use dock::*;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::{
    core::*,
    Win32::Foundation::*,
    Win32::Graphics::Dwm::*,
    Win32::Graphics::Gdi::ScreenToClient,
    Win32::System::LibraryLoader::GetModuleHandleW,
    Win32::System::Ole::{OleInitialize, RegisterDragDrop, RevokeDragDrop},
    Win32::UI::HiDpi::*,
    Win32::UI::WindowsAndMessaging::*,
};

/// The dock window, for threads that wake it (agent, audio, media, network, tray).
static UI: AtomicIsize = AtomicIsize::new(0);

/// Wakes the UI thread with `msg` (from any thread).
pub fn post(msg: u32) {
    let h = UI.load(Ordering::Relaxed);
    if h != 0 { unsafe { let _ = PostMessageW(HWND(h as _), msg, WPARAM(0), LPARAM(0)); } }
}

/// Diagnostics to %USERPROFILE%\.omega\dock.log, only when OMEGA_DOCK_LOG is set.
/// Hands the heaps' free pages back to Windows (HeapOptimizeResources: decommits what was freed, drops the heap's
/// caches); nothing in use leaves memory, unlike a working-set trim (2026-12-18: the heaps were 70-87 % free pages after
/// the shell work at start: app lists, Start's pins, adapters).
pub fn tidy() {
    #[repr(C)] struct Opt { version: u32, flags: u32 }
    let o = Opt { version: 1, flags: 0 };
    unsafe {
        let _ = windows::Win32::System::Memory::HeapSetInformation(None, windows::Win32::System::Memory::HEAP_INFORMATION_CLASS(3), Some(&o as *const _ as _), std::mem::size_of::<Opt>());
    }
}

pub fn log(line: &str) {
    if std::env::var_os("OMEGA_DOCK_LOG").is_none() { return; }
    let path = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\dock.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "{:?} {line}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
    }
}

static mut DOCK: Option<Dock> = None;

#[allow(static_mut_refs)]
fn dock() -> Option<&'static mut Dock> { unsafe { DOCK.as_mut() } }

/// Read-only access for callbacks that only look (the Zebar re-hide hook).
#[allow(static_mut_refs)]
pub fn dock_ref() -> Option<&'static Dock> { unsafe { DOCK.as_ref() } }

fn lo(lp: LPARAM) -> f32 { (lp.0 & 0xffff) as i16 as f32 }
fn hi(lp: LPARAM) -> f32 { ((lp.0 >> 16) & 0xffff) as i16 as f32 }

/// The floating notes' windows (dock/notes.rs).
pub extern "system" fn note_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = dock().and_then(|d| d.note_msg(hwnd, msg, wp, lp)) { return r; }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(d) = dock() else { return unsafe { DefWindowProcW(hwnd, msg, wp, lp) } };
    match msg {
        WM_MOUSEMOVE => d.mouse_move(lo(lp), hi(lp)),
        WM_MOUSELEAVE_ => d.mouse_leave(),
        WM_LBUTTONDOWN => d.button_down(lo(lp), hi(lp)),
        WM_LBUTTONUP => d.click(lo(lp), hi(lp)),
        WM_CAPTURECHANGED => { if lp.0 != hwnd.0 as isize { d.capture_lost(); } }
        WM_RBUTTONUP => d.right_click(lo(lp), hi(lp)),
        WM_MBUTTONUP => d.middle_click(lo(lp), hi(lp)),
        WM_MOUSEWHEEL => {
            let mut p = POINT { x: lo(lp) as i32, y: hi(lp) as i32 }; // screen coordinates
            unsafe { let _ = ScreenToClient(hwnd, &mut p); }
            d.wheel(p.x as f32, p.y as f32, ((wp.0 >> 16) & 0xffff) as i16);
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // the Start panel's search field (the dock takes the keyboard only while it is open)
        WM_KEYDOWN => { if !d.key_down(wp.0 as u32) { return unsafe { DefWindowProcW(hwnd, msg, wp, lp) }; } }
        WM_CHAR => d.char_in(wp.0 as u32),
        WM_ACTIVATE => { d.on_activate(wp.0 & 0xffff != 0); return unsafe { DefWindowProcW(hwnd, msg, wp, lp) }; } // it also gives the keyboard focus
        WM_AGENT => d.on_agent(),
        WM_AUDIO => d.on_audio(),
        WM_NET => d.on_net(),
        WM_MEDIA => d.on_media(),
        WM_TRAY => d.on_tray(),
        WM_DEMO => d.omega_show(),
        WM_RAISE => d.raise_top(true),
        crate::dock::WM_PROBE => d.probe(wp.0),
        crate::dock::WM_AJUSTES => d.open_ajustes(),
        crate::dock::WM_SHELF_DRAG => {
            let files = d.shelf_drag();
            if !files.is_empty() {
                shelf::drag(hwnd, &files); // until the drop: messages keep coming to this procedure meanwhile
                if let Some(d) = dock() { d.shelf_dropped(); }
            }
        }
        WM_TIMER => d.on_timer(wp.0),
        WM_SETTINGCHANGE => { d.set_calm(); return unsafe { DefWindowProcW(hwnd, msg, wp, lp) }; }
        WM_HOTKEY => d.notes_hotkey(),
        WM_DISPLAYCHANGE | WM_DPICHANGED => d.set_scale(unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0),
        WM_DESTROY => {
            d.shutdown();
            unsafe {
                let _ = RevokeDragDrop(hwnd);
                PostQuitMessage(0);
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

/// File drops: the dock decides from the cursor's place (screen -> window).
struct Drops(HWND);
impl Drops {
    fn at(&self, sx: i32, sy: i32) -> (f32, f32) {
        let mut p = POINT { x: sx, y: sy };
        unsafe { let _ = ScreenToClient(self.0, &mut p); }
        (p.x as f32, p.y as f32)
    }
}
impl drop::DropSink for Drops {
    fn over(&self, x: i32, y: i32) -> bool { dock().is_some_and(|d| { let (x, y) = self.at(x, y); d.drop_over(x, y) }) }
    fn take(&self, x: i32, y: i32, files: Vec<String>) { if let Some(d) = dock() { let (x, y) = self.at(x, y); d.drop_files(x, y, files); } }
    fn leave(&self) { if let Some(d) = dock() { d.drop_leave(); } }
}

/// Task Scheduler starts the dock at below-normal CPU, low disk and low memory priority, and every program opened from the
/// dock, games included, was born with the same (measured 2026-12-22). Back to what Explorer gives them.
fn normal_priority() {
    #[link(name = "ntdll")]
    unsafe extern "system" { fn NtSetInformationProcess(h: HANDLE, class: i32, info: *const u32, len: u32) -> i32; }
    unsafe {
        use windows::Win32::System::Threading::*;
        let me = GetCurrentProcess();
        let cpu = SetPriorityClass(me, NORMAL_PRIORITY_CLASS).is_ok();
        let (disk, mem) = (NtSetInformationProcess(me, 33, &2, 4), NtSetInformationProcess(me, 39, &5, 4)); // ProcessIoPriority, ProcessPagePriority: normal
        if !cpu || disk != 0 || mem != 0 { log(&format!("prioridade normal: cpu {cpu} disco {disk:#x} memória {mem:#x}")); }
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--claude-hook") { std::process::exit(claude::hook_main()); }
    if args.get(1).map(String::as_str) == Some("--icons") { std::process::exit(agent_win::icons_main()); }
    if args.get(1).map(String::as_str) == Some("--ajustes") {
        // "omega-dock --ajustes": the running dock opens its Ajustes (the Omega settings)
        unsafe { if let Ok(h) = FindWindowW(w!("OmegaDock"), None) { let _ = PostMessageW(h, crate::dock::WM_AJUSTES, WPARAM(0), LPARAM(0)); } }
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--demo") {
        // "omega-dock --demo": the running dock plays the Modo Omega pill (to see it without a game)
        unsafe { if let Ok(h) = FindWindowW(w!("OmegaDock"), None) { let _ = PostMessageW(h, WM_DEMO, WPARAM(0), LPARAM(0)); } }
        return Ok(());
    }
    unsafe {
        // one dock per session
        let _single = windows::Win32::System::Threading::CreateMutexW(None, true, w!("Local\\OmegaDockNative"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS { return Ok(()); }
        normal_priority();
        // ahead of busy work (an extraction, a compile) when it has to move: the UI thread only runs when something happens
        let _ = windows::Win32::System::Threading::SetThreadPriority(windows::Win32::System::Threading::GetCurrentThread(), windows::Win32::System::Threading::THREAD_PRIORITY_HIGHEST);
        // its memory stays in RAM: after a big extraction fills the file cache, a trimmed dock had to read itself back from
        // a busy disk to come up (seconds). ~40 MB kept resident; above that Windows trims as usual.
        let _ = windows::Win32::System::Memory::SetProcessWorkingSetSizeEx(windows::Win32::System::Threading::GetCurrentProcess(), 40 << 20, 256 << 20,
            windows::Win32::System::Memory::QUOTA_LIMITS_HARDWS_MIN_ENABLE | windows::Win32::System::Memory::QUOTA_LIMITS_HARDWS_MAX_DISABLE);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let s = GetDpiForSystem() as f32 / 96.0;
        let inst = GetModuleHandleW(None)?;
        let class = w!("OmegaDock");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class, w!("Omega dock"), WS_POPUP, 0, 0, 1, 1, None, None, HINSTANCE::from(inst), None,
        )?;
        UI.store(hwnd.0 as isize, Ordering::Relaxed);
        let on = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(17), &on as *const _ as _, 4); // DWMWA_USE_HOSTBACKDROPBRUSH
        DOCK = Some(Dock::build(hwnd, s)?);
        let _ = OleInitialize(None); // drag and drop (the dispatcher queue already made this thread STA)
        let target: windows::Win32::System::Ole::IDropTarget = drop::Target(Box::new(Drops(hwnd))).into();
        if let Err(e) = RegisterDragDrop(hwnd, &target) { log(&format!("drop target: {e}")); }
        if let Some(d) = dock() {
            d.hide_zebar();
            d.start_agent();
            d.shelf_load();
            dock::taskbar_clickthrough(true);
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        // Idle: block on messages (0 CPU). In motion: drain messages, step the springs, draw, wait for the next composition
        // frame (DwmFlush = the display's refresh), until everything rests.
        let mut m = MSG::default();
        loop {
            if dock().is_some_and(|d| d.moving) {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT { return Ok(()); }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                if let Some(d) = dock() { if !d.tick() { d.settled(); } }
                if DwmFlush().is_err() { std::thread::sleep(std::time::Duration::from_millis(4)); } // composition off: pace by hand
            } else {
                if !GetMessageW(&mut m, None, 0, 0).as_bool() { return Ok(()); }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
