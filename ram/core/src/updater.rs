//! Automatic updates (2026-12-08). Omega is published as GitHub Releases of azdro-ui/omega-win: every push to main builds
//! omega-setup.exe in GitHub Actions and releases it as v1.0.<build>. This engine is always running, so it checks: 2 min
//! after it starts, then every 6 hours (and when the panel's "Verificar agora" asks). A newer release is announced (the dock
//! shows events from %USERPROFILE%\.omega\app\events.jsonl as Windows notifications), downloaded next to the installed copy
//! and started as `omega-setup.exe --update`, which reinstalls the components this PC already has, quietly.
//! Only for an Omega installed by the installer (%USERPROFILE%\.omega\app\installed.json): a copy run from the repository
//! is never replaced. Switch: /updates/auto in settings.json (panel → Sobre e restaurar). Status for the panel:
//! %USERPROFILE%\.omega\app\update-status.json.
use crate::util::log;
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

const API: &str = "https://api.github.com/repos/azdro-ui/omega-win/releases/latest";
const ASSET: &str = "omega-setup.exe";
static BUSY: AtomicBool = AtomicBool::new(false);

fn app() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\app") }
/// the version this PC has, from the installer's record (None: not installed by the installer)
pub fn installed() -> Option<String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(app().join("installed.json")).ok()?).ok()?;
    v["version"].as_str().map(str::to_owned)
}

/// "v1.0.12" / "1.0.12" → [1, 0, 12]; anything after a '-' (pre-release) is ignored
fn parts(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split('-').next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
}
pub fn newer(latest: &str, have: &str) -> bool {
    let (a, b) = (parts(latest), parts(have));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y { return x > y; }
    }
    false
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = std::process::Command::new("curl.exe").args(["-s", "-S", "-L", "--fail", "--max-time", "600", "-H", "User-Agent: omega-updater"]).args(args)
        .creation_flags(0x0800_0000).output().map_err(|e| format!("curl: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}
fn event(level: &str, title: &str, sub: &str) {
    let line = json!({ "type": "update", "level": level, "title": title, "sub": sub }).to_string() + "\n";
    crate::util::append(&app().join("events.jsonl"), &line);
}
fn status(state: &str, latest: &str, detail: &str) {
    let s = json!({ "checked": crate::util::fmt_time(crate::util::now(), "dd/MM/yyyy HH:mm"), "state": state, "latest": latest, "detail": detail });
    let _ = std::fs::write(app().join("update-status.json"), s.to_string());
}
pub fn status_json() -> String {
    let mut s: Value = std::fs::read_to_string(app().join("update-status.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    s["installed"] = json!(installed());
    s["auto"] = json!(crate::settings::flag("/updates/auto", true));
    s.to_string()
}

/// one check; `manual` (the panel's button) also reports "already up to date" and runs with automatic updates off
pub fn check(manual: bool) {
    if BUSY.swap(true, Relaxed) { return; }
    let r = check_inner(manual);
    if let Err(e) = &r {
        log(&format!("atualização: {e}"));
        status("error", "", e);
        if manual { event("warn", "Não deu para procurar atualizações", e); }
    }
    BUSY.store(false, Relaxed);
}
fn check_inner(manual: bool) -> Result<(), String> {
    let Some(have) = installed() else { status("dev", "", "instalado sem o instalador: atualize pelo repositório"); return Ok(()); };
    let rel: Value = serde_json::from_slice(&curl(&[API])?).map_err(|e| format!("resposta do GitHub: {e}"))?;
    let tag = rel["tag_name"].as_str().ok_or("o GitHub não informou a versão")?.to_string();
    let latest = tag.trim_start_matches(['v', 'V']).to_string();
    if !newer(&latest, &have) {
        status("current", &latest, "");
        if manual { event("info", "O Omega está em dia", &format!("Você já tem a versão mais nova ({have}).")); }
        return Ok(());
    }
    let url = rel["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"] == ASSET)).and_then(|x| x["browser_download_url"].as_str())
        .ok_or("a versão nova ainda não tem o instalador anexado")?.to_string();
    event("info", &format!("Omega {latest} disponível"), "Baixando e instalando sozinho. Aviso quando terminar.");
    status("downloading", &latest, "");
    let dir = app().join("update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = dir.join(ASSET);
    let _ = std::fs::remove_file(&exe);
    curl(&["-o", &exe.to_string_lossy(), &url])?;
    if std::fs::metadata(&exe).map(|m| m.len()).unwrap_or(0) < 1 << 20 { return Err("o download veio incompleto".into()); }
    status("installing", &latest, "");
    log(&format!("atualização: {have} → {latest}, instalando"));
    // through WMI, outside this scheduled task's job: the update restarts this engine and must outlive it
    let cmd = format!("Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{{CommandLine='\"{}\" --update'}} | Out-Null", exe.display().to_string().replace('\'', "''"));
    std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &cmd]).creation_flags(0x0800_0000).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn start() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(120));
        loop {
            if crate::settings::flag("/updates/auto", true) { check(false); }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_compare_by_number() {
        assert!(newer("v1.0.12", "1.0.9"), "12 > 9, not as text");
        assert!(newer("1.1.0", "1.0.99"));
        assert!(!newer("v1.0.5", "1.0.5"));
        assert!(!newer("1.0.4", "1.0.5"));
        assert!(newer("1.0.5.1", "1.0.5"));
        assert!(!newer("1.0.5-beta", "1.0.5"));
    }
}
