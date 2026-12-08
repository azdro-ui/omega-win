// Win32 used by the layer (x64), hand-written like the C# DllImports. wevtapi is loaded at run time (no GNU import lib).
#![allow(non_snake_case, dead_code)]
use std::ffi::c_void;

pub type P = *mut c_void;

#[repr(C)] #[derive(Default, Clone, Copy)]
pub struct SYSTEMTIME { pub year: u16, pub month: u16, pub dow: u16, pub day: u16, pub hour: u16, pub minute: u16, pub second: u16, pub ms: u16 }
#[repr(C)]
pub struct PROCESSENTRY32W { pub size: u32, pub usage: u32, pub pid: u32, pub heap: usize, pub module: u32, pub threads: u32, pub parent: u32, pub pri: i32, pub flags: u32, pub exe: [u16; 260] }

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn LoadLibraryW(name: *const u16) -> P;
    pub fn GetProcAddress(m: P, name: *const u8) -> P;
    pub fn CreateMutexW(sa: P, owner: i32, name: *const u16) -> P;
    pub fn GetLastError() -> u32;
    pub fn GetCurrentProcess() -> P;
    pub fn GetCurrentProcessId() -> u32;
    pub fn SetPriorityClass(h: P, cls: u32) -> i32;
    pub fn GetLocalTime(st: *mut SYSTEMTIME);
    pub fn GetSystemTime(st: *mut SYSTEMTIME);
    pub fn AttachConsole(pid: u32) -> i32;
    pub fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> P;
    pub fn Process32FirstW(snap: P, e: *mut PROCESSENTRY32W) -> i32;
    pub fn Process32NextW(snap: P, e: *mut PROCESSENTRY32W) -> i32;
    pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> P;
    pub fn TerminateProcess(h: P, code: u32) -> i32;
    pub fn CloseHandle(h: P) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    pub fn GetForegroundWindow() -> P;
    pub fn GetWindowThreadProcessId(h: P, pid: *mut u32) -> u32;
    pub fn EnumDisplaySettingsW(dev: *const u16, mode: u32, dm: *mut u8) -> i32;
}
#[link(name = "ntdll")]
unsafe extern "system" {
    pub fn NtQuerySystemInformation(cls: i32, buf: P, len: u32, ret: *mut u32) -> i32;
}

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
/// a function exported by a DLL loaded at run time (null if absent)
pub fn sym(dll: &str, name: &str) -> P {
    let m = unsafe { LoadLibraryW(wide(dll).as_ptr()) };
    if m.is_null() { return std::ptr::null_mut(); }
    let n: Vec<u8> = name.bytes().chain(std::iter::once(0)).collect();
    unsafe { GetProcAddress(m, n.as_ptr()) }
}

pub fn local_now() -> SYSTEMTIME { let mut t = SYSTEMTIME::default(); unsafe { GetLocalTime(&mut t) }; t }
pub fn utc_now() -> SYSTEMTIME { let mut t = SYSTEMTIME::default(); unsafe { GetSystemTime(&mut t) }; t }
/// yyyy MM dd HH mm ss fff tokens, as the C# format strings used
pub fn fmt(t: &SYSTEMTIME, pat: &str) -> String {
    pat.replace("yyyy", &format!("{:04}", t.year)).replace("MM", &format!("{:02}", t.month)).replace("dd", &format!("{:02}", t.day))
        .replace("HH", &format!("{:02}", t.hour)).replace("mm", &format!("{:02}", t.minute)).replace("ss", &format!("{:02}", t.second))
        .replace("fff", &format!("{:03}", t.ms))
}

/// image path of a process, lowercase NT form (\device\harddiskvolumeN\...), without opening it (the game is never touched)
pub fn image_path(pid: u32) -> String {
    let mut buf = vec![0u16; 1024];
    #[repr(C)] struct Spii { pid: usize, len: u16, max: u16, pad: u32, buf: *mut u16 }
    let mut info = Spii { pid: pid as usize, len: 0, max: 2048, pad: 0, buf: buf.as_mut_ptr() };
    let mut ret = 0u32;
    let ok = unsafe { NtQuerySystemInformation(0x58, &mut info as *mut _ as P, std::mem::size_of::<Spii>() as u32, &mut ret) } == 0;
    if ok && info.len > 0 { String::from_utf16_lossy(&buf[..info.len as usize / 2]).to_lowercase() } else { String::new() }
}
pub fn foreground_pid() -> u32 { let mut pid = 0; unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) }; pid }

