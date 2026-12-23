//! What Claude Code is doing, for the dock's Claude slot (the mascot acting it out + a status line).
//! Claude Code's hooks run `omega-dock.exe --claude-hook` with the event as JSON on stdin; it writes one line per session to
//! %USERPROFILE%\.omega\claude\<session>.txt ("state <TAB> label <TAB> detail <TAB> pid:created"), where state is
//!   work: busy · wait: needs your permission · done: idle (finished, hello, interrupted; naps after NAP) ·
//!   fail: the turn died on an API error (no credits, rate limit, login, overload); stays until the next prompt · bye: closing.
//! pid:created is the Claude Code process that ran the hook: the dock waits on it, so closing Claude (even killing it, which
//! sends no SessionEnd) turns the session into "bye" at once. A bye stays BYE (the mascot waves and walks off), then goes.
//! The dock watches the folder with a change notification plus the process handles (no polling). A session that stops writing
//! for 30 min expires on its own.
use crate::agent::{say, spawn, Msg};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, PartialEq)]
pub struct Status { pub label: String, pub detail: String, pub waiting: bool, pub idle: bool }

const EXPIRE: Duration = Duration::from_secs(30 * 60);
const BYE: Duration = Duration::from_secs(8); // the current scene's exit, a wave, the walk off
const NAP: Duration = Duration::from_secs(60);
fn dir() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\claude") }

fn base(p: &str) -> String { Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string()) }
fn short(s: &str, n: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > n { format!("{}…", one.chars().take(n - 1).collect::<String>()) } else { one }
}

/// (state, label, detail) for one hook event; None = ignore it
pub fn describe(ev: &Value) -> Option<(&'static str, String, String)> {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let project = base(&s(ev, "cwd"));
    let input = ev.get("tool_input").cloned().unwrap_or(Value::Null);
    let say = |state: &'static str, label: &str, detail: String| Some((state, label.to_string(), if detail.is_empty() { project.clone() } else { detail }));
    let work = |label: &str, detail: String| say("work", label, detail);
    match s(ev, "hook_event_name").as_str() {
        "UserPromptSubmit" | "PostToolUse" | "SubagentStop" | "PostCompact" => work("Pensando…", String::new()),
        "PreToolUse" => {
            let tool = s(ev, "tool_name");
            let file = base(&s(&input, "file_path")).to_string();
            let desc = s(&input, "description");
            match tool.as_str() {
                "Read" | "NotebookRead" => work("Lendo", file),
                "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => work("Editando", file),
                "Bash" | "PowerShell" => work("Executando", short(&if desc.is_empty() { s(&input, "command") } else { desc }, 40)),
                "Grep" | "Glob" => work("Procurando", short(&s(&input, "pattern"), 40)),
                "WebFetch" | "WebSearch" => work("Pesquisando", short(&(s(&input, "url") + &s(&input, "query")), 40)),
                "Agent" | "Task" => work("Delegando", short(&desc, 40)),
                "TodoWrite" | "mcp__ccd_turn__update_plan" => work("Planejando", String::new()),
                t if t.starts_with("mcp__") => work("Usando ferramentas", String::new()),
                _ => work("Trabalhando…", String::new()),
            }
        }
        "PostToolUseFailure" if ev.get("is_interrupt").and_then(Value::as_bool) != Some(true) => work("Ops", short(&s(ev, "error"), 40)),
        "SubagentStart" => work("Delegando", s(ev, "agent_type")),
        "PreCompact" => work("Compactando", String::new()),
        "PermissionRequest" => say("wait", "Aguardando você", String::new()),
        // only a permission request means "waiting for you"; the idle reminder after a turn is not work
        "Notification" => {
            let m = (s(ev, "message") + " " + &s(ev, "notification_type")).to_lowercase();
            if m.contains("permission") || m.contains("permiss") { say("wait", "Aguardando você", String::new()) } else { None }
        }
        "Stop" => say("done", "Pronto", String::new()),
        // Esc, or a hook / another session stopping the turn: Stop never comes
        "Interrupt" => say("done", "Interrompido", String::new()),
        // the turn died on an API error: Stop never comes (2026-12-07: out of credits it sat on "Pensando…")
        "StopFailure" => match s(ev, "error").as_str() {
            "billing_error" | "account_on_hold" => say("fail", "Sem créditos", "limite de uso atingido".into()),
            "rate_limit" => say("fail", "Limite atingido", "aguarde e tente de novo".into()),
            "authentication_failed" | "oauth_org_not_allowed" | "verification_required" | "cloud_credential_error" => say("fail", "Sem login", "entre de novo".into()),
            "overloaded" => say("fail", "Sobrecarregado", "servidores cheios".into()),
            e => say("fail", "Erro", short(&if s(ev, "error_details").is_empty() { e.replace('_', " ") } else { s(ev, "error_details") }, 40)),
        },
        "SessionStart" if s(ev, "source") != "compact" => say("done", "Olá", String::new()),
        "SessionEnd" => say("bye", "Até logo", String::new()),
        _ => None,
    }
}

