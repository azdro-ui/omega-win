//! Badges on the dock's icons (unread counts, "new message" dots): the ones apps set through Windows' badge notifications
//! (BadgeUpdateManager: WhatsApp, Teams, Outlook, Xbox and other Store apps). Windows keeps them in the user's notification
//! database (%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db, Notification rows of Type 'badge', keyed by the
//! app's AUMID = the dock's key for packaged apps). Read read-only through Windows' own SQLite (winsqlite3.dll, loaded at
//! run time: no new dependency, no C compiler); the folder's change notification triggers a re-read, nothing polls.
//! shortcut: desktop apps' overlay icons (ITaskbarList3::SetOverlayIcon: Discord, Telegram desktop) go to Explorer's taskbar
//! window only and are not read; doing that means taking over the taskbar's "TaskbandHWND", which also moves thumbnail toolbars.
use crate::agent::{say, spawn, Msg};
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::time::Duration;

/// `<badge value="3"/>` -> "3"; > 99 -> "99+"; a glyph (newMessage, alert, busy...) -> "" (a dot); 0 / none -> no badge
pub fn parse(payload: &str) -> Option<String> {
    let v = payload.split("value=\"").nth(1)?.split('"').next()?.trim();
    match v.parse::<u32>() {
        Ok(0) => None,
        Ok(n) if n > 99 => Some("99+".into()),
        Ok(n) => Some(n.to_string()),
        Err(_) if v.is_empty() || v.eq_ignore_ascii_case("none") => None,
        Err(_) => Some(String::new()),
    }
}

fn db() -> PathBuf { PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Notifications") }

type Open = unsafe extern "system" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type Prepare = unsafe extern "system" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int;
type Step = unsafe extern "system" fn(*mut c_void) -> c_int;
type Text = unsafe extern "system" fn(*mut c_void, c_int) -> *const c_char;
type Busy = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;

/// AUMID (lowercase) -> badge text, or None when the database can't be read
fn read() -> Option<HashMap<String, String>> {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let lib = LoadLibraryW(w!("winsqlite3.dll")).ok()?;
        let f = |n| GetProcAddress(lib, n);
        let open: Open = std::mem::transmute(f(s!("sqlite3_open_v2"))?);
        let prepare: Prepare = std::mem::transmute(f(s!("sqlite3_prepare_v2"))?);
        let step: Step = std::mem::transmute(f(s!("sqlite3_step"))?);
        let text: Text = std::mem::transmute(f(s!("sqlite3_column_text"))?);
        let finalize: Step = std::mem::transmute(f(s!("sqlite3_finalize"))?);
        let close: Step = std::mem::transmute(f(s!("sqlite3_close"))?);
        let busy: Busy = std::mem::transmute(f(s!("sqlite3_busy_timeout"))?);
        let path = CString::new(db().join("wpndatabase.db").to_string_lossy().as_bytes()).ok()?;
        let mut h = std::ptr::null_mut();
        if open(path.as_ptr(), &mut h, 0x1, std::ptr::null()) != 0 { if !h.is_null() { close(h); } return None; } // SQLITE_OPEN_READONLY
        busy(h, 250); // the notification service writing at that instant: wait a little rather than fail
        let sql = c"select h.PrimaryId, n.Payload from Notification n join NotificationHandler h on h.RecordId = n.HandlerId where n.Type = 'badge'";
        let mut st = std::ptr::null_mut();
        let mut out = None;
        if prepare(h, sql.as_ptr(), -1, &mut st, std::ptr::null_mut()) == 0 {
            let mut m = HashMap::new();
            let col = |i| { let p = text(st, i); if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() } };
            loop {
                match step(st) {
                    100 => { if let Some(b) = parse(&col(1)) { m.insert(col(0).to_lowercase(), b); } } // SQLITE_ROW
                    101 => { out = Some(m); break; } // SQLITE_DONE
                    _ => break,
                }
            }
            finalize(st);
        }
        close(h);
        out
    }
}

/// change notifications on the folder (the database's WAL is written on every badge/toast); 60 s timeout as a safety net
pub fn watch() {
    spawn("badges", || unsafe {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::Storage::FileSystem::*;
        use windows::Win32::System::Threading::WaitForSingleObject;
        let h = FindFirstChangeNotificationW(&HSTRING::from(db().to_string_lossy().as_ref()), false, FILE_NOTIFY_CHANGE_LAST_WRITE);
        let mut last: Option<HashMap<String, String>> = None;
        loop {
            if let Some(now) = read() { if last.as_ref() != Some(&now) { say(Msg::Badges(now.clone())); last = Some(now); } }
            match &h {
                Ok(h) => {
                    if WaitForSingleObject(*h, 60_000) == WAIT_OBJECT_0 {
                        std::thread::sleep(Duration::from_millis(300)); // a write comes as a burst (db, wal, shm)
                        if FindNextChangeNotification(*h).is_err() { std::thread::sleep(Duration::from_secs(5)); }
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_secs(30)),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn badge_values() {
        assert_eq!(parse(r#"<badge value="12"/>"#), Some("12".into()));
        assert_eq!(parse(r#"<badge value="150"/>"#), Some("99+".into()));
        assert_eq!(parse(r#"<badge value="0"/>"#), None);
        assert_eq!(parse(r#"<badge value="none"/>"#), None);
        assert_eq!(parse(r#"<badge value="newMessage"/>"#), Some(String::new()));
        assert_eq!(parse("lixo"), None);
    }
    #[test]
    fn reads_this_machine() { assert!(read().is_some(), "winsqlite3 could not read the notification database"); }
}
