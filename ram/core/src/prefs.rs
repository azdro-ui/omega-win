//! The settings' back end: the dock's Ajustes (dock/src/ajustes.rs; until 2026-12-11 a web page, settings.html) read and
//! write through /api/prefs, /api/policy, /api/gpu, /api/habits and /api/action with this run's token (/api/token).
//! Every choice has a key, a type, a default and limits here; whatever the page sends is checked against this list before
//! anything is written (the page is a door into the system: unknown keys, wrong types, out-of-range numbers and odd names
//! are dropped). Where a choice already had its own file it stays there, so nothing is kept twice:
//!   settings.json (new choices) · ram\policies.txt (P1..P7) · gpu\rules.txt (GPU rules) · habits.txt (audio habits)
use crate::settings;
use crate::util::*;
use serde_json::{json, Map, Value};
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub enum T { Bool(bool), Int(i64, i64, i64), Names, Folders, Aliases }

/// (key, type): defaults and limits; the page shows exactly these
pub const SCHEMA: &[(&str, T)] = &[
    // dock: what it shows
    ("/dock/show_trash", T::Bool(true)), ("/dock/show_media", T::Bool(true)), ("/dock/show_tray", T::Bool(true)),
    ("/dock/show_net", T::Bool(true)), ("/dock/show_volume", T::Bool(true)), ("/dock/show_brightness", T::Bool(true)),
    ("/dock/show_drives", T::Bool(true)), ("/dock/show_capture", T::Bool(true)), ("/dock/show_clock", T::Bool(true)),
    ("/dock/show_batteries", T::Bool(true)), ("/dock/show_claude", T::Bool(true)), ("/dock/show_desktop", T::Bool(true)), ("/dock/show_notes", T::Bool(false)), ("/dock/show_shelf", T::Bool(true)),
    ("/dock/badges", T::Bool(true)),
    // dock: behaviour
    ("/dock/magnify", T::Int(26, 0, 60)), ("/dock/autohide", T::Bool(true)), ("/dock/hot_zone", T::Int(560, 100, 1600)),
    ("/dock/previews", T::Bool(true)), ("/dock/preview_ms", T::Int(550, 150, 2000)), ("/dock/win_numbers", T::Bool(true)), ("/dock/win_start", T::Bool(true)), ("/dock/pendencias", T::Bool(true)),
    ("/dock/omega_pill", T::Bool(true)),
    // batteries
    ("/dock/battery_slots", T::Int(3, 1, 6)), ("/dock/low_battery", T::Int(20, 5, 50)), ("/dock/aliases", T::Aliases),
    // games and performance mode
    ("/games/folders", T::Folders), ("/games/exes", T::Names), ("/games/not_games", T::Names),
    ("/games/perf_mode", T::Bool(true)), ("/games/perf_animations", T::Bool(true)), ("/games/perf_transparency", T::Bool(true)),
    // Omega Turbo (turbo/): frames made by the Omega between the game's own, the camera turned by the mouse
    ("/turbo/enabled", T::Bool(true)), ("/turbo/upscale", T::Bool(false)), ("/turbo/off", T::Names), ("/turbo/allow", T::Names),
    // memory engine
    ("/ram/protected", T::Names), ("/ram/freeze_add", T::Names), ("/ram/freeze_remove", T::Names),
    ("/ram/p1_idle_min", T::Int(15, 5, 240)), ("/ram/p6_idle_min", T::Int(10, 3, 240)), ("/ram/p7_pct", T::Int(30, 10, 80)),
    ("/ram/p7_min_mb", T::Int(64, 32, 1024)), ("/ram/console_delay_s", T::Int(10, 3, 120)),
    // audio and notifications
    ("/audio/habits", T::Bool(true)), ("/notify/engine_alerts", T::Bool(true)), ("/notify/low_battery", T::Bool(true)),
    // updates (updater.rs)
    ("/updates/auto", T::Bool(true)), ("/notify/updates", T::Bool(true)),
];
pub const GPU_RULES: &[&str] = &["gamebar-presence", "vrr-sync"];

/// a process name as Windows shows it, without ".exe": letters, digits, space . _ - (no paths, no wildcards)
pub fn clean_name(s: &str) -> Option<String> {
    let mut n = s.trim().to_lowercase();
    if n.ends_with(".exe") { n.truncate(n.len() - 4); }
    let ok = !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c));
    ok.then_some(n)
}
/// a folder, stored without its drive and between backslashes (\jogos\), so it matches C:\ and \device\... paths alike
pub fn clean_folder(s: &str) -> Option<String> {
    let mut f = s.trim().replace('/', "\\").to_lowercase();
    if f.len() >= 2 && f.as_bytes()[1] == b':' { f = f[2..].to_string(); }
    let f = format!("\\{}\\", f.trim_matches('\\'));
    let ok = f.len() > 3 && f.len() <= 200 && !f.contains("..") && f.chars().all(|c| !"*?\"<>|:".contains(c) && !c.is_control());
    ok.then_some(f)
}
fn clean_text(s: &str, max: usize) -> String { s.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(max).collect() }