// ---------- the Claude Code process behind a session ----------
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, FILETIME, HANDLE, WAIT_TIMEOUT};
use windows::Win32::System::Threading::*;

fn created(h: HANDLE) -> u64 {
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { let _ = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u); }
    (c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64
}

/// "pid:created" of the first ancestor of this hook that isn't a shell (Claude Code: claude.exe, or node for an npm install)
fn owner() -> String {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    const SHELLS: [&str; 6] = ["cmd.exe", "bash.exe", "sh.exe", "powershell.exe", "pwsh.exe", "conhost.exe"];
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return String::new() };
        let mut procs = std::collections::HashMap::new();
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            procs.insert(e.th32ProcessID, (e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        let mut pid = GetCurrentProcessId();
        for _ in 0..6 {
            let Some(&(parent, _)) = procs.get(&pid) else { break };
            pid = parent;
            let Some((_, name)) = procs.get(&pid) else { break };
            if SHELLS.contains(&name.as_str()) { continue; }
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { break };
            let c = created(h);
            let _ = CloseHandle(h);
            return format!("{pid}:{c}");
        }
    }
    String::new()
}

/// Some(handle to wait on) while that process runs; Some(None) = can't tell (no owner recorded, or no access); None = gone
fn running(owner: &str) -> Option<Option<HANDLE>> {
    let Some((pid, c)) = owner.split_once(':').and_then(|(p, c)| Some((p.parse::<u32>().ok()?, c.parse::<u64>().ok()?))) else { return Some(None) };
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) {
            // same creation time: not another process that got the pid later
            Ok(h) if created(h) == c && WaitForSingleObject(h, 0) == WAIT_TIMEOUT => Some(Some(h)),
            Ok(h) => { let _ = CloseHandle(h); None }
            Err(e) if e.code() == E_ACCESSDENIED => Some(None),
            Err(_) => None,
        }
    }
}

/// `omega-dock.exe --claude-hook`: always exits 0, and prints only a PermissionRequest's answer from the dock
/// (UserPromptSubmit's stdout would go into the prompt)
pub fn hook_main() -> i32 {
    let mut text = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
    let Ok(ev) = serde_json::from_str::<Value>(&text) else { return 0 };
    let id: String = ev.get("session_id").and_then(Value::as_str).unwrap_or("default").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect();
    let mut who = String::new();
    if let Some((state, label, detail)) = describe(&ev) {
        let _ = std::fs::create_dir_all(dir());
        let clean = |s: &str| s.replace(['\t', '\r', '\n'], " ");
        if state != "bye" { who = owner(); }
        let _ = std::fs::write(dir().join(format!("{id}.txt")), format!("{state}\t{}\t{}\t{who}", clean(&label), clean(&detail)));
    }
    resolve_asks(&id, &ev);
    if ev.get("hook_event_name").and_then(Value::as_str) == Some("PermissionRequest") { ask_wait(&id, &text, &who); }
    0
}

// ---------- Claude asking you, answered on the dock (2026-12-21) ----------
// A PermissionRequest (a command to run, a file to edit, a question with options, a plan to approve) is written to
// ask\<session>-<pid>.json; the dock shows it and writes the answer (the hook's whole stdout) to the same name with
// .answer. In the desktop app the hook runs alongside Claude's own dialog and whichever answers first wins: an answer
// given in Claude shows up as the session moving on (that tool ran, the turn ended, a new prompt), and the question
// goes away with an empty answer (no output: Claude's own decision stands).

pub fn ask_dir() -> PathBuf { dir().join("ask") }

/// One question waiting for you: its file name (no extension) and the hook's event.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask { pub name: String, pub ev: Value }

