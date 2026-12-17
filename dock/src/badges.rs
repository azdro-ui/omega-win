//! Badges on the dock's icons (unread counts, "new message" dots): the ones apps set through Windows' badge notifications
//! (BadgeUpdateManager: WhatsApp, Teams, Outlook, Xbox and other Store apps). Windows keeps them in the user's notification
//! database (%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db, Notification rows of Type 'badge', keyed by the
//! app's AUMID = the dock's key for packaged apps). Read read-only through Windows' own SQLite (winsqlite3.dll, loaded at
//! run time: no new dependency, no C compiler); the folder's change notification triggers a re-read, nothing polls.
//! The same rows of Type 'toast' are the notifications still waiting in the Action Center (dismissed ones are deleted):
//! the dock lists the last day's per app when you rest on its icon (pendencias.rs).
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

/// a toast's lines: its `<text>` elements, entities decoded -> (title, the rest joined); None when it has no text
pub fn toast_text(payload: &str) -> Option<(String, String)> {
    let mut lines = vec![];
    for part in payload.split("<text").skip(1) {
        let Some(body) = part.split_once('>').map(|(_, b)| b) else { continue };
        let t = body.split("</text>").next().unwrap_or_default().replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
        if !t.trim().is_empty() { lines.push(t.trim().to_owned()); }
    }
    let mut it = lines.into_iter();
    Some((it.next()?, it.collect::<Vec<_>>().join(" · ")))
}
/// per app (lowercase AUMID): its toasts still in the Action Center from the last day, newest first, at most 6
pub type Toasts = HashMap<String, Vec<(String, String)>>;

fn db() -> PathBuf { PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Notifications") }

type Open = unsafe extern "system" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type Prepare = unsafe extern "system" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int;
type Step = unsafe extern "system" fn(*mut c_void) -> c_int;
type Text = unsafe extern "system" fn(*mut c_void, c_int) -> *const c_char;
type Busy = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;

/// AUMID (lowercase) -> badge text, and the toasts; None when the database can't be read
fn read() -> Option<(HashMap<String, String>, Toasts)> {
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
        let sql = c"select h.PrimaryId, n.Payload, n.Type, n.ArrivalTime from Notification n join NotificationHandler h on h.RecordId = n.HandlerId where n.Type in ('badge', 'toast') order by n.Id desc";
        // a day ago, as a FILETIME (ArrivalTime's unit)
        let day_ago = { let ft = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); (((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64) - 864_000_000_000 };
        let mut st = std::ptr::null_mut();
        let mut out = None;
        if prepare(h, sql.as_ptr(), -1, &mut st, std::ptr::null_mut()) == 0 {
            let (mut m, mut toasts) = (HashMap::new(), Toasts::new());
            let col = |i| { let p = text(st, i); if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() } };
            loop {
                match step(st) {
                    100 => { // SQLITE_ROW
                        if col(2) == "badge" { if let Some(b) = parse(&col(1)) { m.insert(col(0).to_lowercase(), b); } }
                        else if col(3).parse::<i64>().is_ok_and(|t| t > day_ago) {
                            let list = toasts.entry(col(0).to_lowercase()).or_default();
                            if list.len() < 6 { if let Some(t) = toast_text(&col(1)) { list.push(t); } }
                        }
                    }
                    101 => { out = Some((m, toasts)); break; } // SQLITE_DONE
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
        let (mut last, mut last_t): (Option<HashMap<String, String>>, Option<Toasts>) = (None, None);
        loop {
            if let Some((now, toasts)) = read() {
                if last.as_ref() != Some(&now) { say(Msg::Badges(now.clone())); last = Some(now); }
                if last_t.as_ref() != Some(&toasts) { say(Msg::Toasts(toasts.clone())); last_t = Some(toasts); }
            }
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
    fn toast_lines() {
        assert_eq!(toast_text(r#"<toast><visual><binding template="ToastGeneric"><text>Ana</text><text hint-maxLines="2">oi &amp; tchau</text><text>!</text></binding></visual></toast>"#),
            Some(("Ana".into(), "oi & tchau · !".into())));
        assert_eq!(toast_text("<toast><visual><binding/></visual></toast>"), None);
    }
    #[test]
    fn reads_this_machine() { assert!(read().is_some(), "winsqlite3 could not read the notification database"); }
}
