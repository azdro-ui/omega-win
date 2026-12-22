// Win32 declarations used by the engine (x64). Hand-written like the C# DllImports; GNU import libs ship with the toolchain.
#![allow(non_snake_case, non_camel_case_types, dead_code)]
use std::ffi::c_void;

pub type HANDLE = *mut c_void;
pub type HWND = *mut c_void;
pub type BOOL = i32;

#[repr(C)] #[derive(Default, Clone, Copy)] pub struct FILETIME { pub lo: u32, pub hi: u32 }
#[repr(C)] #[derive(Default, Clone, Copy)] pub struct SYSTEMTIME { pub year: u16, pub month: u16, pub dow: u16, pub day: u16, pub hour: u16, pub minute: u16, pub second: u16, pub ms: u16 }
#[repr(C)] #[derive(Default)] pub struct MEMORYSTATUSEX { pub len: u32, pub load: u32, pub total: u64, pub avail: u64, pub tot_pf: u64, pub avail_pf: u64, pub tot_v: u64, pub avail_v: u64, pub ext: u64 }
#[repr(C)] #[derive(Default)] pub struct PROCESS_MEMORY_COUNTERS_EX { pub cb: u32, pub faults: u32, pub peak_ws: usize, pub ws: usize, pub a: usize, pub b: usize, pub c: usize, pub d: usize, pub pagefile: usize, pub peak_pagefile: usize, pub private: usize }
#[repr(C)] pub struct MSG { pub hwnd: HWND, pub msg: u32, pub w: usize, pub l: isize, pub time: u32, pub x: i32, pub y: i32 }
#[repr(C)] pub struct PDH_FMT_COUNTERVALUE { pub status: u32, pub pad: u32, pub value: f64 }
#[repr(C)] pub struct PDH_FMT_COUNTERVALUE_ITEM_W { pub name: *const u16, pub value: PDH_FMT_COUNTERVALUE }

