//! The bottom-edge "hot zone" that brings the dock back over maximized windows, now event-driven in the dock itself.
//! It used to come from the omega-battery agent polling the cursor every 80-120 ms: 0.47 % of a core with the mouse at rest
//! (measured 2026-12-04), the agent's main cost. A low-level mouse hook only runs while the mouse moves (zero at rest) and is
//! removed whenever a game is in front, where the dock never reveals anyway: it never sits in a game's mouse path. First
//! piece of the agent moved into Rust (the agent gets "nohot" and stops polling).
//! Windows silently drops a low-level hook that once misses its time limit (a busy machine), and nothing says so: the
//! edge then stayed dead until the dock restarted (2026-12-09). While on, a 1 s tick looks at the cursor itself: it re-arms
//! a hook that saw nothing while the cursor moved, and catches the edge by itself, never more than a second late.
use crate::agent::Msg;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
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
/// Once hot, the edge stays hot up to KEEP px above it: the cursor coming off the last row crosses the gap under the pill
/// before the dock's own window feels it, and losing "hot" there slid the dock away again (2026-12-09)
const KEEP: i32 = 24;
fn still_hot(x: i32, y: i32, mons: &[(isize, RECT)]) -> bool {
    mons.iter().any(|(_, m)| y >= m.bottom - KEEP && y < m.bottom && hot_at(x, m.bottom - 1, mons).is_some())
}
/// half the hot zone's width in px (560 by default; the customization panel's "/dock/hot_zone")
static HALF: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(560);
pub fn set_half_width(px: i32) { HALF.store(px.clamp(100, 1600), Ordering::Relaxed); }

static HOT: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
static SINK: Mutex<Option<(Sender<Msg>, fn())>> = Mutex::new(None);
const WM_ON: u32 = WM_APP + 1;
const WM_OFF: u32 = WM_APP + 2;

fn say(m: Msg) {
    if let Some((tx, wake)) = SINK.lock().unwrap_or_else(|e| e.into_inner()).as_ref() { let _ = tx.send(m); wake(); }
}
fn notify(hot: bool) { say(Msg::Hot(hot)); }

/// The dock's own area on screen (left, top, right, bottom; the dock sets it on every layout and panel change). The
/// cursor over it is "near": the dock stays up for the cursor itself, not only for its window's mouse messages, which
/// another window on top (the auto-hidden taskbar) takes away (2026-12-10).
static AREA: [AtomicI32; 4] = [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];
static NEAR: AtomicBool = AtomicBool::new(false);
pub fn set_area(l: i32, t: i32, r: i32, b: i32) { for (a, v) in AREA.iter().zip([l, t, r, b]) { a.store(v, Ordering::Relaxed); } }
fn in_area(x: i32, y: i32) -> bool {
    let [l, t, r, b] = AREA.each_ref().map(|a| a.load(Ordering::Relaxed));
    r > l && x >= l && x < r && y >= t && y < b
}
/// the cursor is at (x, y): hot on the edge itself, still hot just above it once hot
/// true when the edge just became hot
fn update(x: i32, y: i32) -> bool {
    let Ok(mons) = MONS.lock() else { return false };
    let at = hot_at(x, y, &mons);
    if let Some(m) = at { HOT_MON.store(m, Ordering::Relaxed); }
    let hot = at.is_some() || (HOT.load(Ordering::Relaxed) && still_hot(x, y, &mons));
    drop(mons);
    let was = HOT.swap(hot, Ordering::Relaxed);
    if was != hot { notify(hot); }
    let rose = !was && hot;
    let near = in_area(x, y);
    if NEAR.swap(near, Ordering::Relaxed) != near { say(Msg::Near(near)); }
    rose
}
/// mouse moves the hook saw since the last tick (0 while the cursor moved = the hook is gone)
static SEEN: AtomicU32 = AtomicU32::new(0);
/// how the edge was reached: by the hook, by the tick (the hook missed it), and how often the hook was re-armed
static BY_HOOK: AtomicU32 = AtomicU32::new(0);
static BY_TICK: AtomicU32 = AtomicU32::new(0);
static REARMED: AtomicU32 = AtomicU32::new(0);
pub fn stats() -> String { format!("hook {} tick {} rearmed {}", BY_HOOK.load(Ordering::Relaxed), BY_TICK.load(Ordering::Relaxed), REARMED.load(Ordering::Relaxed)) }
// kept minimal: Windows waits on this for every mouse move system-wide
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && w.0 as u32 == WM_MOUSEMOVE {
        let p = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) }.pt;
        SEEN.fetch_add(1, Ordering::Relaxed);
        if update(p.x, p.y) { BY_HOOK.fetch_add(1, Ordering::Relaxed); }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}
