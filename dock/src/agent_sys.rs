//! The agent's system side (was OmegaBattery.cs): battery levels of wireless peripherals (Windows' Bluetooth battery
//! property + Compx 2.4G receivers and Logitech receivers over HID), ejectable drives, the Recycle Bin, monitor brightness over DDC/CI, the default
//! audio output and the habits that pick it per app, Windows notifications (+ the RAM/GPU engines' warnings).
//! Compx protocol from rajchauhan28/redragon-mouse-linux (MIT): feature report 0x08 [cmd] padded to 17 bytes, last byte
//! (0x55 - sum of bytes 0..15) & 0xFF; the reply comes on input report 0x09.
use crate::agent::{say, spawn, Device, Msg, Wake};
use crate::agent_win::{image_path, shell_open};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, HRESULT, HSTRING, IUnknown, PCWSTR};
use windows::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, RECT, TRUE};

fn wz(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
fn utf16z(b: &[u16]) -> String { String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]) }
fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn home() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()) }

mod k {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    pub struct Overlapped { pub internal: usize, pub internal_high: usize, pub offset: u32, pub offset_high: u32, pub event: isize }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateFileW(n: *const u16, access: u32, share: u32, sa: *const c_void, disp: u32, flags: u32, tmpl: isize) -> isize;
        pub fn CloseHandle(h: isize) -> i32;
        pub fn ReadFile(h: isize, b: *mut u8, n: u32, read: *mut u32, ov: *mut Overlapped) -> i32;
        pub fn WriteFile(h: isize, b: *const u8, n: u32, written: *mut u32, ov: *mut Overlapped) -> i32;
        pub fn CancelIoEx(h: isize, ov: *mut Overlapped) -> i32;
        pub fn GetOverlappedResult(h: isize, ov: *mut Overlapped, n: *mut u32, wait: i32) -> i32;
        pub fn CreateEventW(sa: *const c_void, manual: i32, init: i32, name: *const u16) -> isize;
        pub fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        pub fn GetLastError() -> u32;
        pub fn GetLogicalDrives() -> u32;
        pub fn GetDriveTypeW(root: *const u16) -> u32;
        pub fn GetVolumeInformationW(root: *const u16, name: *mut u16, n: u32, serial: *mut u32, maxlen: *mut u32, flags: *mut u32, fs: *mut u16, fsn: u32) -> i32;
        pub fn SetThreadErrorMode(new: u32, old: *mut u32) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn RegGetValueW(k: isize, sub: *const u16, val: *const u16, flags: u32, ty: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
        pub fn RegSetKeyValueW(k: isize, sub: *const u16, val: *const u16, ty: u32, data: *const c_void, len: u32) -> i32;
        pub fn RegDeleteKeyValueW(k: isize, sub: *const u16, val: *const u16) -> i32;
    }
    #[repr(C)]
    pub struct DevInfo { pub cb: u32, pub class: windows::core::GUID, pub inst: u32, pub reserved: usize }
    #[repr(C)]
    pub struct Iface { pub cb: u32, pub class: windows::core::GUID, pub flags: u32, pub reserved: usize }
    #[repr(C)]
    pub struct PropKey { pub fmtid: windows::core::GUID, pub pid: u32 }
    #[link(name = "setupapi")]
    unsafe extern "system" {
        pub fn SetupDiGetClassDevsW(g: *const windows::core::GUID, e: *const u16, w: isize, f: u32) -> isize;
        pub fn SetupDiEnumDeviceInfo(s: isize, i: u32, d: *mut DevInfo) -> i32;
        pub fn SetupDiDestroyDeviceInfoList(s: isize) -> i32;
        pub fn SetupDiGetDeviceInstanceIdW(s: isize, d: *mut DevInfo, b: *mut u16, n: u32, req: *mut u32) -> i32;
        pub fn SetupDiGetDevicePropertyW(s: isize, d: *mut DevInfo, k: *const PropKey, t: *mut u32, b: *mut u8, n: u32, req: *mut u32, f: u32) -> i32;
        pub fn SetupDiEnumDeviceInterfaces(s: isize, d: *mut DevInfo, g: *const windows::core::GUID, i: u32, x: *mut Iface) -> i32;
        pub fn SetupDiGetDeviceInterfaceDetailW(s: isize, x: *mut Iface, d: *mut u8, n: u32, req: *mut u32, di: *mut DevInfo) -> i32;
    }
}

// ---------- registry (HKCU) ----------

const HKCU: isize = 0x8000_0001u32 as i32 as isize;
pub fn reg_get_dword(sub: &str, val: &str) -> Option<u32> {
    let (mut v, mut len) = (0u32, 4u32);
    (unsafe { k::RegGetValueW(HKCU, wz(sub).as_ptr(), wz(val).as_ptr(), 0x10, std::ptr::null_mut(), &mut v as *mut _ as _, &mut len) } == 0).then_some(v)
}
pub fn reg_set_dword(sub: &str, val: &str, v: u32) { unsafe { k::RegSetKeyValueW(HKCU, wz(sub).as_ptr(), wz(val).as_ptr(), 4, &v as *const _ as _, 4); } }
pub fn reg_delete(sub: &str, val: &str) { unsafe { k::RegDeleteKeyValueW(HKCU, wz(sub).as_ptr(), wz(val).as_ptr()); } }
fn reg_set_sz(sub: &str, val: &str, v: &str) {
    let d = wz(v);
    unsafe { k::RegSetKeyValueW(HKCU, wz(sub).as_ptr(), wz(val).as_ptr(), 1, d.as_ptr() as _, (d.len() * 2) as u32); }
}

// ---------- batteries ----------

const fn key(g: u128, pid: u32) -> k::PropKey { k::PropKey { fmtid: GUID::from_u128(g), pid } }
const K_BATTERY: k::PropKey = key(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5, 2);
const K_FRIENDLY: k::PropKey = key(0xa45c254e_df1c_4efd_8020_67d146a850e0, 14);
const K_DESC: k::PropKey = key(0xa45c254e_df1c_4efd_8020_67d146a850e0, 2);
const K_CONTAINER: k::PropKey = key(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c, 2);
const K_BUSDESC: k::PropKey = key(0x540b947e_8b40_45bc_a8a2_6a0b894cbda2, 4);
const K_COD: k::PropKey = key(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a, 10);
const K_CONNECTED: k::PropKey = key(0x83DA6326_97A6_4088_9453_A1923F573B29, 15); // paired BT devices stay "present" when off