/// The dock's answer (empty: none, Claude's dialog decides). Written whole, then renamed: the hook never reads half.
pub fn ask_answer(name: &str, out: &str) {
    let tmp = ask_dir().join(format!("{name}.tmp"));
    if std::fs::write(&tmp, out).is_ok() { let _ = std::fs::rename(&tmp, ask_dir().join(format!("{name}.answer"))); }
}

/// The questions waiting, oldest first.
pub fn asks() -> Vec<Ask> {
    let mut v: Vec<(SystemTime, Ask)> = std::fs::read_dir(ask_dir()).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().strip_suffix(".json")?.to_owned();
        if ask_dir().join(format!("{name}.answer")).exists() { return None; }
        let ev = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
        Some((e.metadata().and_then(|m| m.modified()).ok()?, Ask { name, ev }))
    }).collect();
    v.sort_by_key(|a| a.0);
    v.into_iter().map(|a| a.1).collect()
}

/// This session moved on: its questions were answered in Claude (that tool ran) or are moot (the turn ended).
fn resolve_asks(id: &str, ev: &Value) {
    let e = ev.get("hook_event_name").and_then(Value::as_str).unwrap_or("");
    let all = matches!(e, "Stop" | "StopFailure" | "Interrupt" | "UserPromptSubmit" | "SessionEnd");
    let ran = matches!(e, "PostToolUse" | "PostToolUseFailure");
    if !all && !ran { return; }
    for a in asks().into_iter().filter(|a| a.name.rsplit_once('-').is_some_and(|(s, _)| s == id)) {
        if all || (a.ev.get("tool_name") == ev.get("tool_name") && a.ev.get("tool_input") == ev.get("tool_input")) { ask_answer(&a.name, ""); }
    }
}

/// Waits (up to just under the hook's 600 s) for the dock's answer and prints it; ends early if Claude is gone.
fn ask_wait(id: &str, text: &str, who: &str) {
    let name = format!("{id}-{}", std::process::id());
    let (q, a) = (ask_dir().join(format!("{name}.json")), ask_dir().join(format!("{name}.answer")));
    let _ = std::fs::create_dir_all(ask_dir());
    if std::fs::write(&q, text).is_err() { return; }
    let t0 = std::time::Instant::now();
    let mut out = None;
    while t0.elapsed() < Duration::from_secs(580) {
        std::thread::sleep(Duration::from_millis(80));
        if let Ok(t) = std::fs::read_to_string(&a) { out = Some(t); break; }
        if t0.elapsed().as_millis() % 2000 < 80 && running(who).is_none() { break; }
    }
    let _ = std::fs::remove_file(&q);
    let _ = std::fs::remove_file(&a);
    if let Some(t) = out.filter(|t| !t.trim().is_empty()) { print!("{t}"); }
}

/// The hook's stdout for an answer: `pick` is "allow", "always" (allow + Claude's own "don't ask again" rule), "deny",
/// or the chosen options of each question (AskUserQuestion: its input with the answers; a plan: approved as it is).
pub fn decision(ev: &Value, pick: &str, answers: &[(String, String)]) -> String {
    use serde_json::json;
    let tool = ev.get("tool_name").and_then(Value::as_str).unwrap_or("");
    let input = ev.get("tool_input").cloned().unwrap_or(json!({}));
    let d = match pick {
        "deny" => json!({ "behavior": "deny", "message": if tool == "ExitPlanMode" { "O usuário quer continuar planejando (respondeu pelo dock do Omega)." } else { "O usuário negou pelo dock do Omega." } }),
        "always" => json!({ "behavior": "allow", "updatedPermissions": ev.get("permission_suggestions").cloned().unwrap_or(json!([])) }),
        _ if tool == "AskUserQuestion" => {
            let mut inp = input.clone();
            inp["answers"] = Value::Object(answers.iter().map(|(q, a)| (q.clone(), Value::String(a.clone()))).collect());
            json!({ "behavior": "allow", "updatedInput": inp })
        }
        _ if tool == "ExitPlanMode" => json!({ "behavior": "allow", "updatedInput": input }),
        _ => json!({ "behavior": "allow" }),
    };
    json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": d } }).to_string()
}