fn arm() -> Option<HHOOK> {
    unsafe { GetModuleHandleW(None).ok().and_then(|h| SetWindowsHookExW(WH_MOUSE_LL, Some(hook), HINSTANCE(h.0), 0).ok()) }
}

/// starts the hook thread (hook off until `set_enabled(true)`); Msg::Hot goes to `tx`, then `wake` posts to the dock
pub fn start(tx: Sender<Msg>, wake: fn()) {
    *SINK.lock().unwrap() = Some((tx, wake));
    refresh_monitors();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    crate::agent::spawn("edge", move || unsafe {
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);   // creates this thread's queue before anyone posts to it
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        // the hook runs on this thread: ahead of the busy work around it, it doesn't miss Windows' time limit
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let _ = ready_tx.send(());
        let (mut hk, mut tick, mut last): (Option<HHOOK>, usize, POINT) = (None, 0, POINT::default());
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            match m.message {
                WM_ON if hk.is_none() => {
                    hk = arm();
                    // a quarter second: a hook Windows dropped under load costs at most this much (it was 1 s)
                    if tick == 0 { tick = SetTimer(None, 0, 250, None); }
                }
                WM_OFF => {
                    if let Some(h) = hk.take() { let _ = UnhookWindowsHookEx(h); }
                    if tick != 0 { let _ = KillTimer(None, tick); tick = 0; }
                    if HOT.swap(false, Ordering::Relaxed) { notify(false); }
                    if NEAR.swap(false, Ordering::Relaxed) { say(Msg::Near(false)); }
                }
                WM_TIMER if tick != 0 => {
                    if hk.is_none() { hk = arm(); }
                    let mut p = POINT::default();
                    if GetCursorPos(&mut p).is_err() { continue; }
                    let moved = (p.x, p.y) != (last.x, last.y);
                    if SEEN.swap(0, Ordering::Relaxed) == 0 && moved {
                        // (a cursor moved by a program, not the mouse, also lands here: re-arming costs nothing)
                        if let Some(h) = hk.take() { let _ = UnhookWindowsHookEx(h); }
                        hk = arm();
                        REARMED.fetch_add(1, Ordering::Relaxed);
                        crate::log("edge: the mouse hook saw nothing while the cursor moved: re-armed");
                    }
                    last = p;
                    if update(p.x, p.y) { BY_TICK.fetch_add(1, Ordering::Relaxed); }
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
    #[test]
    fn once_hot_it_stays_hot_just_above_the_edge() {
        use super::{still_hot, KEEP};
        use windows::Win32::Foundation::RECT;
        let one = [(1, RECT { left: 0, top: 0, right: 1920, bottom: 1080 })];
        assert!(still_hot(960, 1079, &one) && still_hot(960, 1080 - KEEP, &one));
        assert!(!still_hot(960, 1079 - KEEP, &one) && !still_hot(5, 1075, &one));
        // above a monitor stacked below, the upper one's bottom is a crossing: nothing to stay hot for
        let stacked = [(1, one[0].1), (2, RECT { left: 0, top: 1080, right: 1920, bottom: 2160 })];
        assert!(!still_hot(960, 1075, &stacked) && still_hot(960, 2150, &stacked));
    }
}