/// keeps only known keys with values of the right type and range; lists deduplicated and capped
pub fn sanitize(values: &Value) -> Value {
    let mut out = Value::Object(Map::new());
    for (key, t) in SCHEMA {
        let Some(v) = values.get(*key) else { continue };
        let clean = match t {
            T::Bool(_) => v.as_bool().map(Value::Bool),
            T::Int(_, lo, hi) => v.as_f64().map(|x| json!((x.round() as i64).clamp(*lo, *hi))),
            T::Names | T::Folders => v.as_array().map(|a| {
                let mut seen: Vec<String> = vec![];
                for s in a.iter().filter_map(Value::as_str) {
                    let c = if matches!(t, T::Names) { clean_name(s) } else { clean_folder(s) };
                    if let Some(c) = c { if !seen.contains(&c) && seen.len() < 200 { seen.push(c); } }
                }
                json!(seen)
            }),
            T::Aliases => v.as_object().map(|m| {
                let mut o = Map::new();
                for (id, name) in m.iter().take(50) {
                    let (id, name) = (clean_text(id, 120), clean_text(name.as_str().unwrap_or(""), 40));
                    if !id.is_empty() && !name.is_empty() { o.insert(id, json!(name)); }
                }
                Value::Object(o)
            }),
        };
        if let Some(c) = clean { set_ptr(&mut out, key, c); }
    }
    out
}
fn set_ptr(root: &mut Value, ptr: &str, v: Value) {
    let parts: Vec<&str> = ptr.trim_start_matches('/').split('/').collect();
    let mut cur = root;
    for (i, p) in parts.iter().enumerate() {
        let Value::Object(m) = cur else { return };
        if i == parts.len() - 1 { m.insert((*p).to_string(), v); return; }
        cur = m.entry((*p).to_string()).or_insert_with(|| Value::Object(Map::new()));
    }
}
/// every key's current value (the saved one, or its default), flat
fn values(saved: &Value) -> Value {
    let mut m = Map::new();
    for (key, t) in SCHEMA {
        let v = saved.pointer(key).cloned().unwrap_or(match t {
            T::Bool(d) => json!(d), T::Int(d, ..) => json!(d), T::Names | T::Folders => json!([]), T::Aliases => json!({}),
        });
        m.insert((*key).to_string(), v);
    }
    Value::Object(m)
}
fn limits() -> Value {
    let mut m = Map::new();
    for (key, t) in SCHEMA { if let T::Int(d, lo, hi) = t { m.insert((*key).to_string(), json!([lo, hi, d])); } }
    Value::Object(m)
}

fn omega() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".omega") }
fn gpu_rules_file() -> PathBuf { omega().join(r"gpu\rules.txt") }
fn habits_file() -> PathBuf { omega().join("habits.txt") }
fn gpu_rule_on(r: &str) -> bool {
    std::fs::read_to_string(gpu_rules_file()).unwrap_or_default().lines().rev().find_map(|l| l.strip_prefix(&format!("{r}="))).map(|v| v.trim() != "off").unwrap_or(true)
}

/// GET /api/prefs: everything the page shows
pub fn get_json() -> String {
    let saved = settings::get();
    let pol: Map<String, Value> = crate::SWITCHABLE.iter().map(|p| (p.to_string(), json!(policy_on(p)))).collect();
    let gpu: Map<String, Value> = GPU_RULES.iter().map(|r| (r.to_string(), json!(gpu_rule_on(r)))).collect();
    let habits: Vec<Value> = std::fs::read_to_string(habits_file()).unwrap_or_default().lines()
        .filter_map(|l| { let a: Vec<&str> = l.split('|').collect(); (a.len() == 3).then(|| json!([a[0], a[1], a[2].trim().parse::<i64>().unwrap_or(0)])) }).collect();
    let dock: Value = std::fs::read_to_string(omega().join("dock-devices.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    let builtins = json!({
        "protected": crate::procs::NEVER_TRIM, "untouchable": crate::procs::UNTOUCHABLE, "freezable": crate::console::FREEZABLE,
        "game_dirs": crate::procs::GAME_DIRS, "launcher_dirs": crate::procs::LAUNCHER_DIRS,
    });
    json!({ "values": values(&saved), "limits": limits(), "policies": pol, "gpu": gpu, "habits": habits, "dock": dock, "builtins": builtins }).to_string()
}