struct Dev { id: String, name: Option<String>, container: Option<String>, battery: Option<u8>, cod: u32, connected: Option<bool> }

/// a GUID as .NET's Guid.ToString() writes it (the dock's saved levels/aliases are keyed by it)
fn guid_str(b: &[u8]) -> Option<String> {
    let b: [u8; 16] = b.get(..16)?.try_into().ok()?;
    Some(format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]), u16::from_le_bytes([b[4], b[5]]), u16::from_le_bytes([b[6], b[7]]),
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    ))
}
fn dev_prop(set: isize, d: &mut k::DevInfo, key: &k::PropKey) -> Option<Vec<u8>> {
    let (mut t, mut req, mut buf) = (0u32, 0u32, vec![0u8; 512]);
    (unsafe { k::SetupDiGetDevicePropertyW(set, d, key, &mut t, buf.as_mut_ptr(), 512, &mut req, 0) } != 0).then(|| { buf.truncate(req as usize); buf })
}
fn dev_str(set: isize, d: &mut k::DevInfo, key: &k::PropKey) -> Option<String> {
    let b = dev_prop(set, d, key)?;
    Some(utf16z(&b.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect::<Vec<_>>())).filter(|s| !s.is_empty())
}
fn all_devices() -> Vec<Dev> {
    let mut list = vec![];
    unsafe {
        let set = k::SetupDiGetClassDevsW(std::ptr::null(), std::ptr::null(), 0, 0x2 | 0x4); // PRESENT | ALLCLASSES
        if set == -1 { return list; }
        for i in 0.. {
            let mut d = k::DevInfo { cb: size_of::<k::DevInfo>() as u32, class: GUID::zeroed(), inst: 0, reserved: 0 };
            if k::SetupDiEnumDeviceInfo(set, i, &mut d) == 0 { break; }
            let mut b = [0u16; 512];
            if k::SetupDiGetDeviceInstanceIdW(set, &mut d, b.as_mut_ptr(), 512, std::ptr::null_mut()) == 0 { continue; }
            let id = utf16z(&b);
            let compx = id.starts_with("USB\\VID_25A7");
            if !(id.starts_with("BTH") || compx) { continue; } // only what we need: cheap
            let mut dev = Dev { name: dev_str(set, &mut d, &K_FRIENDLY).or_else(|| dev_str(set, &mut d, &K_DESC)), container: None, battery: None, cod: 0, connected: None, id: String::new() };
            dev.battery = dev_prop(set, &mut d, &K_BATTERY).and_then(|b| b.first().copied());
            dev.container = dev_prop(set, &mut d, &K_CONTAINER).and_then(|b| guid_str(&b));
            dev.cod = dev_prop(set, &mut d, &K_COD).and_then(|b| Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?))).unwrap_or(0);
            if compx { dev.name = dev_str(set, &mut d, &K_BUSDESC).or(dev.name); }
            if id.starts_with("BTHENUM\\DEV_") || id.starts_with("BTHLE\\DEV_") { dev.connected = dev_prop(set, &mut d, &K_CONNECTED).and_then(|b| b.first().map(|&c| c != 0)); }
            dev.id = id;
            list.push(dev);
        }
        k::SetupDiDestroyDeviceInfoList(set);
    }
    list
}

pub fn kind(name: &str, cod: u32, ids: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.contains("mouse") || n.contains("mx ") { return "mouse"; }
    if n.contains("keyboard") || n.contains("keys") { return "keyboard"; }
    if ["controller", "gamepad", "xbox", "dualsense"].iter().any(|w| n.contains(w)) { return "gamepad"; }
    if n.contains("pen") || n.contains("stylus") { return "pen"; }
    let (major, minor) = ((cod >> 8) & 0x1F, (cod >> 6) & 0x3);
    match major {
        4 => "headphones",
        5 => match minor { 1 => "keyboard", 2 => "mouse", _ => "gamepad" },
        2 => "phone",
        _ if ["0000111E", "0000110B", "00001108"].iter().any(|u| ids.contains(u)) => "headphones",
        _ => "device",
    }
}
pub fn clean_name(n: Option<String>) -> String {
    let Some(n) = n else { return "Bluetooth device".into() };
    for suf in [" Hands-Free AG", " Hands-Free", " Stereo", " Avrcp Transport", "Transporte de Avrcp", " Audio"] {
        if n.len() >= suf.len() && n.is_char_boundary(n.len() - suf.len()) && n[n.len() - suf.len()..].eq_ignore_ascii_case(suf) { return n[..n.len() - suf.len()].trim().to_string(); }
    }
    n
}

/// Bluetooth: one entry per physical device (ContainerId), named after its main BTHENUM/BTHLE node; then Compx 2.4G
pub fn batteries() -> Vec<Device> {
    let devs = all_devices();
    let mut out = vec![];
    let mut seen = HashSet::new();
    for d in &devs {
        let (Some(b), Some(c)) = (d.battery, &d.container) else { continue };
        if b > 100 || !seen.insert(c.clone()) { continue; }
        let (mut name, mut ids, mut cod, mut conn) = (None, String::new(), 0, None::<bool>);
        for o in devs.iter().filter(|o| o.container.as_ref() == Some(c)) {
            ids += &o.id;
            ids.push(';');
            if o.cod != 0 { cod = o.cod; }
            if let Some(x) = o.connected { conn = Some(conn.unwrap_or(false) || x); }
            if name.is_none() && (o.id.starts_with("BTHENUM\\DEV_") || o.id.starts_with("BTHLE\\DEV_")) { name = o.name.clone(); }
        }
        let name = clean_name(name.or(d.name.clone()));
        // no connection info (old driver): assume connected, as before
        out.push(Device { id: format!("bt:{c}"), kind: kind(&name, cod, &ids.to_uppercase()).into(), name, level: Some(b), charging: false, online: conn.unwrap_or(true) });
    }
    let hid = hid_ifaces();
    compx(&devs, &hid, &mut out);
    logitech(&hid, &mut out);
    out
}