/// what one session's file means `age` after it was written; None = it's over (delete it). Also: how long until that
/// changes on its own.
pub fn status_at(state: &str, label: &str, detail: &str, age: Duration) -> Option<(Status, Duration)> {
    let left = |d: Duration| d.saturating_sub(age);
    let (label, next) = match state {
        _ if age > EXPIRE => return None,
        "bye" if age > BYE => return None,
        "bye" => (label, left(BYE)),
        "done" if age > NAP => ("Descansando", left(EXPIRE)), // a while with nothing to do: it dozes off
        "done" => (label, left(NAP)),
        _ => (label, left(EXPIRE)),
    };
    let st = Status { label: label.to_string(), detail: detail.to_string(), waiting: matches!(state, "wait" | "fail"), idle: matches!(state, "done" | "bye") };
    Some((st, next))
}

/// the most recently updated live session, the processes to wait on, and the longest wait before something changes
/// `read`: the files as last read, by their time (several sessions at work rewrite only their own)
fn scan(read: &mut std::collections::HashMap<std::path::PathBuf, (SystemTime, String)>) -> (Option<Status>, Vec<HANDLE>, Duration) {
    let now = SystemTime::now();
    let (mut best, mut procs, mut wait): (Option<(SystemTime, Status)>, Vec<HANDLE>, Duration) = (None, vec![], Duration::from_secs(60));
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let Ok(mut at) = e.metadata().and_then(|m| m.modified()) else { continue };
        let p = e.path();
        if read.get(&p).is_none_or(|r| r.0 != at) {
            let Ok(t) = std::fs::read_to_string(&p) else { continue };
            read.insert(p.clone(), (at, t));
        }
        let t = &read[&p].1;
        let p: Vec<&str> = t.splitn(4, '\t').collect();
        let (Some(&(mut state)), Some(&label)) = (p.first(), p.get(1)) else { continue };
        let (mut label, detail, who) = (label, p.get(2).copied().unwrap_or("").trim(), p.get(3).copied().unwrap_or("").trim());
        if state != "bye" {
            match running(who) {
                Some(Some(h)) => procs.push(h),
                Some(None) => {}
                None => {
                    // Claude closed (or was killed) without SessionEnd: say goodbye
                    let _ = std::fs::write(e.path(), format!("bye\tAté logo\t{detail}\t"));
                    (state, label, at) = ("bye", "Até logo", now);
                }
            }
        }
        let age = now.duration_since(at).unwrap_or_default();
        let Some((st, next)) = status_at(state, label, detail, age) else { let _ = std::fs::remove_file(e.path()); continue };
        wait = wait.min(next + Duration::from_millis(50));
        if best.as_ref().is_none_or(|b| at > b.0) { best = Some((at, st)); }
    }
    if read.len() > 64 { read.clear(); }
    (best.map(|b| b.1), procs, wait)
}