pub type WINEVENTPROC = unsafe extern "system" fn(HANDLE, u32, HWND, i32, i32, u32, u32);

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn OpenProcess(access: u32, inherit: BOOL, pid: u32) -> HANDLE;
    pub fn CloseHandle(h: HANDLE) -> BOOL;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn GetCurrentProcessId() -> u32;
    pub fn K32EmptyWorkingSet(h: HANDLE) -> BOOL;
    pub fn K32QueryWorkingSet(h: HANDLE, buf: *mut c_void, size: u32) -> BOOL;
    pub fn K32GetProcessMemoryInfo(h: HANDLE, c: *mut PROCESS_MEMORY_COUNTERS_EX, cb: u32) -> BOOL;
    pub fn ReadProcessMemory(h: HANDLE, addr: *const c_void, buf: *mut c_void, len: usize, read: *mut usize) -> BOOL;
    pub fn VirtualAlloc(a: *mut c_void, size: usize, ty: u32, prot: u32) -> *mut c_void;
    pub fn VirtualFree(a: *mut c_void, size: usize, ty: u32) -> BOOL;
    pub fn GetProcessTimes(h: HANDLE, c: *mut FILETIME, e: *mut FILETIME, k: *mut FILETIME, u: *mut FILETIME) -> BOOL;
    pub fn GetSystemTimeAsFileTime(ft: *mut FILETIME);
    pub fn FileTimeToLocalFileTime(ft: *const FILETIME, local: *mut FILETIME) -> BOOL;
    pub fn LocalFileTimeToFileTime(local: *const FILETIME, ft: *mut FILETIME) -> BOOL;
    pub fn FileTimeToSystemTime(ft: *const FILETIME, st: *mut SYSTEMTIME) -> BOOL;
    pub fn SystemTimeToFileTime(st: *const SYSTEMTIME, ft: *mut FILETIME) -> BOOL;
    pub fn GlobalMemoryStatusEx(m: *mut MEMORYSTATUSEX) -> BOOL;
    pub fn SetProcessInformation(h: HANDLE, cls: i32, info: *const c_void, size: u32) -> BOOL;
    pub fn GetProcessInformation(h: HANDLE, cls: i32, info: *mut c_void, size: u32) -> BOOL;
    pub fn SetProcessWorkingSetSizeEx(h: HANDLE, min: usize, max: usize, flags: u32) -> BOOL;
    pub fn GetProcessWorkingSetSizeEx(h: HANDLE, min: *mut usize, max: *mut usize, flags: *mut u32) -> BOOL;
    pub fn GetPriorityClass(h: HANDLE) -> u32;
    pub fn SetPriorityClass(h: HANDLE, cls: u32) -> BOOL;
    pub fn CreateJobObjectW(sa: *const c_void, name: *const u16) -> HANDLE;
    pub fn SetInformationJobObject(job: HANDLE, cls: i32, info: *const c_void, len: u32) -> BOOL;
    pub fn AssignProcessToJobObject(job: HANDLE, p: HANDLE) -> BOOL;
    pub fn CreateMutexW(sa: *const c_void, owner: BOOL, name: *const u16) -> HANDLE;
    pub fn GetLastError() -> u32;
}
#[link(name = "user32")]
unsafe extern "system" {
    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowThreadProcessId(h: HWND, pid: *mut u32) -> u32;
    pub fn SetWinEventHook(min: u32, max: u32, module: HANDLE, proc_: WINEVENTPROC, pid: u32, thread: u32, flags: u32) -> HANDLE;
    pub fn GetMessageW(m: *mut MSG, h: HWND, min: u32, max: u32) -> BOOL;
}
#[link(name = "ntdll")]
unsafe extern "system" {
    pub fn NtQuerySystemInformation(cls: i32, buf: *mut c_void, len: u32, ret: *mut u32) -> i32;
    pub fn NtSuspendProcess(h: HANDLE) -> i32;
    pub fn NtResumeProcess(h: HANDLE) -> i32;
    pub fn NtSetInformationProcess(h: HANDLE, cls: i32, info: *const c_void, len: u32) -> i32;
    pub fn NtQueryInformationProcess(h: HANDLE, cls: i32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
}
// pdh.dll is loaded at run time: the self-contained GNU toolchain ships no libpdh.a (and raw-dylib needs dlltool)
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> HANDLE;
    fn GetProcAddress(m: HANDLE, name: *const u8) -> *const c_void;
}
struct PdhFns {
    open: unsafe extern "system" fn(*const u16, usize, *mut HANDLE) -> u32,
    add: unsafe extern "system" fn(HANDLE, *const u16, usize, *mut HANDLE) -> u32,
    collect: unsafe extern "system" fn(HANDLE) -> u32,
    value: unsafe extern "system" fn(HANDLE, u32, *mut u32, *mut PDH_FMT_COUNTERVALUE) -> u32,
    array: unsafe extern "system" fn(HANDLE, u32, *mut u32, *mut u32, *mut PDH_FMT_COUNTERVALUE_ITEM_W) -> u32,
    close: unsafe extern "system" fn(HANDLE) -> u32,
}
fn pdh() -> &'static PdhFns {
    static F: std::sync::OnceLock<PdhFns> = std::sync::OnceLock::new();
    F.get_or_init(|| unsafe {
        let m = LoadLibraryW(wide("pdh.dll").as_ptr());
        let f = |n: &[u8]| { let p = GetProcAddress(m, n.as_ptr()); assert!(!p.is_null(), "pdh.dll sem {}", String::from_utf8_lossy(n)); p };
        PdhFns {
            open: std::mem::transmute(f(b"PdhOpenQueryW\0")), add: std::mem::transmute(f(b"PdhAddEnglishCounterW\0")),
            collect: std::mem::transmute(f(b"PdhCollectQueryData\0")), value: std::mem::transmute(f(b"PdhGetFormattedCounterValue\0")),
            array: std::mem::transmute(f(b"PdhGetFormattedCounterArrayW\0")), close: std::mem::transmute(f(b"PdhCloseQuery\0")),
        }
    })
}
pub unsafe fn PdhOpenQueryW(src: *const u16, user: usize, q: *mut HANDLE) -> u32 { unsafe { (pdh().open)(src, user, q) } }
pub unsafe fn PdhAddEnglishCounterW(q: HANDLE, path: *const u16, user: usize, c: *mut HANDLE) -> u32 { unsafe { (pdh().add)(q, path, user, c) } }
pub unsafe fn PdhCollectQueryData(q: HANDLE) -> u32 { unsafe { (pdh().collect)(q) } }
pub unsafe fn PdhGetFormattedCounterValue(c: HANDLE, fmt: u32, ty: *mut u32, v: *mut PDH_FMT_COUNTERVALUE) -> u32 { unsafe { (pdh().value)(c, fmt, ty, v) } }
pub unsafe fn PdhGetFormattedCounterArrayW(c: HANDLE, fmt: u32, size: *mut u32, count: *mut u32, items: *mut PDH_FMT_COUNTERVALUE_ITEM_W) -> u32 { unsafe { (pdh().array)(c, fmt, size, count, items) } }
pub unsafe fn PdhCloseQuery(q: HANDLE) -> u32 { unsafe { (pdh().close)(q) } }
#[link(name = "advapi32")]
unsafe extern "system" {
    pub fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
}

pub const PROCESS_SET_QUOTA: u32 = 0x0100;
pub const PROCESS_SET_INFORMATION: u32 = 0x0200;
pub const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
pub const PROCESS_SUSPEND_RESUME: u32 = 0x0800;
pub const PROCESS_QUERY_LIMITED: u32 = 0x1000;
pub const PROCESS_VM_READ: u32 = 0x0010;

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

/// A process handle closed on drop.
pub struct Proc(pub HANDLE);
impl Proc {
    pub fn open(pid: u32, access: u32) -> Option<Proc> { let h = unsafe { OpenProcess(access, 0, pid) }; if h.is_null() { None } else { Some(Proc(h)) } }
}
impl Drop for Proc { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
