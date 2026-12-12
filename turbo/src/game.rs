//! The game the Turbo is working on: which program it is, what the panel says about it (on, off, upscaling), and what
//! the Turbo learnt about it last time (~/.omega/turbo/games.json), so the next session starts ready instead of
//! spending a few seconds learning the mouse again.
use crate::calib::Fit;
use serde_json::{json, Value};
use std::path::PathBuf;
use windows::{core::*, Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*}};

pub fn omega() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".omega") }
fn games_file() -> PathBuf { omega().join(r"turbo\games.json") }

/// Games with a kernel anti-cheat: the Turbo starts there only when the person allows it in the panel (it injects
/// nothing and only reads the screen and the mouse, but no anti-cheat maker has said it is fine).
pub const ANTICHEAT: &[&str] = &["valorant-win64-shipping", "fortniteclient-win64-shipping", "r5apex", "r5apex_dx12", "cs2", "tslgame",
    "rainbowsix", "rainbowsix_be", "overwatch", "destiny2", "cod", "marvel-win64-shipping", "deltaforceclient-win64-shipping", "leagueoflegends"];

/// the panel's settings (~/.omega/settings.json); missing file or key = the default
pub fn settings() -> Value {
    std::fs::read_to_string(omega().join("settings.json")).ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()).unwrap_or(json!({}))
}
pub fn flag(v: &Value, ptr: &str, default: bool) -> bool { v.pointer(ptr).and_then(Value::as_bool).unwrap_or(default) }
fn listed(v: &Value, ptr: &str, name: &str) -> bool {
    v.pointer(ptr).and_then(Value::as_array).is_some_and(|a| a.iter().any(|x| x.as_str() == Some(name)))
}
/// why the Turbo must not run for this game, if it must not
pub fn refused(v: &Value, key: &str) -> Option<&'static str> {
    if !flag(v, "/turbo/enabled", true) { return Some("o Omega Turbo está desligado no painel"); }
    if listed(v, "/turbo/off", key) { return Some("este jogo está em \"Jogos sem o Turbo\" no painel"); }
    if ANTICHEAT.contains(&key) && !listed(v, "/turbo/allow", key) { return Some("jogo com anti-cheat: libere-o no painel para usar o Turbo"); }
    None
}

/// the program behind a window, as the panel names programs: the file name without ".exe", lower case
pub fn exe_key(h: HWND) -> String {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if !ok { return String::new(); }
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        path.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").trim_end_matches(".EXE").to_lowercase()
    }
}

/// What the Turbo learnt about a game, in units that survive a change of resolution: scales per pixel of width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Learnt { pub lag: i64, pub kx: f64, pub ky: f64, pub focal: Option<f64> }
impl Learnt {
    pub fn from(f: &Fit, focal: Option<f64>, width: i32) -> Learnt {
        let w = width.max(1) as f64;
        Learnt { lag: f.lag, kx: f.kx / w, ky: f.ky / w, focal: focal.map(|x| x / w) }
    }
    /// as a fit for a picture `width` px wide (r = 1: it is checked against the live picture before it is trusted)
    pub fn fit(&self, width: i32) -> (Fit, Option<f64>) {
        let w = width.max(1) as f64;
        (Fit { lag: self.lag, kx: self.kx * w, ky: self.ky * w, r: 1.0 }, self.focal.map(|x| x * w))
    }
}
fn parse(v: &Value) -> Option<Learnt> {
    Some(Learnt { lag: v["lag"].as_i64()?, kx: v["kx"].as_f64()?, ky: v["ky"].as_f64()?, focal: v["focal"].as_f64() })
}
pub fn recall(key: &str) -> Option<Learnt> {
    let t = std::fs::read_to_string(games_file()).ok()?;
    parse(serde_json::from_str::<Value>(&t).ok()?.get(key)?)
}
pub fn remember(key: &str, l: &Learnt) {
    if key.is_empty() { return; }
    let f = games_file();
    let mut all: Value = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or(json!({}));
    all[key] = json!({ "lag": l.lag, "kx": l.kx, "ky": l.ky, "focal": l.focal });
    let _ = std::fs::create_dir_all(f.parent().unwrap_or(&f));
    let tmp = f.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_string_pretty(&all).unwrap_or_default()).is_ok() { let _ = std::fs::rename(&tmp, &f); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn learnt_survives_a_change_of_resolution() {
        let f = Fit { lag: 41_000, kx: -0.25, ky: -0.24, r: 0.99 };
        let l = Learnt::from(&f, Some(480.0), 960);
        let (g, focal) = l.fit(1920);
        assert_eq!(g.lag, 41_000);
        assert!((g.kx + 0.5).abs() < 1e-9 && (g.ky + 0.48).abs() < 1e-9, "twice the width, twice the pixels per count");
        assert_eq!(focal, Some(960.0));
        assert_eq!(parse(&json!({ "lag": 41_000, "kx": l.kx, "ky": l.ky, "focal": l.focal })), Some(l));
    }
    #[test]
    fn the_panel_decides_where_it_runs() {
        let v = json!({ "turbo": { "off": ["eldenring"], "allow": ["cs2"] } });
        assert!(refused(&v, "rocketleague").is_none());
        assert!(refused(&v, "eldenring").is_some(), "switched off for this game");
        assert!(refused(&v, "valorant-win64-shipping").is_some(), "anti-cheat, not allowed");
        assert!(refused(&v, "cs2").is_none(), "anti-cheat, allowed by the person");
        assert!(refused(&json!({ "turbo": { "enabled": false } }), "rocketleague").is_some());
    }
}