pub fn frame(cmd: u8) -> [u8; 17] {
    let mut p = [0u8; 17];
    p[0] = 0x08;
    p[1] = cmd;
    let s: u32 = p[..16].iter().map(|&b| b as u32).sum();
    p[16] = (0x55u32.wrapping_sub(s) & 0xFF) as u8;
    p
}
fn hid_handle(h: isize) -> HANDLE { HANDLE(h as *mut c_void) }
fn open(path: &str, access: u32, flags: u32) -> Option<isize> {
    let h = unsafe { k::CreateFileW(wz(path).as_ptr(), access, 3, std::ptr::null(), 3, flags, 0) };
    (h != -1).then_some(h)
}
/// one command to the receiver; the reply (report 0x09, same command, status 0) within 400 ms, 3 tries
fn compx_cmd(feat: &str, input: &str, cmd: u8) -> Option<[u8; 17]> {
    use windows::Win32::Devices::HumanInterfaceDevice::HidD_SetFeature;
    let fh = open(feat, 0xC000_0000, 0)?;
    let Some(ih) = open(input, 0xC000_0000, 0x4000_0000) else { unsafe { k::CloseHandle(fh); } return None };
    let ev = unsafe { k::CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    let f = frame(cmd);
    let mut got = None;
    'tries: for _ in 0..3 {
        if !unsafe { HidD_SetFeature(hid_handle(fh), f.as_ptr() as _, 17) }.as_bool() { break; }
        let end = Instant::now() + Duration::from_millis(400);
        while Instant::now() < end {
            let mut b = [0u8; 17];
            let mut ov = k::Overlapped { event: ev, ..Default::default() };
            let mut n = 0u32;
            unsafe {
                if k::ReadFile(ih, b.as_mut_ptr(), 17, &mut n, &mut ov) == 0 {
                    if k::GetLastError() != 997 { break 'tries; } // not ERROR_IO_PENDING
                    let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
                    if k::WaitForSingleObject(ev, left) != 0 {
                        k::CancelIoEx(ih, &mut ov);
                        k::GetOverlappedResult(ih, &mut ov, &mut n, 1);
                        break;
                    }
                    k::GetOverlappedResult(ih, &mut ov, &mut n, 0);
                }
            }
            if b[0] == 0x09 && b[1] == cmd && b[2] == 0 { got = Some(b); break 'tries; }
        }
    }
    unsafe { k::CloseHandle(ev); k::CloseHandle(ih); k::CloseHandle(fh); }
    got
}
/// A vendor HID interface of a wireless receiver (Compx 25A7, Logitech 046D): its path and report layout.
struct HidIf { path: String, page: u16, usage: u16, input: u16, output: u16, feature: u16 }
/// the HID interfaces of the receivers we read (only those vendors' devices are opened, attributes only)
fn hid_ifaces() -> Vec<HidIf> {
    use windows::Win32::Devices::HumanInterfaceDevice::*;
    let mut list = vec![];
    unsafe {
        let g = HidD_GetHidGuid();
        let set = k::SetupDiGetClassDevsW(&g, std::ptr::null(), 0, 0x12); // PRESENT | DEVICEINTERFACE
        if set == -1 { return list; }
        for i in 0.. {
            let mut x = k::Iface { cb: size_of::<k::Iface>() as u32, class: GUID::zeroed(), flags: 0, reserved: 0 };
            if k::SetupDiEnumDeviceInterfaces(set, std::ptr::null_mut(), &g, i, &mut x) == 0 { break; }
            let mut req = 0u32;
            k::SetupDiGetDeviceInterfaceDetailW(set, &mut x, std::ptr::null_mut(), 0, &mut req, std::ptr::null_mut());
            if req < 8 { continue; }
            let mut buf = vec![0u32; (req as usize).div_ceil(4)];
            buf[0] = 8; // cbSize of SP_DEVICE_INTERFACE_DETAIL_DATA_W on x64
            if k::SetupDiGetDeviceInterfaceDetailW(set, &mut x, buf.as_mut_ptr() as _, req, &mut req, std::ptr::null_mut()) == 0 { continue; }
            let units = std::slice::from_raw_parts((buf.as_ptr() as *const u16).add(2), (req as usize - 4) / 2);
            let path = utf16z(units);
            let lower = path.to_lowercase();
            if !(lower.contains("vid_25a7") || lower.contains("vid_046d")) { continue; }
            let Some(h) = open(&path, 0, 0) else { continue };
            let mut pp = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(hid_handle(h), &mut pp).as_bool() {
                let mut c = HIDP_CAPS::default();
                let _ = HidP_GetCaps(pp, &mut c);
                let _ = HidD_FreePreparsedData(pp);
                list.push(HidIf { path, page: c.UsagePage, usage: c.Usage, input: c.InputReportByteLength, output: c.OutputReportByteLength, feature: c.FeatureReportByteLength });
            }
            k::CloseHandle(h);
        }
        k::SetupDiDestroyDeviceInfoList(set);
    }
    list
}
fn compx(devs: &[Dev], hid: &[HidIf], out: &mut Vec<Device>) {
    let mut feat: Vec<(String, String)> = vec![];
    let mut input: HashMap<String, String> = HashMap::new();
    for i in hid.iter().filter(|i| i.path.to_lowercase().contains("vid_25a7")) {
        let seg: Vec<&str> = i.path.split('#').collect();
        if seg.len() < 3 { continue; }
        let s1 = seg[1];
        let base = s1.to_lowercase().find("&col").map_or(s1, |c| &s1[..c]);
        let inst: Vec<&str> = seg[2].split('&').collect();
        let key = format!("{base}|{}&{}", inst[0], inst.get(1).unwrap_or(&""));
        if i.page == 0xFF02 && i.feature == 17 { feat.push((key.clone(), i.path.clone())); }
        if i.page == 0xFF01 && i.input == 17 { input.insert(key, i.path.clone()); }
    }
    for (key, fpath) in feat {
        let Some(ipath) = input.get(&key) else { continue };
        let vidpid = key.split('|').next().unwrap_or("").to_lowercase(); // vid_25a7&pid_fa7b&mi_01
        let Some(pid) = vidpid.get(13..17).map(str::to_string) else { continue };
        let prefix = format!("USB\\VID_25A7&PID_{}\\", pid.to_uppercase());
        let name = devs.iter().rev().find(|d| d.id.starts_with(&prefix) && d.name.is_some()).and_then(|d| d.name.clone()).unwrap_or_else(|| "2.4G Mouse".into());
        let online = compx_cmd(&fpath, ipath, 0x03).is_some_and(|c| c[6] != 0);
        let (mut level, mut charging) = (None, false);
        if online {
            if let Some(p) = compx_cmd(&fpath, ipath, 0x04).filter(|p| p[6] <= 100) { level = Some(p[6]); charging = p[7] != 0; }
        }
        out.push(Device { id: format!("25a7:{pid}"), name, kind: "mouse".into(), level, charging, online });
    }
}

// ---------- Logitech receivers (Unifying, Lightspeed, Bolt) and Logitech devices on a cable: HID++ 2.0 ----------
// A Logitech mouse or keyboard behind its USB receiver tells its battery only over Logitech's own protocol, HID++, on the
// receiver's vendor interface (usage page FF00, long report 0x11 of 20 bytes): Windows never sees it, so the dock didn't
// either (2026-12-08: a friend's Logitech mouse showed nothing). Each feature is found by number through IRoot (feature 0):
// 0x1004 unified battery (%), 0x1000 battery status (%), 0x1001 battery voltage (mV, turned into % with the usual Li-ion
// curve); 0x0005 gives the name and the type. Device 0xFF is a device on its own cable/dongle, 1..6 the receiver's slots.
// A device asleep or switched off doesn't answer: skipped. Protocol as documented by Logitech and implemented by Solaar.

const LOGI_SW: u8 = 0x0B; // our software id: replies to our requests carry it back
pub fn hidpp_req(dev: u8, feat: u8, func: u8, params: &[u8]) -> [u8; 20] {
    let mut r = [0u8; 20];
    (r[0], r[1], r[2], r[3]) = (0x11, dev, feat, (func << 4) | LOGI_SW);
    for (i, b) in params.iter().take(16).enumerate() { r[4 + i] = *b; }
    r
}
#[derive(Debug, PartialEq)]
pub enum Reply { Ok([u8; 16]), Fail, Other }
/// what a long report read back says about `req`: its answer, its error, or something else (a notification, another app's)
pub fn hidpp_match(req: &[u8; 20], rep: &[u8]) -> Reply {
    if rep.len() < 20 || rep[0] != 0x11 || rep[1] != req[1] { return Reply::Other; }
    if rep[2] == 0xFF && rep[3] == req[2] && rep[4] == req[3] { return Reply::Fail; }
    if rep[2] == req[2] && rep[3] == req[3] { return Reply::Ok(rep[4..20].try_into().unwrap_or([0; 16])); }
    Reply::Other
}
/// battery voltage (mV) -> % along a Li-ion discharge curve (Solaar's table)
pub fn volt_pct(mv: u16) -> u8 {
    const CURVE: [(u16, u8); 13] = [(4186, 100), (4067, 90), (3989, 80), (3922, 70), (3859, 60), (3811, 50), (3778, 40), (3751, 30), (3717, 20), (3671, 10), (3646, 5), (3579, 2), (3500, 0)];
    if mv >= CURVE[0].0 { return 100; }
    for w in CURVE.windows(2) {
        let ((hv, hp), (lv, lp)) = (w[0], w[1]);
        if mv >= lv { return lp + ((mv - lv) as u32 * (hp - lp) as u32 / (hv - lv) as u32) as u8; }
    }
    0
}
/// one request on the receiver's long-report handle (opened overlapped), its reply within `ms`
fn hidpp(h: isize, ev: isize, req: [u8; 20], ms: u64) -> Option<[u8; 16]> {
    unsafe {
        let mut n = 0u32;
        let mut ov = k::Overlapped { event: ev, ..Default::default() };
        if k::WriteFile(h, req.as_ptr(), 20, &mut n, &mut ov) == 0 {
            if k::GetLastError() != 997 { return None; } // not ERROR_IO_PENDING
            if k::WaitForSingleObject(ev, 200) != 0 { k::CancelIoEx(h, &mut ov); k::GetOverlappedResult(h, &mut ov, &mut n, 1); return None; }
            if k::GetOverlappedResult(h, &mut ov, &mut n, 0) == 0 { return None; }
        }
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            let mut b = [0u8; 20];
            let mut ov = k::Overlapped { event: ev, ..Default::default() };
            if k::ReadFile(h, b.as_mut_ptr(), 20, &mut n, &mut ov) == 0 {
                if k::GetLastError() != 997 { return None; }
                let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
                if k::WaitForSingleObject(ev, left) != 0 { k::CancelIoEx(h, &mut ov); k::GetOverlappedResult(h, &mut ov, &mut n, 1); return None; }
                k::GetOverlappedResult(h, &mut ov, &mut n, 0);
            }
            match hidpp_match(&req, &b) { Reply::Ok(p) => return Some(p), Reply::Fail => return None, Reply::Other => {} }
        }
        None
    }
}
/// what is known about a device on a receiver slot: its name, type and which battery feature it has (asked once)
#[derive(Clone)]
struct Logi { name: String, kind: &'static str, batt: (u16, u8) }
static LOGI: LazyLock<Mutex<HashMap<String, Logi>>> = LazyLock::new(Default::default);
fn logi_probe(h: isize, ev: isize, dev: u8) -> Option<Logi> {
    // a ping first (IRoot getProtocolVersion): an empty slot, a sleeping device or the receiver itself (HID++ 1.0, it
    // answers on the short report we don't read) costs one short wait, not one per feature
    hidpp(h, ev, hidpp_req(dev, 0, 1, &[0, 0, 0x5A]), 80)?;
    let feature = |id: u16| hidpp(h, ev, hidpp_req(dev, 0, 0, &[(id >> 8) as u8, id as u8]), 150).map(|p| p[0]).filter(|&i| i != 0);
    let batt = [0x1004u16, 0x1000, 0x1001].into_iter().find_map(|id| feature(id).map(|i| (id, i)))?;
    let (mut name, mut ty) = (String::new(), 0xFFu8);
    if let Some(f) = feature(0x0005) {
        let len = hidpp(h, ev, hidpp_req(dev, f, 0, &[]), 200).map_or(0, |p| p[0] as usize).min(48);
        let mut b = vec![];
        while b.len() < len {
            let Some(p) = hidpp(h, ev, hidpp_req(dev, f, 1, &[b.len() as u8]), 200) else { break };
            b.extend(p.iter().take(len - b.len()));
        }
        name = String::from_utf8_lossy(&b).trim_matches(char::from(0)).trim().to_string();
        ty = hidpp(h, ev, hidpp_req(dev, f, 2, &[]), 200).map_or(0xFF, |p| p[0]);
    }
    if name.is_empty() { name = "Logitech".into(); }
    let kind = match ty { 0 => "keyboard", 3..=5 => "mouse", 8 => "headphones", 11 | 12 => "gamepad", _ => kind(&name, 0, "") };
    Some(Logi { name, kind, batt })
}
/// (level %, charging) from the device's battery feature
fn logi_level(h: isize, ev: isize, dev: u8, (id, f): (u16, u8)) -> Option<(u8, bool)> {
    let p = hidpp(h, ev, hidpp_req(dev, f, if id == 0x1004 { 1 } else { 0 }, &[]), 300)?;
    match id {
        0x1004 => Some((p[0].min(100), matches!(p[2], 1..=3))),
        0x1000 => (p[0] > 0).then(|| (p[0].min(100), matches!(p[2], 1..=4))),
        _ => Some((volt_pct(u16::from_be_bytes([p[0], p[1]])), p[2] & 0x80 != 0)),
    }
}
fn logitech(hid: &[HidIf], out: &mut Vec<Device>) {
    for i in hid.iter().filter(|i| i.page == 0xFF00 && i.usage == 2 && i.output == 20 && i.path.to_lowercase().contains("vid_046d")) {
        let Some(h) = open(&i.path, 0xC000_0000, 0x4000_0000) else { continue };
        let ev = unsafe { k::CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        let lower = i.path.to_lowercase();
        let pid = lower.find("pid_").and_then(|p| lower.get(p + 4..p + 8)).unwrap_or("0000").to_string();
        // 0xFF: a device on its own cable or dongle; a receiver doesn't answer it as a device, then its slots are asked
        for dev in [0xFFu8, 1, 2, 3, 4, 5, 6] {
            let key = format!("{}|{dev}", i.path);
            let known = lock(&LOGI).get(&key).cloned();
            let Some(d) = known.or_else(|| logi_probe(h, ev, dev)) else { continue };
            lock(&LOGI).insert(key, d.clone());
            let lv = logi_level(h, ev, dev, d.batt);
            out.push(Device { id: format!("logi:{pid}:{dev}"), name: d.name, kind: d.kind.into(), level: lv.map(|l| l.0), charging: lv.is_some_and(|l| l.1), online: lv.is_some() });
            if dev == 0xFF { break; } // a device on its own: no slots behind it
        }
        unsafe { k::CloseHandle(ev); k::CloseHandle(h); }
    }
}

// ---------- drives ----------
// GetLogicalDrives() is a bitmask compared once a second: free. Network and optical drives are ignored.

#[derive(Default)]
struct Drives { mask: u32, known: bool, labels: HashMap<char, Option<String>>, ejectable: HashSet<char> }
static DR: LazyLock<Mutex<Drives>> = LazyLock::new(Default::default);
fn root(l: char) -> Vec<u16> { wz(&format!("{l}:\\")) }
fn drive_type(l: char) -> u32 { unsafe { k::GetDriveTypeW(root(l).as_ptr()) } } // 2 removable, 3 fixed: no media access
fn present(l: char) -> bool { (unsafe { k::GetLogicalDrives() } >> (l as u32 - 'A' as u32)) & 1 != 0 }
pub fn check_drives() {
    let m = unsafe { k::GetLogicalDrives() };
    let mut d = DR.lock().unwrap_or_else(|e| e.into_inner());
    let letters = |mask: u32| (0..26u32).filter(move |i| mask >> i & 1 != 0).map(|i| (b'A' + i as u8) as char);
    if !d.known {
        d.known = true;
        d.mask = m;
        for l in letters(m) {
            let t = drive_type(l);
            if t != 2 && t != 3 { continue; }
            d.labels.insert(l, None);
            if t == 2 { announce(l); } // the eject button needs it
        }
        return;
    }
    if m == d.mask { return; }
    let (added, removed) = (m & !d.mask, d.mask & !m);
    d.mask = m;
    for l in letters(added) { announce(l); }
    for l in letters(removed) {
        d.ejectable.remove(&l);
        if let Some(label) = d.labels.remove(&l) { say(Msg::Drive { letter: l, label: label.unwrap_or_default(), added: false }); }
    }
}
fn announce(l: char) {
    spawn("agent-drive", move || {
        unsafe { k::SetThreadErrorMode(1, std::ptr::null_mut()); } // SEM_FAILCRITICALERRORS: never Windows' "insert a disk"
        for _ in 0..16 { // a freshly mounted volume can take a few seconds to become readable
            let t = drive_type(l);
            if (t != 2 && t != 3) || !present(l) { return; }
            let mut name = [0u16; 261];
            let ready = unsafe { k::GetVolumeInformationW(root(l).as_ptr(), name.as_mut_ptr(), 261, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0) } != 0;
            if ready {
                let label = utf16z(&name);
                let mut d = DR.lock().unwrap_or_else(|e| e.into_inner());
                if !present(l) { return; } // pulled meanwhile: announcing it would leave a ghost
                d.labels.insert(l, Some(label.clone()));
                d.ejectable.insert(l);
                say(Msg::Drive { letter: l, label, added: true });
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}
/// "Eject" through the shell (Explorer's own verb: flushes, and shows Windows' dialog if files are open)
pub fn eject(l: char) {
    if !lock(&DR).ejectable.contains(&l) { return; }
    spawn("agent-eject", move || unsafe {
        use windows::Win32::UI::Shell::*;
        crate::agent_win::com_init(true);
        let (verb, file) = (wz("eject"), root(l));
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC, lpVerb: PCWSTR(verb.as_ptr()), lpFile: PCWSTR(file.as_ptr()), nShow: 1, ..Default::default() };
        let _ = ShellExecuteExW(&mut i);
    });
}
/// only drives the agent tracks (never an arbitrary path)
pub fn open_drive(l: char) {
    if lock(&DR).labels.contains_key(&l) { shell_open("explorer.exe", Some(&format!("{l}:\\")), None); }
}

// ---------- Recycle Bin ----------

static TRASH: AtomicI32 = AtomicI32::new(-1); // -1 unknown, 0 empty, 1 full
pub fn trash_resend() { TRASH.store(-1, Relaxed); }
pub fn check_trash() {
    use windows::Win32::UI::Shell::*;
    let mut q = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    if unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut q) }.is_err() { return; }
    let now = (q.i64NumItems > 0) as i32;
    if TRASH.swap(now, Relaxed) != now { say(Msg::Trash(now == 1)); }
}
/// flags 0: Windows asks "are you sure"
pub fn trash_empty() {
    if TRASH.load(Relaxed) == 1 { unsafe { let _ = windows::Win32::UI::Shell::SHEmptyRecycleBinW(HWND::default(), PCWSTR::null(), 0); } }
    check_trash();
}
/// "trash <path>": a file or folder dropped on the bin goes to the Recycle Bin (recoverable), never deleted for good
pub fn trash_path(path: &str) {
    use windows::Win32::UI::Shell::*;
    if !std::path::Path::new(path).exists() { return; }
    let from: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0 as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut op); } // in use / cancelled: Windows shows its own error
    check_trash();
}

// ---------- brightness (DDC/CI): ~60 ms per call, so a worker applies only the latest value (wheel steps coalesce) ----------

static BR_TARGET: AtomicI32 = AtomicI32::new(-1);
static BR_QUERY: AtomicBool = AtomicBool::new(false);
static BR_WAKE: Wake = Wake::new();
static BR_START: Once = Once::new();
pub fn brightness_cmd(a: &str) {
    if a == "?" { BR_QUERY.store(true, Relaxed); } else {
        let Ok(v) = a.trim().parse::<i32>() else { return };
        if !(0..=100).contains(&v) { return; }
        BR_TARGET.store(v, Relaxed);
    }
    BR_START.call_once(|| spawn("agent-bright", brightness_loop));
    BR_WAKE.set();
}
fn brightness_loop() {
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    unsafe extern "system" fn each(hm: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        let (target, got) = unsafe { &mut *(l.0 as *mut (i32, i32)) };
        unsafe {
            let mut n = 0u32;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(hm, &mut n).is_err() || n == 0 { return TRUE; }
            let mut a = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(hm, &mut a).is_err() { return TRUE; }
            for m in &a {
                let (mut mn, mut cu, mut mx) = (0u32, 0u32, 0u32);
                if GetMonitorBrightness(m.hPhysicalMonitor, &mut mn, &mut cu, &mut mx) == 0 || mx <= mn { continue; }
                if *target >= 0 {
                    cu = mn + ((mx - mn) as f32 * *target as f32 / 100.0).round() as u32;
                    if SetMonitorBrightness(m.hPhysicalMonitor, cu) == 0 { continue; }
                }
                if *got < 0 { *got = ((cu - mn) as f32 * 100.0 / (mx - mn) as f32).round() as i32; }
            }
            let _ = DestroyPhysicalMonitors(&a);
        }
        TRUE
    }
    loop {
        BR_WAKE.wait(60_000);
        let (target, q) = (BR_TARGET.swap(-1, Relaxed), BR_QUERY.swap(false, Relaxed));
        if target < 0 && !q { continue; }
        let mut ctx = (target, -1i32);
        unsafe { let _ = EnumDisplayMonitors(HDC::default(), None, Some(each), LPARAM(&mut ctx as *mut _ as isize)); }
        say(Msg::Brightness((ctx.1 >= 0).then(|| ctx.1.min(100) as u8)));
        std::thread::sleep(Duration::from_millis(50)); // monitors need a breather between DDC writes
    }
}

// ---------- audio output ----------

thread_local! { static ENUMERATOR: Option<windows::Win32::Media::Audio::IMMDeviceEnumerator> = unsafe { windows::Win32::System::Com::CoCreateInstance(&windows::Win32::Media::Audio::MMDeviceEnumerator, None, windows::Win32::System::Com::CLSCTX_ALL) }.ok(); }
/// Default output through IPolicyConfig (undocumented but stable since Windows 7; what EarTrumpet / SoundSwitch use).
/// Only an existing, active playback endpoint is accepted.
pub fn set_audio_output(id: &str) -> bool {
    use windows::Win32::Media::Audio::*;
    const CLSID_POLICY: GUID = GUID::from_u128(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9);
    const IID_POLICY: GUID = GUID::from_u128(0xF8679F50_850A_41CF_9C72_430F290290C8);
    let w = HSTRING::from(id);
    let ok_dev = ENUMERATOR.with(|e| {
        let Some(e) = e else { return false };
        unsafe {
            let Ok(d) = e.GetDevice(&w) else { return false };
            d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE) && d.cast::<IMMEndpoint>().and_then(|ep| ep.GetDataFlow()).is_ok_and(|f| f == eRender)
        }
    });
    if !ok_dev { return false; }
    unsafe {
        let Ok(unk) = windows::Win32::System::Com::CoCreateInstance::<_, IUnknown>(&CLSID_POLICY, None, windows::Win32::System::Com::CLSCTX_ALL) else { return false };
        let mut p = std::ptr::null_mut();
        if unk.query(&IID_POLICY, &mut p).is_err() || p.is_null() { return false; }
        // vtable: IUnknown (3), 10 methods, then SetDefaultEndpoint(id, role)
        let vt = *(p as *const *const usize);
        let set: extern "system" fn(*mut c_void, PCWSTR, u32) -> HRESULT = std::mem::transmute(*vt.add(13));
        let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vt.add(2));
        let mut ok = true;
        for role in 0..3 { ok &= set(p, PCWSTR(w.as_ptr()), role).is_ok(); } // console, multimedia, communications
        release(p);
        ok
    }
}
fn default_render_id() -> Option<String> {
    use windows::Win32::Media::Audio::*;
    ENUMERATOR.with(|e| unsafe {
        let id = e.as_ref()?.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?.GetId().ok()?;
        let s = id.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(id.0 as _));
        s
    })
}

