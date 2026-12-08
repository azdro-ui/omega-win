// Every process in one kernel snapshot (SystemProcessInformation): name, memory, CPU, faults and thread states, with no handle
// opened on any process (the game and its anti-cheat are never touched). Replaces the C#'s Process.GetProcesses/ProcTotals/
// PidTable, all three reading the same structure. x64 offsets are checked by the self-test against this very process.
use crate::ffi::*;
use crate::util::*;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;

#[derive(Clone, Default)]
pub struct P {
    pub pid: u32, pub name: String, pub create: Ft, pub cpu: i64, pub priv_ws: i64, pub ws: i64, pub private: i64,
    pub faults: u32, pub hard_faults: u32, pub threads: u32, pub suspended_threads: u32,
}

static BUF: Mutex<Vec<u8>> = Mutex::new(Vec::new());
pub fn snapshot() -> Vec<P> {
    let mut buf = BUF.lock().unwrap();
    if buf.is_empty() { buf.resize(4 << 20, 0); }
    for _ in 0..4 {
        let mut ret = 0u32;
        let st = unsafe { NtQuerySystemInformation(5, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut ret) };
        if st == 0xC0000004u32 as i32 { let n = (ret as usize).max(buf.len()) * 2; buf.resize(n, 0); continue; }
        if st != 0 { return vec![]; }
        let mut out = Vec::with_capacity(400); let mut off = 0usize;
        loop {
            let b = &buf[off..];
            let rd32 = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
            let rd64 = |o: usize| i64::from_le_bytes(b[o..o + 8].try_into().unwrap());
            let next = rd32(0) as usize; let nthreads = rd32(4);
            let len = u16::from_le_bytes(b[0x38..0x3A].try_into().unwrap()) as usize; let ptr = rd64(0x40) as *const u16;
            let mut name = if len > 0 && !ptr.is_null() { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len / 2) }) } else { "Idle".into() };
            if name.to_ascii_lowercase().ends_with(".exe") { name.truncate(name.len() - 4); }
            let mut sus = 0;
            for t in 0..nthreads as usize {   // SYSTEM_THREAD_INFORMATION, 0x50 bytes each: ThreadState 0x44, WaitReason 0x48
                let o = 0x100 + t * 0x50; if o + 0x4C > b.len() { break; }
                if rd32(o + 0x44) == 5 && rd32(o + 0x48) == 5 { sus += 1; }   // Waiting, Suspended
            }
            out.push(P { pid: rd64(0x50) as u32, name, create: rd64(0x20) as Ft, cpu: rd64(0x28) + rd64(0x30), priv_ws: rd64(0x08),
                ws: rd64(0x90), private: rd64(0xB8), faults: rd32(0x80), hard_faults: rd32(0x10), threads: nthreads, suspended_threads: sus });
            if next == 0 { break; } off += next;
        }
        return out;
    }
    vec![]
}
pub fn all_suspended(p: &P) -> bool { p.threads > 0 && p.suspended_threads == p.threads }

// full image path (NT form, lowercase) without opening the process: SystemProcessIdInformation (0x58)
static PATHS: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);
pub fn image_path(pid: u32) -> String {
    if let Some(p) = PATHS.lock().unwrap().get_or_insert_with(HashMap::new).get(&pid) { return p.clone(); }
    let mut buf = vec![0u16; 1024];
    #[repr(C)] struct Spii { pid: usize, len: u16, max: u16, pad: u32, buf: *mut u16 }
    let mut info = Spii { pid: pid as usize, len: 0, max: 2048, pad: 0, buf: buf.as_mut_ptr() };
    let mut ret = 0u32;
    let ok = unsafe { NtQuerySystemInformation(0x58, &mut info as *mut _ as *mut c_void, std::mem::size_of::<Spii>() as u32, &mut ret) } == 0;
    let p = if ok && info.len > 0 { String::from_utf16_lossy(&buf[..info.len as usize / 2]).to_lowercase() } else { String::new() };
    PATHS.lock().unwrap().as_mut().unwrap().insert(pid, p.clone());
    p
}
pub fn forget_paths(alive: &std::collections::HashSet<u32>) { if let Some(m) = PATHS.lock().unwrap().as_mut() { m.retain(|k, _| alive.contains(k)); } }

