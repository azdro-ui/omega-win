//! What an app has pending, shown on its icon (a small coloured dot) and listed in a little capsule that rises out of
//! the dock when you rest on it (dock.rs, PanelKind::Pend), 2026-12-12:
//! - downloads in progress (blue): browsers write the file being downloaded as `<name>.crdownload` (Chrome, Edge,
//!   Brave, Opera, Vivaldi) or `<name>.part` (Firefox) in the Downloads folder; its growing size is the progress;
//! - notifications still in the Action Center (amber): Discord, Claude, WhatsApp, Teams... (badges.rs reads them);
//! - a window asking for attention (amber): the taskbar flash.
//!
//! shortcut: only the user's Downloads folder is watched (a browser set to save elsewhere isn't seen), and a download
//! untouched for 10 minutes counts as abandoned (a crash leaves its .crdownload behind); browsers keep no total size
//! anywhere readable, so the capsule shows what has arrived and how fast, not a percentage.
use crate::agent::{say, spawn, Msg};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub struct Dl {
    pub path: String,
    /// the file's own name, without the browser's suffix ("" for Chrome's "Unconfirmed 123" before it knows it)
    pub name: String,
    pub bytes: u64,
    /// .part: Firefox; else a Chromium browser
    pub firefox: bool,
}

/// `foo.zip.crdownload` -> ("foo.zip", false); `foo.zip.part` -> ("foo.zip", true); other files -> None
pub fn partial(file: &str) -> Option<(String, bool)> {
    let lower = file.to_lowercase();
    let (stem, firefox) = if lower.ends_with(".crdownload") { (&file[..file.len() - 11], false) }
        else if lower.ends_with(".partial") { (&file[..file.len() - 8], false) }
        else if lower.ends_with(".part") { (&file[..file.len() - 5], true) }
        else { return None };
    let name = if stem.starts_with("Unconfirmed ") || stem.starts_with("Não confirmado ") { String::new() } else { stem.to_owned() };
    Some((name, firefox))
}

fn downloads_dir() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

fn scan(dir: &PathBuf) -> Vec<Dl> {
    let fresh = SystemTime::now() - Duration::from_secs(600);
    let mut v: Vec<Dl> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let file = e.file_name().to_string_lossy().into_owned();
        let (name, firefox) = partial(&file)?;
        // the file's own size, not the listing's: for a file still open for writing the directory entry lags behind
        let m = std::fs::metadata(e.path()).ok()?;
        (m.modified().ok()? > fresh).then(|| Dl { path: e.path().to_string_lossy().into_owned(), name, bytes: m.len(), firefox })
    }).collect();
    v.sort_by(|a, b| a.path.cmp(&b.path));
    v
}

/// Woken by the folder; looks once a second only while something is coming down (its growing size makes no event). A
/// message only when something changed.
pub fn watch() {
    spawn("pendencias", || unsafe {
        use windows::Win32::Storage::FileSystem::{FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME};
        use windows::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
        let Some(dir) = downloads_dir() else { return };
        let h = FindFirstChangeNotificationW(&windows::core::HSTRING::from(dir.as_os_str()), false, FILE_NOTIFY_CHANGE_FILE_NAME).ok();
        let mut last: Option<Vec<Dl>> = None;
        loop {
            let now = scan(&dir);
            let busy = !now.is_empty();
            if last.as_ref() != Some(&now) { say(Msg::Downloads(now.clone())); last = Some(now); }
            match h {
                Some(h) if !busy => if WaitForSingleObject(h, 60_000) == WAIT_OBJECT_0 { let _ = FindNextChangeNotification(h); },
                _ => std::thread::sleep(Duration::from_secs(1)),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_partials() {
        assert_eq!(partial("setup.exe.crdownload"), Some(("setup.exe".into(), false)));
        assert_eq!(partial("Unconfirmed 812.crdownload"), Some((String::new(), false)));
        assert_eq!(partial("video.mp4.part"), Some(("video.mp4".into(), true)));
        assert_eq!(partial("foto.jpg"), None);
    }
}