// ---------- intent engine: learns which audio output you pick for each app, then picks it for you ----------
// Observation = you change the default output while app X is the last real app in front. Rule = X has >= 3 observations
// and one device holds >= 80% of them (switching back and forth never makes a rule). When X comes to the front with another
// output active, it switches (once per 20 min per app); "habitundo" puts it back and counts twice against the rule.
// Local only: %USERPROFILE%\.omega\habits.txt ("app|device|count").

#[derive(Default)]
pub struct Habits { seen: HashMap<String, Vec<(String, i32)>> }
impl Habits {
    pub fn observe(&mut self, app: &str, dev: &str, w: i32) {
        let m = self.seen.entry(app.to_lowercase()).or_default();
        match m.iter_mut().find(|(d, _)| d == dev) {
            Some(e) => e.1 = (e.1 + w).max(0),
            None => m.push((dev.to_string(), w.max(0))),
        }
    }
    pub fn rule_for(&self, app: &str) -> Option<String> {
        let m = self.seen.get(&app.to_lowercase())?;
        let total: i32 = m.iter().map(|d| d.1).sum();
        let (mut best, mut top) = (None, 0);
        for (d, c) in m { if *c > top { top = *c; best = Some(d.clone()); } }
        (top >= 3 && top * 5 >= total * 4).then_some(best).flatten()
    }
    pub fn parse(text: &str) -> Habits {
        let mut h = Habits::default();
        for l in text.lines() {
            let a: Vec<&str> = l.split('|').collect();
            if let (3, Some(c)) = (a.len(), a.get(2).and_then(|c| c.trim().parse().ok())) { h.observe(a[0], a[1], c); }
        }
        h
    }
    pub fn text(&self) -> String {
        self.seen.iter().flat_map(|(app, m)| m.iter().filter(|d| d.1 > 0).map(move |(d, c)| format!("{app}|{d}|{c}\r\n"))).collect()
    }
}
#[derive(Default)]
struct HabitState { habits_at: Option<std::time::SystemTime>, habits: Option<Habits>, fg_app: String, last_dev: Option<String>, auto: Option<(String, String, String, Instant)>, quiet_until: Option<Instant>, last_auto: HashMap<String, Instant> }
static HB: LazyLock<Mutex<HabitState>> = LazyLock::new(Default::default);
fn habits_file() -> PathBuf { home().join(r".omega\habits.txt") }
fn save_habits(h: &Habits) { let _ = std::fs::create_dir_all(home().join(".omega")); let _ = std::fs::write(habits_file(), h.text()); }
const NOT_AN_APP: [&str; 13] = ["zebar", "msedgewebview2", "omega-battery", "omega-dock", "explorer", "applicationframehost", "searchhost", "startmenuexperiencehost", "shellexperiencehost", "textinputhost", "lockapp", "dwm", "systemsettings"];
fn real_foreground_app() -> Option<String> {
    let h = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    let mut pid = 0;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(h, Some(&mut pid)); }
    let path = image_path(pid);
    let name = std::path::Path::new(&path).file_stem()?.to_string_lossy().into_owned();
    (!path.is_empty() && !NOT_AN_APP.contains(&name.as_str())).then_some(name)
}
pub fn habit_tick() {
    if !crate::settings::flag("/audio/habits", true) { return; } // switched off in the panel: no learning, no switching
    let mut s = lock(&HB);
    // re-read when the file changes (the panel deletes habits there)
    let at = std::fs::metadata(habits_file()).and_then(|m| m.modified()).ok();
    if s.habits.is_none() || at != s.habits_at { s.habits = Some(Habits::parse(&std::fs::read_to_string(habits_file()).unwrap_or_default())); s.habits_at = at; }
    let Some(dev) = default_render_id() else { return };
    if s.last_dev.is_none() { s.last_dev = Some(dev.clone()); }
    if let Some(app) = real_foreground_app() {
        if !app.eq_ignore_ascii_case(&s.fg_app) {
            s.fg_app = app.clone();
            let want = s.habits.as_ref().and_then(|h| h.rule_for(&app));
            let recent = s.last_auto.get(&app.to_lowercase()).is_some_and(|t| t.elapsed() < Duration::from_secs(20 * 60));
            if let Some(want) = want.filter(|w| *w != dev && !recent) {
                if set_audio_output(&want) { // that device isn't plugged in / active: nothing happens
                    s.last_auto.insert(app.to_lowercase(), Instant::now());
                    s.quiet_until = Some(Instant::now() + Duration::from_secs(3));
                    s.auto = Some((app, want.clone(), dev, Instant::now()));
                    s.last_dev = Some(want);
                    return;
                }
            }
        }
    }
    if s.last_dev.as_deref() == Some(dev.as_str()) { return; }
    s.last_dev = Some(dev.clone());
    if s.quiet_until.is_some_and(|t| Instant::now() < t) || s.fg_app.is_empty() { return; } // our own switch echoing back
    let app = s.fg_app.clone();
    if let Some(h) = s.habits.as_mut() { h.observe(&app, &dev, 1); save_habits(h); }
}
pub fn habit_undo() {
    let mut s = lock(&HB);
    let Some((app, to, from, at)) = s.auto.clone() else { return };
    if at.elapsed() > Duration::from_secs(600) || !set_audio_output(&from) { return; }
    s.quiet_until = Some(Instant::now() + Duration::from_secs(3));
    s.last_dev = Some(from.clone());
    if let Some(h) = s.habits.as_mut() { h.observe(&app, &to, -2); h.observe(&app, &from, 1); save_habits(h); }
    s.auto = None;
}