pub const GAME_DIRS: &[&str] = &[r"\steamapps\common\", r"\epic games\", r"\riot games\", r"\xboxgames\", r"\gog galaxy\games\", r"\ubisoft game launcher\games\", r"\ea games\", r"\games\"];
pub const LAUNCHER_DIRS: &[&str] = &[r"\riot client\", r"\epic games\launcher\", r"\epic online services\", r"\wallpaper_engine\", r"\battle.net\", r"\minecraft launcher\"];
pub const HEAVY: &[&str] = &["adobe premiere pro", "photoshop", "illustrator", "afterfx", "adobe media encoder", "resolve", "blender", "unity", "unrealeditor", "lightroom"];
pub const BROWSERS: &[&str] = &["opera", "opera_gx", "chrome", "msedge", "firefox", "brave", "vivaldi"];
pub const COMMS: &[&str] = &["discord", "ms-teams", "teams", "whatsapp", "telegram", "slack", "zoom", "spotify"];
pub const DEV: &[&str] = &["code", "devenv", "node", "idea64", "rider64", "python", "java", "docker desktop", "wsl", "vmmem", "vmmemwsl", "claude", "codex"];
// anti-cheat / protected: never acted on, whatever happens (Defender lives outside system32)
pub const UNTOUCHABLE: &[&str] = &["vgc", "vgk", "vgtray", "easyanticheat", "beservice", "battleye", "faceit", "csrss", "lsass", "smss", "wininit", "services", "system", "registry", "memory compression", "idle",
    "msmpeng", "nissrv", "mpdefendercoreservice", "securityhealthservice"];
pub const NEVER_TRIM: &[&str] = &["discord", "spotify", "msedgewebview2", "zebar", "omega-dock", "omega-battery", "omega-gpu", "omega-ram", "explorer", "audiodg", "windhawk",
    "riot client", "riotclientservices", "riotclientcrashhandler", "riotclientux", "riotclientuxrender",   // Vanguard's ecosystem: hands off
    // overlays draw into the game's frames: throttled or paged out, the game's picture froze on returning from alt-tab
    // (2026-12-07, Rocket League in exclusive fullscreen with EOSOverlayRenderer and nvcontainer contained)
    "eosoverlayrenderer-win64-shipping", "nvcontainer", "nvidia overlay", "nvidia share", "gameoverlayui", "gameoverlayui64"];
pub const TRIMMABLE: &[&str] = &["navegador", "comunicacao", "app"];
pub fn has(list: &[&str], name: &str) -> bool { let n = name.to_lowercase(); list.iter().any(|x| *x == n) }
/// never compressed, trimmed, frozen, capped or contained: the built-in list plus the apps protected in the panel
pub fn protected(name: &str) -> bool { has(NEVER_TRIM, name) || crate::settings::listed("/ram/protected", name) }

pub fn classify(name: &str, path: &str) -> &'static str {
    let n = name.to_lowercase();
    if has(UNTOUCHABLE, &n) || path.is_empty() || path.contains(r"\windows\system32\") || path.contains(r"\windows\syswow64\") { return "sistema"; }
    if crate::settings::is_game(path, GAME_DIRS, LAUNCHER_DIRS) { return "jogo"; } // + folders/programs from the panel
    if HEAVY.iter().any(|h| n == *h || n.starts_with(&format!("{} ", h))) { return "pesado"; }
    if has(BROWSERS, &n) { return "navegador"; }
    if has(COMMS, &n) { return "comunicacao"; }
    if has(DEV, &n) { return "dev"; }
    "app"
}

/// process start time as the C# journals store it (.NET local ticks); 0 when the process is gone
pub fn start_ticks(pid: u32) -> i64 {
    let Some(h) = Proc::open(pid, PROCESS_QUERY_LIMITED) else { return 0 };
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    if unsafe { GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) } == 0 { return 0; }
    net_ticks(((c.hi as u64) << 32) | c.lo as u64)
}
pub fn empty_ws(pid: u32) -> bool { Proc::open(pid, PROCESS_QUERY_LIMITED | PROCESS_SET_QUOTA).map(|h| unsafe { K32EmptyWorkingSet(h.0) } != 0).unwrap_or(false) }
pub fn fg_pid() -> u32 { let mut p = 0; unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut p) }; p }
pub fn by_name(snap: &[P], name: &str) -> Vec<P> { snap.iter().filter(|p| eq_ic(&p.name, name)).cloned().collect() }