/// change notifications on the folder + the Claude processes; the timeout wakes it for naps, goodbyes and expiry
pub fn watch() {
    spawn("claude-watch", || unsafe {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::Storage::FileSystem::*;
        let _ = std::fs::create_dir_all(dir());
        let _ = std::fs::create_dir_all(ask_dir());
        // the subtree: the questions' folder too
        let h = FindFirstChangeNotificationW(&HSTRING::from(dir().to_string_lossy().as_ref()), true, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE);
        let mut last: Option<Option<Status>> = None;
        let mut last_asks: Option<Vec<Ask>> = None;
        let mut read = Default::default();
        loop {
            let (now, procs, wait) = scan(&mut read);
            if last.as_ref() != Some(&now) { say(Msg::Claude(now.clone())); last = Some(now); }
            let a = asks();
            if last_asks.as_ref() != Some(&a) { say(Msg::ClaudeAsks(a.clone())); last_asks = Some(a); }
            match &h {
                Ok(h) => {
                    let mut hs = vec![*h];
                    hs.extend(procs.iter().take(63).copied());
                    if WaitForMultipleObjects(&hs, false, wait.as_millis() as u32) == WAIT_OBJECT_0 {
                        std::thread::sleep(Duration::from_millis(90)); // the hook's write lands as one burst
                        if FindNextChangeNotification(*h).is_err() { std::thread::sleep(Duration::from_secs(2)); }
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_secs(2)),
            }
            for p in procs { let _ = CloseHandle(p); }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(j: &str) -> Option<(&'static str, String, String)> { describe(&serde_json::from_str(j).unwrap()) }
    fn w(state: &'static str, label: &str, detail: &str) -> Option<(&'static str, String, String)> { Some((state, label.into(), detail.into())) }
    #[test]
    fn hook_events_become_statuses() {
        assert_eq!(d(r#"{"hook_event_name":"UserPromptSubmit","cwd":"D:\\x\\Omega-Win","prompt":"oi"}"#), w("work", "Pensando…", "Omega-Win"));
        assert_eq!(d(r#"{"hook_event_name":"PreToolUse","cwd":"D:\\x\\Omega-Win","tool_name":"Edit","tool_input":{"file_path":"D:\\x\\dock\\src\\anim.rs"}}"#), w("work", "Editando", "anim.rs"));
        assert_eq!(d(r#"{"hook_event_name":"PreToolUse","cwd":"C:\\p","tool_name":"Bash","tool_input":{"command":"cargo build","description":"Build the dock"}}"#), w("work", "Executando", "Build the dock"));
        assert_eq!(d(r#"{"hook_event_name":"PreToolUse","cwd":"C:\\p","tool_name":"mcp__x__y","tool_input":{}}"#), w("work", "Usando ferramentas", "p"));
        assert_eq!(d(r#"{"hook_event_name":"Notification","cwd":"C:\\p","message":"Claude needs your permission to use Bash"}"#), w("wait", "Aguardando você", "p"));
        assert_eq!(d(r#"{"hook_event_name":"Notification","cwd":"C:\\p","message":"Claude is waiting for your input"}"#), None);
        assert_eq!(d(r#"{"hook_event_name":"Stop","cwd":"C:\\p"}"#), w("done", "Pronto", "p"));
        assert_eq!(d(r#"{"hook_event_name":"StopFailure","cwd":"C:\\p","error":"billing_error"}"#), w("fail", "Sem créditos", "limite de uso atingido"));
        assert_eq!(d(r#"{"hook_event_name":"StopFailure","cwd":"C:\\p","error":"server_error"}"#), w("fail", "Erro", "server error"));
        assert_eq!(d(r#"{"hook_event_name":"Interrupt","cwd":"C:\\p","source":"user"}"#), w("done", "Interrompido", "p"));
        assert_eq!(d(r#"{"hook_event_name":"PostToolUseFailure","cwd":"C:\\p","tool_name":"Bash","error":"exit 1","is_interrupt":true}"#), None);
        assert_eq!(d(r#"{"hook_event_name":"PostToolUseFailure","cwd":"C:\\p","tool_name":"Bash","error":"exit 1"}"#), w("work", "Ops", "exit 1"));
        assert_eq!(d(r#"{"hook_event_name":"SessionStart","cwd":"C:\\p","source":"compact"}"#), None);
        assert_eq!(d(r#"{"hook_event_name":"SessionStart","cwd":"C:\\p","source":"startup"}"#), w("done", "Olá", "p"));
        assert_eq!(d(r#"{"hook_event_name":"SessionEnd","cwd":"C:\\p"}"#), w("bye", "Até logo", "p"));
        assert_eq!(short("a  long\ncommand line here", 10), "a long co…");
    }
    #[test]
    fn idle_naps_and_goodbyes_end() {
        let s = |st: &str, l: &str, secs: u64| status_at(st, l, "p", Duration::from_secs(secs)).map(|x| x.0.label);
        assert_eq!(s("done", "Pronto", 10).as_deref(), Some("Pronto"));
        assert_eq!(s("done", "Pronto", 90).as_deref(), Some("Descansando"));
        assert_eq!(s("fail", "Sem créditos", 600).as_deref(), Some("Sem créditos"), "an error stays until the next prompt");
        assert_eq!(s("bye", "Até logo", 3).as_deref(), Some("Até logo"));
        assert_eq!(s("bye", "Até logo", 9), None);
        assert_eq!(s("work", "Executando", 31 * 60), None);
        assert!(status_at("fail", "Erro", "", Duration::ZERO).unwrap().0.waiting);
    }
    #[test]
    fn this_process_is_running() {
        let me = unsafe { let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, GetCurrentProcessId()).unwrap(); let c = created(h); let _ = CloseHandle(h); c };
        let r = running(&format!("{}:{me}", std::process::id()));
        assert!(matches!(r, Some(Some(_))));
        if let Some(Some(h)) = r { unsafe { let _ = CloseHandle(h); } }
        assert!(running(&format!("{}:1", std::process::id())).is_none(), "a different creation time: another process");
        assert!(matches!(running(""), Some(None)));
    }
}