// ---------- Windows notifications: an unpackaged app gets toasts through an AppUserModelId registered under
// HKCU\Software\Classes\AppUserModelId (name + icon); no shortcut needed ----------

const TOAST_ID: &str = "OmegaWin.Dock";
pub fn toast_register() {
    let sub = format!(r"Software\Classes\AppUserModelId\{TOAST_ID}");
    reg_set_sz(&sub, "DisplayName", "Omega");
    // shortcut: the Ω icon was drawn once by the C# agent; without it Windows shows a generic icon
    let icon = home().join(r".omega\omega-toast.png");
    if icon.exists() { reg_set_sz(&sub, "IconUri", &icon.to_string_lossy()); }
}
fn clean(v: &str, max: usize) -> String { v.chars().filter(|&c| c >= ' ').collect::<String>().trim().chars().take(max).collect() }
static TOAST_AT: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);
pub fn toast(title: &str, body: &str) {
    use windows::Data::Xml::Dom::*;
    use windows::UI::Notifications::*;
    let (title, body) = (clean(title, 120), clean(body, 240));
    if title.is_empty() { return; }
    {
        let mut at = lock(&TOAST_AT);
        if at.get(&title).is_some_and(|t| t.elapsed() < Duration::from_secs(600)) { return; } // the same alert at most every 10 min
        at.insert(title.clone(), Instant::now());
    }
    let show = || -> windows::core::Result<()> {
        let xml = ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
        let t = xml.GetElementsByTagName(&HSTRING::from("text"))?;
        t.Item(0)?.AppendChild(&xml.CreateTextNode(&HSTRING::from(title.as_str()))?.cast::<IXmlNode>()?)?;
        t.Item(1)?.AppendChild(&xml.CreateTextNode(&HSTRING::from(body.as_str()))?.cast::<IXmlNode>()?)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(TOAST_ID))?.Show(&ToastNotification::CreateToastNotification(&xml)?)
    };
    if let Err(e) = show() { crate::log(&format!("toast: {e}")); }
}

