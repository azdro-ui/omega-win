//! What apps put on their taskbar button (ITaskbarList3: progress, its state, the overlay icon), for the dock's icons.
//! The shell sends those calls to the window named by the "TaskbandHWND" property of the first Shell_TrayWnd: while the
//! dock runs that is its own tray spy (systray/), which had no such property, so every call failed for every app (2026-12-22).
//! This window takes them, hands each one on to Explorer's own taskband (thumbnail buttons keep working) and tells the
//! dock. The property sits on the dock's window only: with the dock gone, apps reach Explorer again by themselves.
//! Undocumented messages, checked on Windows build 26300: an update that moves them leaves the icons plain, nothing else.
//! shortcut: what an app showed before the dock started comes at its next change, ask for it again if that is ever missed.
use crate::agent::{say, Msg};
use crate::systray::Util;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

// wparam: the app's window
const VALUE: u32 = WM_USER + 64; // lparam: 0..=0xFFFE
const STATE: u32 = WM_USER + 65; // lparam: TBPFLAG
const OVERLAY: u32 = WM_USER + 79; // lparam: an HICON that lives only during the call, 0 = none

/// in the order that wins when an app has several windows (as on the taskbar)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum State { #[default] Off, Busy, Normal, Paused, Error }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Progress { pub state: State, pub pct: u8 }

/// A window's progress after one message.
fn next(p: Progress, msg: u32, l: isize) -> Progress {
    if msg == STATE {
        return match l {
            1 => Progress { state: State::Busy, ..p },
            2 => Progress { state: State::Normal, ..p },
            4 => Progress { state: State::Error, ..p },
            8 => Progress { state: State::Paused, ..p },
            _ => Progress::default(),
        };
    }
    // a value alone starts the bar; a 0 after "no progress" is an app tidying up
    let state = match p.state { State::Off if l == 0 => State::Off, State::Off | State::Busy => State::Normal, s => s };
    Progress { state, pct: ((l.clamp(0, 0xFFFE) * 100 + 0x7FFF) / 0xFFFE) as u8 }
}

static SPY: AtomicIsize = AtomicIsize::new(0);
thread_local! { static TASKS: RefCell<HashMap<isize, Progress>> = RefCell::new(HashMap::new()); }

/// Makes the dock's Shell_TrayWnd the place apps send those calls to. On the tray spy's thread, before it asks apps to
/// show themselves again.
pub fn attach(spy: isize) {
    SPY.store(spy, Relaxed);
    let h = match Util::create_message_window("OmegaTaskband", Some(proc)) { Ok(h) => HWND(h as _), Err(e) => { crate::log(&format!("taskband: {e}")); return; } };
    unsafe {
        // sandboxed (low integrity) apps reach Explorer's: they reach this one too
        for m in WM_USER + 50..=WM_USER + 90 { let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None); }
        if let Err(e) = SetPropW(HWND(spy as _), w!("TaskbandHWND"), HANDLE(h.0)) { crate::log(&format!("taskband: {e}")); }
    }
}

/// Explorer's own, looked up each time (it changes when Explorer restarts)
fn explorer() -> Option<HWND> {
    let tray = Util::find_tray_window(SPY.load(Relaxed))?;
    let h = unsafe { GetPropW(HWND(tray as _), w!("TaskbandHWND")) };
    (!h.is_invalid()).then_some(HWND(h.0))
}

extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if !(WM_USER..WM_APP).contains(&msg) { return unsafe { DefWindowProcW(hwnd, msg, wp, lp) }; }
    let win = wp.0 as isize;
    match msg {
        // apps may send hundreds a second: the dock hears only of a new percent
        VALUE | STATE => {
            let changed = TASKS.with(|t| {
                let mut t = t.borrow_mut();
                let old = t.get(&win).copied().unwrap_or_default();
                let new = next(old, msg, lp.0);
                if old == new { return None; }
                t.retain(|h, _| unsafe { IsWindow(HWND(*h as _)) }.as_bool());
                if new.state == State::Off { t.remove(&win); } else { t.insert(win, new); }
                Some(new)
            });
            if let Some(now) = changed { say(Msg::Progress { win: win as i64, now }); }
        }
        OVERLAY => {
            let icon = if lp.0 == 0 { None } else { Util::icon_to_image(lp.0).ok() };
            say(Msg::Overlay { win: win as i64, icon: icon.map(|i| (i.w, i.h, crate::tray::premultiplied_bgra(&i.rgba))) });
        }
        _ => {}
    }
    let Some(real) = explorer() else { return LRESULT(0) };
    unsafe {
        // on to Explorer the way it came: an answer for who waits for one
        if !InSendMessage().as_bool() { let _ = PostMessageW(real, msg, wp, lp); return LRESULT(0); }
        let mut r = 0;
        SendMessageTimeoutW(real, msg, wp, lp, SMTO_ABORTIFHUNG, 2000, Some(&mut r));
        LRESULT(r as isize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_follows_the_apps_messages() {
        let run = |ms: &[(u32, isize)]| ms.iter().fold(Progress::default(), |p, &(m, l)| next(p, m, l));
        let p = |state, pct| Progress { state, pct };
        // the values seen on 2026-12-22 for 0, 25, 50 and 100 of 100
        assert_eq!(run(&[(STATE, 2), (VALUE, 0)]), p(State::Normal, 0));
        assert_eq!(run(&[(VALUE, 0x4000)]), p(State::Normal, 25));
        assert_eq!(run(&[(VALUE, 0x7FFF)]), p(State::Normal, 50));
        assert_eq!(run(&[(VALUE, 0xFFFE)]), p(State::Normal, 100));
        assert_eq!(run(&[(VALUE, 70 * 0xFFFC / 100 + 1)]), p(State::Normal, 70));
        // a value ends the marquee, keeps paused and error; "no progress" clears, and a 0 after it doesn't bring it back
        assert_eq!(run(&[(STATE, 1), (VALUE, 0x4000)]), p(State::Normal, 25));
        assert_eq!(run(&[(VALUE, 0x4000), (STATE, 8), (VALUE, 0x7FFF)]), p(State::Paused, 50));
        assert_eq!(run(&[(VALUE, 0x4000), (STATE, 4)]), p(State::Error, 25));
        assert_eq!(run(&[(VALUE, 0x4000), (STATE, 0), (VALUE, 0)]), Progress::default());
        // several windows: an error shows before a plain bar, a bar before the marquee
        assert_eq!([p(State::Normal, 90), p(State::Error, 10), p(State::Busy, 0)].into_iter().max(), Some(p(State::Error, 10)));
    }
}