/// (pid, exe name) of every process
pub fn processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(2, 0); // TH32CS_SNAPPROCESS
        if snap.is_null() || snap as isize == -1 { return out; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.size = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e) != 0;
        while more {
            let n = e.exe.iter().position(|&c| c == 0).unwrap_or(260);
            out.push((e.pid, String::from_utf16_lossy(&e.exe[..n])));
            more = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}
pub fn running(exe: &str) -> bool { processes().iter().any(|(_, n)| n.eq_ignore_ascii_case(exe)) }
/// = Process.Kill on every process with that exe name; returns how many were ended
pub fn kill_all(exe: &str) -> usize {
    let mut n = 0;
    for (pid, name) in processes() {
        if !name.eq_ignore_ascii_case(exe) { continue; }
        unsafe {
            let h = OpenProcess(1, 0, pid); // PROCESS_TERMINATE
            if h.is_null() { continue; }
            if TerminateProcess(h, 1) != 0 { n += 1; }
            CloseHandle(h);
        }
    }
    n
}

/// the primary display's refresh rate (DEVMODEW.dmDisplayFrequency), 0 if unknown
pub fn refresh_hz() -> i32 {
    let mut dm = [0u8; 220];
    dm[68..70].copy_from_slice(&220u16.to_le_bytes()); // dmSize
    if unsafe { EnumDisplaySettingsW(std::ptr::null(), 0xFFFF_FFFF, dm.as_mut_ptr()) } != 0 { i32::from_le_bytes(dm[184..188].try_into().unwrap()) } else { 0 }
}

/// events matching an XPath query in a log: (event id, EventData values joined). The C# formatted the description through
/// the provider's message table; the data values carry what the guardian needs (the faulting exe, the driver) without it.
pub fn events(log: &str, xpath: &str) -> Vec<(u32, String)> {
    type Query = unsafe extern "system" fn(P, *const u16, *const u16, u32) -> P;
    type Next = unsafe extern "system" fn(P, u32, *mut P, u32, u32, *mut u32) -> i32;
    type Render = unsafe extern "system" fn(P, P, u32, u32, *mut u16, *mut u32, *mut u32) -> i32;
    type Close = unsafe extern "system" fn(P) -> i32;
    let (q, nx, r, c) = (sym("wevtapi.dll", "EvtQuery"), sym("wevtapi.dll", "EvtNext"), sym("wevtapi.dll", "EvtRender"), sym("wevtapi.dll", "EvtClose"));
    let mut out = Vec::new();
    if q.is_null() || nx.is_null() || r.is_null() || c.is_null() { return out; }
    unsafe {
        let (q, nx, r, c): (Query, Next, Render, Close) = (std::mem::transmute(q), std::mem::transmute(nx), std::mem::transmute(r), std::mem::transmute(c));
        let rs = q(std::ptr::null_mut(), wide(log).as_ptr(), wide(xpath).as_ptr(), 0x1 | 0x100); // channel path, forward
        if rs.is_null() { return out; }
        loop {
            let mut ev: P = std::ptr::null_mut();
            let mut got = 0u32;
            if nx(rs, 1, &mut ev, 0xFFFF_FFFF, 0, &mut got) == 0 || got == 0 { break; }
            let (mut used, mut props) = (0u32, 0u32);
            r(std::ptr::null_mut(), ev, 1, 0, std::ptr::null_mut(), &mut used, &mut props); // EvtRenderEventXml: size first
            let mut buf = vec![0u16; used as usize / 2 + 1];
            if r(std::ptr::null_mut(), ev, 1, used, buf.as_mut_ptr(), &mut used, &mut props) != 0 {
                let xml = String::from_utf16_lossy(&buf[..(used as usize / 2).saturating_sub(1)]);
                out.push(parse_event(&xml));
            }
            c(ev);
        }
        c(rs);
    }
    out
}
pub fn parse_event(xml: &str) -> (u32, String) {
    let id = xml.split("<EventID").nth(1).and_then(|s| s.split('>').nth(1)).and_then(|s| s.split('<').next()).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let data: Vec<&str> = xml.split("<Data").skip(1).filter(|s| !s.starts_with("/>")).filter_map(|s| s.split_once('>').map(|(_, v)| v.split("</Data>").next().unwrap_or(""))).filter(|v| !v.is_empty() && !v.starts_with('<')).collect();
    (id, data.join(" ").replace("\r", " ").replace('\n', " "))
}