/// RAM / GPU engines write alerts to %USERPROFILE%\.omega\<kind>\events.jsonl; warnings and errors become toasts. Update
/// news (the RAM engine's updater and the installer's --update, in ~\.omega\app\events.jsonl) become toasts at any level.
/// Returns (title, text, is an update event).
pub fn parse_event(line: &str) -> Option<(String, String, bool)> {
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str());
    let update = s("type")? == "update";
    (update || (matches!(s("type")?, "gpu" | "ram") && matches!(s("level")?, "warn" | "error")))
        .then(|| (s("title").unwrap_or("").to_string(), s("sub").unwrap_or("").to_string(), update))
}
static EV_OFF: LazyLock<Mutex<Option<HashMap<PathBuf, u64>>>> = LazyLock::new(Default::default);
pub fn check_events() {
    let files: Vec<PathBuf> = ["gpu", "ram", "app"].iter().map(|k| home().join(".omega").join(k).join("events.jsonl")).collect();
    let len = |f: &PathBuf| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
    let mut g = lock(&EV_OFF);
    let off = g.get_or_insert_with(|| files.iter().map(|f| (f.clone(), len(f))).collect()); // only events from now on
    for f in &files {
        let (n, o) = (len(f), off.get(f).copied().unwrap_or(0));
        let o = if n < o { 0 } else { o }; // rotated
        if n == o { off.insert(f.clone(), o); continue; }
        let Ok(bytes) = std::fs::read(f) else { continue };
        let new = bytes.get(o as usize..).unwrap_or(&[]);
        let Some(end) = new.iter().rposition(|&b| b == b'\n') else { continue }; // wait for a complete line
        off.insert(f.clone(), o + end as u64 + 1);
        for line in String::from_utf8_lossy(&new[..end]).lines() {
            if let Some((t, s, update)) = parse_event(line) {
                if crate::settings::flag(if update { "/notify/updates" } else { "/notify/engine_alerts" }, true) { toast(&t, &s); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compx_frames() {
        let f = frame(0x04);
        assert_eq!((f[0], f[1], f[16]), (0x08, 0x04, 0x49));
        assert_eq!(frame(0x03)[16], 0x4A);
    }
    #[test]
    fn logitech_hidpp() {
        let req = hidpp_req(1, 0, 0, &[0x10, 0x04]);
        assert_eq!(&req[..6], &[0x11, 1, 0, 0x0B, 0x10, 0x04]);
        let mut ok = [0u8; 20];
        ok[..5].copy_from_slice(&[0x11, 1, 0, 0x0B, 7]);
        assert_eq!(hidpp_match(&req, &ok), Reply::Ok([7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        let mut err = [0u8; 20];
        err[..6].copy_from_slice(&[0x11, 1, 0xFF, 0, 0x0B, 5]);
        assert_eq!(hidpp_match(&req, &err), Reply::Fail);
        let mut other = ok;
        other[1] = 2; // another slot
        assert_eq!(hidpp_match(&req, &other), Reply::Other);
        other = ok;
        other[3] = 0x01; // another app's software id
        assert_eq!(hidpp_match(&req, &other), Reply::Other);
        assert_eq!((volt_pct(4200), volt_pct(3811), volt_pct(3400)), (100, 50, 0));
        assert_eq!(volt_pct(3835), 55); // halfway between 3811 (50) and 3859 (60)
    }
    #[test]
    fn kinds_and_names() {
        assert_eq!(kind("QCY H4", 0x240404, ""), "headphones");
        assert_eq!(kind("MX Master 3", 0, ""), "mouse");
        assert_eq!(kind("x", 0x2540, ""), "keyboard");
        assert_eq!(clean_name(Some("QCY H4 Hands-Free AG".into())), "QCY H4");
        assert_eq!(clean_name(None), "Bluetooth device");
        assert_eq!(guid_str(&[0x78, 0x56, 0x34, 0x12, 0x34, 0x12, 0x78, 0x56, 1, 2, 3, 4, 5, 6, 7, 8]).unwrap(), "12345678-1234-5678-0102-030405060708");
    }
    #[test]
    fn intent_engine() {
        let mut hb = Habits::default();
        hb.observe("valorant", "H", 1);
        hb.observe("valorant", "H", 1);
        assert_eq!(hb.rule_for("valorant"), None); // 2 times: not yet
        hb.observe("valorant", "H", 1);
        assert_eq!(hb.rule_for("valorant").as_deref(), Some("H")); // 3 times: learned
        hb.observe("valorant", "M", 1);
        assert_eq!(hb.rule_for("valorant"), None); // 75%: unsure
        for d in ["H", "M", "H", "M", "H", "M"] { hb.observe("opera", d, 1); }
        assert_eq!(hb.rule_for("opera"), None); // back and forth
        hb.observe("valorant", "H", 2);
        hb.observe("valorant", "H", -2);
        assert_eq!(hb.rule_for("valorant"), None); // an undo unlearns
        let mut hs = Habits::default();
        for _ in 0..3 { hs.observe("Spotify", "{0.0.0.00000000}.{x}", 1); }
        assert_eq!(Habits::parse(&hs.text()).rule_for("spotify").as_deref(), Some("{0.0.0.00000000}.{x}"));
    }
    #[test]
    fn engine_events_become_toasts_only_when_warn_or_error() {
        assert_eq!(parse_event(r#"{"type":"ram","level":"warn","title":"Memória comprometida em 92%","sub":"salve seu trabalho"}"#), Some(("Memória comprometida em 92%".into(), "salve seu trabalho".into(), false)));
        assert_eq!(parse_event(r#"{"type":"ram","level":"info","title":"x","sub":"y"}"#), None);
        assert_eq!(parse_event(r#"{"type":"update","level":"info","title":"Omega 1.0.3 disponível","sub":"Baixando"}"#), Some(("Omega 1.0.3 disponível".into(), "Baixando".into(), true)), "update news at any level");
        assert_eq!(clean(" a\tb\n ", 120), "ab");
    }
    #[test]
    fn live_devices_and_trash() {
        crate::agent_win::com_init(false);
        let b = batteries();
        eprintln!("batteries: {b:?}");
        let mut q = windows::Win32::UI::Shell::SHQUERYRBINFO { cbSize: size_of::<windows::Win32::UI::Shell::SHQUERYRBINFO>() as u32, ..Default::default() };
        assert!(unsafe { windows::Win32::UI::Shell::SHQueryRecycleBinW(PCWSTR::null(), &mut q) }.is_ok());
        eprintln!("trash items: {}, default output: {:?}", q.i64NumItems, default_render_id());
    }
}