/// POST /api/prefs {"values": {key: value}}: checked, then written whole (an absent key returns to its default)
pub fn save(body: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return false };
    let clean = sanitize(v.get("values").unwrap_or(&Value::Null));
    let tmp = settings::path().with_extension("json.tmp");
    let ok = std::fs::write(&tmp, serde_json::to_string_pretty(&clean).unwrap_or_default()).is_ok() && std::fs::rename(&tmp, settings::path()).is_ok();
    settings::reload();
    if ok { log("painel de personalização: preferências salvas"); }
    ok
}
/// POST /api/gpu?r=&on=
pub fn set_gpu_rule(r: &str, on: bool) -> bool {
    if !GPU_RULES.contains(&r) { return false; }
    let f = gpu_rules_file();
    let mut lines: Vec<String> = std::fs::read_to_string(&f).unwrap_or_default().lines().filter(|l| !l.starts_with(&format!("{r}="))).map(String::from).collect();
    lines.push(format!("{r}={}", if on { "on" } else { "off" }));
    let _ = std::fs::create_dir_all(f.parent().unwrap_or(&omega()));
    std::fs::write(&f, lines.join("\r\n") + "\r\n").is_ok()
}
/// POST /api/habits [[app, device, count], ...]: the audio habits the user kept (the dock re-reads the file when it changes)
pub fn set_habits(body: &str) -> bool {
    let Ok(Value::Array(a)) = serde_json::from_str::<Value>(body) else { return false };
    let mut out = String::new();
    for h in a.iter().take(500) {
        let (Some(app), Some(dev), Some(n)) = (h.get(0).and_then(Value::as_str).and_then(clean_name), h.get(1).and_then(Value::as_str), h.get(2).and_then(Value::as_i64)) else { continue };
        let dev = clean_text(dev, 120);
        if dev.contains('|') || dev.is_empty() || n <= 0 { continue; }
        out.push_str(&format!("{app}|{dev}|{}\r\n", n.min(1000)));
    }
    std::fs::write(habits_file(), out).is_ok()
}
/// POST /api/action?a=thaw|demo|defaults|uninstall|update
pub fn action(a: &str) -> bool {
    match a {
        "thaw" => { std::thread::spawn(crate::console::thaw_command); true }
        "demo" => post_dock(0x8000 + 6), // the dock's WM_DEMO: plays the Modo Omega pill
        "update" => { std::thread::spawn(|| crate::updater::check(true)); true }
        "defaults" => { let ok = std::fs::remove_file(settings::path()).is_ok() || !settings::path().exists(); settings::reload(); ok }
        // the installer's copy, in uninstall mode (it has its own window and asks before removing anything); false when
        // Omega was installed by hand from the repository (no installer folder)
        "uninstall" => {
            use std::os::windows::process::CommandExt;
            let exe = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\app\omega-setup.exe");
            // started through WMI, outside this scheduled task's job: the uninstaller removes this task, and a child of
            // it could be ended with it
            let cmd = format!("Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{{CommandLine='\"{}\" --uninstall'}} | Out-Null", exe.display().to_string().replace('\'', "''"));
            exe.exists() && std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &cmd]).creation_flags(0x0800_0000).spawn().is_ok()
        }
        _ => false,
    }
}
fn post_dock(msg: u32) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> isize;
        fn PostMessageW(h: isize, msg: u32, w: usize, l: isize) -> i32;
    }
    let class = crate::ffi::wide("OmegaDock");
    unsafe { let h = FindWindowW(class.as_ptr(), std::ptr::null()); h != 0 && PostMessageW(h, msg, 0, 0) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whatever_the_page_sends_is_checked() {
        let v: Value = serde_json::from_str(r#"{
            "/dock/show_media": false, "/dock/battery_slots": 99, "/dock/magnify": "x", "/unknown": 1,
            "/ram/protected": ["OBS64.exe", "c:\\evil\\x.exe", "obs64", "Discord"],
            "/games/folders": ["D:\\Jogos", "..\\..\\windows", "e:/Games2/"],
            "/dock/aliases": {"25a7:fa7b": "  Mouse do PC \n"}
        }"#).unwrap();
        let c = sanitize(&v);
        assert_eq!(c.pointer("/dock/show_media"), Some(&json!(false)));
        assert_eq!(c.pointer("/dock/battery_slots"), Some(&json!(6)), "clamped to the limit");
        assert!(c.pointer("/dock/magnify").is_none() && c.get("unknown").is_none(), "wrong type / unknown key dropped");
        assert_eq!(c.pointer("/ram/protected"), Some(&json!(["obs64", "discord"])), "names cleaned, paths refused, no duplicates");
        assert_eq!(c.pointer("/games/folders"), Some(&json!(["\\jogos\\", "\\games2\\"])), "drive removed, .. refused");
        assert_eq!(c.pointer("/dock/aliases/25a7:fa7b"), Some(&json!("Mouse do PC")));
    }
    #[test]
    fn defaults_fill_what_was_never_saved() {
        let v = values(&json!({"dock": {"magnify": 40}}));
        assert_eq!((v["/dock/magnify"].clone(), v["/dock/hot_zone"].clone(), v["/ram/protected"].clone()), (json!(40), json!(560), json!([])));
    }
}
