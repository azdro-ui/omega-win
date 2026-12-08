//! The bottom-edge "hot zone" that brings the dock back over maximized windows, now event-driven in the dock itself.
//! It used to come from the omega-battery agent polling the cursor every 80-120 ms: 0.47 % of a core with the mouse at rest
//! (measured 2026-12-04), the agent's main cost. A low-level mouse hook only runs while the mouse moves (zero at rest) and is
//! removed whenever a game or a full-screen app is in front, where the dock never reveals anyway: it never sits in a game's
//! mouse path. First piece of the agent moved into Rust (the agent gets "nohot" and stops polling).
use crate::agent::Msg;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// the bottom edge under the centred dock (±560 px from the centre), like the taskbar's auto-hide reveal (tray.js / agent)
/// the cursor pushed against the very bottom row of monitor `m` (2026-12-07: two rows revealed it on the way past)
pub fn in_hot_zone(x: i32, y: i32, m: &RECT) -> bool {
    y >= m.bottom - 1 && y < m.bottom && x >= m.left && x < m.right && (x - (m.left + m.right) / 2).abs() <= HALF.load(Ordering::Relaxed)
}
/// The monitors (handle, rect), refreshed on start and on display changes: the hook reads them on every mouse move.
static MONS: Mutex<Vec<(isize, RECT)>> = Mutex::new(Vec::new());
/// the monitor whose bottom edge was pushed last: the dock moves there (any monitor, 2026-12-08)
static HOT_MON: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
pub fn hot_monitor() -> isize { HOT_MON.load(Ordering::Relaxed) }
pub fn refresh_monitors() {
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<(isize, RECT)>)).push((h.0 as isize, *r)); }
        TRUE
    }
    let mut v: Vec<(isize, RECT)> = vec![];
    unsafe { let _ = EnumDisplayMonitors(HDC::default(), None, Some(each), LPARAM(&mut v as *mut _ as isize)); }
    *MONS.lock().unwrap_or_else(|e| e.into_inner()) = v;
}
/// the monitor whose bottom edge is under (x, y); a bottom edge with another monitor right below it is a crossing, not an edge
fn hot_at(x: i32, y: i32, mons: &[(isize, RECT)]) -> Option<isize> {
    let (h, r) = mons.iter().find(|(_, r)| in_hot_zone(x, y, r))?;
    (!mons.iter().any(|(_, o)| o.top == r.bottom && x >= o.left && x < o.right)).then_some(*h)
}
/// half the hot zone's width in px (560 by default; the customization panel's "/dock/hot_zone")
static HALF: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(560);
pub fn set_half_width(px: i32) { HALF.store(px.clamp(100, 1600), Ordering::Relaxed); }

static HOT: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
static SINK: Mutex<Option<(Sender<Msg>, fn())>> = Mutex::new(None);
const WM_ON: u32 = WM_APP + 1;
const WM_OFF: u32 = WM_APP + 2;

fn notify(hot: bool) {
    if let Some((tx, wake)) = SINK.lock().unwrap().as_ref() { let _ = tx.send(Msg::Hot(hot)); wake(); }
}
// kept minimal: Windows waits on this for every mouse move system-wide
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && w.0 as u32 == WM_MOUSEMOVE {
        let p = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) }.pt;
        let at = MONS.lock().ok().and_then(|m| hot_at(p.x, p.y, &m));
        if let Some(m) = at { HOT_MON.store(m, Ordering::Relaxed); }
        let hot = at.is_some();
        if HOT.swap(hot, Ordering::Relaxed) != hot { notify(hot); }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// starts the hook thread (hook off until `set_enabled(true)`); Msg::Hot goes to `tx`, then `wake` posts to the dock
pub fn start(tx: Sender<Msg>, wake: fn()) {
    *SINK.lock().unwrap() = Some((tx, wake));
    refresh_monitors();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);   // creates this thread's queue before anyone posts to it
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        let _ = ready_tx.send(());
        let mut hk: Option<HHOOK> = None;
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            match m.message {
                WM_ON if hk.is_none() => { hk = GetModuleHandleW(None).ok().and_then(|h| SetWindowsHookExW(WH_MOUSE_LL, Some(hook), HINSTANCE(h.0), 0).ok()); }
                WM_OFF => {
                    if let Some(h) = hk.take() { let _ = UnhookWindowsHookEx(h); }
                    if HOT.swap(false, Ordering::Relaxed) { notify(false); }
                }
                _ => {}
            }
        }
    });
    let _ = ready_rx.recv_timeout(std::time::Duration::from_secs(2));
}
/// off while a game or a full-screen app is in front (no hook in a game's mouse path), on otherwise
pub fn set_enabled(on: bool) {
    let t = THREAD.load(Ordering::SeqCst);
    if t != 0 { unsafe { let _ = PostThreadMessageW(t, if on { WM_ON } else { WM_OFF }, WPARAM(0), LPARAM(0)); } }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hot_zone_is_the_bottom_edge_under_the_dock() {
        use super::{hot_at, in_hot_zone};
        use windows::Win32::Foundation::RECT;
        let m = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(in_hot_zone(960, 1079, &m) && in_hot_zone(960 - 560, 1079, &m));
        assert!(!in_hot_zone(960, 1078, &m) && !in_hot_zone(960 - 561, 1079, &m) && !in_hot_zone(5, 1079, &m));
        // a second monitor to the right: its own bottom edge, centred on it
        let two = [(1, m), (2, RECT { left: 1920, top: 0, right: 3840, bottom: 1080 })];
        assert_eq!(hot_at(2880, 1079, &two), Some(2));
        assert_eq!(hot_at(960, 1079, &two), Some(1));
        // a monitor stacked below: the upper one's bottom row is a crossing
        let stacked = [(1, m), (2, RECT { left: 0, top: 1080, right: 1920, bottom: 2160 })];
        assert_eq!(hot_at(960, 1079, &stacked), None);
        assert_eq!(hot_at(960, 2159, &stacked), Some(2));
    }
}
