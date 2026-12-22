//! %USERPROFILE%\.omega\settings.json: the choices made in the dock's Ajustes (dock/src/ajustes.rs, through omega-ram's /api/prefs,
//! served and written only by omega-ram). Every program reads it here with its own default for anything missing, and
//! re-reads it when the file changes (one stat at most every 2 s, none once a watcher calls `watched`). The same file lives in ram/core, gpu/core and dock.
#![allow(dead_code)] // each program uses its own part
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

pub fn path() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\settings.json") }

struct Cache { checked: Instant, mtime: Option<SystemTime>, v: Arc<Value> }
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// the current settings (Null when there is no file: everything at its default)
pub fn get() -> Arc<Value> {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    // watched (agent::watch_settings reloads on every change): no look at the disk here, which is often the UI thread; a
    // saturated disk (a big extraction) made that look take seconds, and the dock froze with it (2026-12-18)
    if let Some(cc) = c.as_ref() { if WATCHED.load(Ordering::Relaxed) || cc.checked.elapsed().as_millis() < 2000 { return cc.v.clone(); } }
    let mtime = std::fs::metadata(path()).and_then(|m| m.modified()).ok();
    if let Some(cc) = c.as_mut() { if cc.mtime == mtime { cc.checked = Instant::now(); return cc.v.clone(); } }
    let v = Arc::new(std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()).unwrap_or(Value::Null));
    *c = Some(Cache { checked: Instant::now(), mtime, v: v.clone() });
    v
}
/// forget the cache (the panel just wrote the file)
/// the settings folder is watched from now on: `get` trusts its cache until `reload`
pub fn watched() { WATCHED.store(true, Ordering::Relaxed); }
static WATCHED: AtomicBool = AtomicBool::new(false);
pub fn reload() { *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None; }

pub fn flag(p: &str, d: bool) -> bool { get().pointer(p).and_then(Value::as_bool).unwrap_or(d) }
pub fn num(p: &str, d: f64) -> f64 { get().pointer(p).and_then(Value::as_f64).unwrap_or(d) }
pub fn list(p: &str) -> Vec<String> { list_in(&get(), p) }
pub fn list_in(v: &Value, p: &str) -> Vec<String> {
    v.pointer(p).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
}
/// `name` (a process name, any case) is in the list at `p`
pub fn listed(p: &str, name: &str) -> bool { let n = name.to_lowercase(); list(p).iter().any(|x| *x == n) }

/// A game: a program in the built-in store folders (minus launchers), or in a folder / with a name added in the panel,
/// unless marked "not a game" there. Folders are stored without the drive (\jogos\), so they match both C:\ and
/// \device\harddiskvolumeN\ paths.
pub fn is_game(path: &str, builtin: &[&str], launchers: &[&str]) -> bool { is_game_in(&get(), path, builtin, launchers) }
pub fn is_game_in(v: &Value, path: &str, builtin: &[&str], launchers: &[&str]) -> bool {
    if path.is_empty() { return false; }
    let p = path.to_lowercase();
    let stem = std::path::Path::new(&p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if list_in(v, "/games/not_games").contains(&stem) { return false; }
    if list_in(v, "/games/exes").contains(&stem) || list_in(v, "/games/folders").iter().any(|f| p.contains(f.as_str())) { return true; }
    builtin.iter().any(|d| p.contains(d)) && !launchers.iter().any(|l| p.contains(l))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn games_from_the_panel_and_built_in() {
        let v: Value = serde_json::from_str(r#"{"games":{"folders":["\\jogos\\"],"exes":["minecraft"],"not_games":["wallpaper32"]}}"#).unwrap();
        let (b, l) = (&[r"\steamapps\common\"][..], &[r"\riot client\"][..]);
        assert!(is_game_in(&v, r"\device\harddiskvolume4\jogos\hollow\hollow.exe", b, l), "a folder added in the panel, any drive");
        assert!(is_game_in(&v, r"c:\x\minecraft.exe", b, l), "a program added by name");
        assert!(is_game_in(&v, r"c:\steam\steamapps\common\a\a.exe", b, l), "built-in store folder");
        assert!(!is_game_in(&v, r"c:\steam\steamapps\common\we\wallpaper32.exe", b, l), "marked as not a game");
        assert!(!is_game_in(&Value::Null, r"c:\x\minecraft.exe", b, l) && !is_game_in(&v, "", b, l));
        assert_eq!(list_in(&v, "/games/exes"), vec!["minecraft".to_string()]);
    }
}
