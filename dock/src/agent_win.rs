//! The agent's window side (was battery/Dock.cs + the chrome/perf parts of OmegaBattery.cs):
//!   - apps: the taskbar's pin folder + open windows by Alt+Tab rules, grouped by AppUserModelID (what the taskbar groups
//!     by) or exe path; the shell's own 64 px icons; rescanned on window events (30 s safety net);
//!   - chrome: "a maximized app is in front" and "full screen", on window events + once a second;
//!   - performance mode: a game in front switches Windows' animations/transparency off (saved first, restored after);
//!   - the commands (activate, launch, menu + jump lists, pin, order, previews...);
//!   - one "agent-ui" thread with a message loop: WinEvent hooks (out of context: nothing injected anywhere), the shell
//!     hook (taskbar flash), device arrival, Win+1..9 (no hook at all while a game is in front), the DWM preview window.
//! Process paths come from the kernel's record (NtQuerySystemInformation 0x58): no handle is opened on games/anti-cheat.
use crate::agent::{now_ms, say, spawn, App, Msg, Wake, DEV_DUE};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, QueryDosDeviceW, VerQueryValueW};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

// ---------- small helpers ----------

pub fn com_init(sta: bool) { unsafe { let _ = CoInitializeEx(None, if sta { COINIT_APARTMENTTHREADED } else { COINIT_MULTITHREADED }); } }
fn hs(s: &str) -> HSTRING { HSTRING::from(s) }
fn hw(v: i64) -> HWND { HWND(v as isize as *mut c_void) }
fn hv(h: HWND) -> i64 { h.0 as isize as i64 }
fn utf16z(b: &[u16]) -> String { String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]) }
fn class_of(h: HWND) -> String { let mut b = [0u16; 64]; let n = unsafe { GetClassNameW(h, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }
fn title_of(h: HWND) -> String { let mut b = [0u16; 256]; let n = unsafe { GetWindowTextW(h, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }
fn pid_of(h: HWND) -> u32 { let mut p = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut p)); } p }
fn cloaked(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as _, 4).is_ok() && c != 0 }
}
fn ex_style(h: HWND) -> u32 { unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 } }
fn stem(p: &str) -> String { Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() }
fn home() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()) }
fn appdata() -> PathBuf { PathBuf::from(std::env::var("APPDATA").unwrap_or_default()) }

/// EnumWindows with a closure (false stops)
fn enum_windows(mut f: impl FnMut(HWND) -> bool) {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let f = unsafe { &mut *(l.0 as *mut &mut dyn FnMut(HWND) -> bool) };
        BOOL(f(h) as i32)
    }
    let mut d: &mut dyn FnMut(HWND) -> bool = &mut f;
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(&mut d as *mut _ as isize)); }
}

/// The process image as the kernel recorded it (lowercase NT path, \device\harddiskvolume3\...), no handle opened;
/// "" when unknown. One syscall: cheap, and never stale on a recycled pid.
pub fn image_path(pid: u32) -> String {
    #[repr(C)]
    struct Info { pid: usize, len: u16, max: u16, buf: *mut u16 }
    if pid == 0 { return String::new(); }
    let mut buf = vec![0u16; 1024];
    let mut i = Info { pid: pid as usize, len: 0, max: 2048, buf: buf.as_mut_ptr() };
    let mut ret = 0;
    let ok = unsafe { NtQuerySystemInformation(0x58, &mut i as *mut _ as _, size_of::<Info>() as u32, &mut ret) } == 0;
    if !ok { return String::new(); }
    String::from_utf16_lossy(&buf[..(i.len as usize / 2).min(1024)]).to_lowercase()
}
/// \device\harddiskvolume3\x -> c:\x
fn dos_path(dev: &str) -> String {
    static MAP: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
        let mut m = Vec::new();
        for c in b'A'..=b'Z' {
            let mut b = [0u16; 260];
            let n = unsafe { QueryDosDeviceW(&hs(&format!("{}:", c as char)), Some(&mut b)) };
            if n > 0 { m.push((utf16z(&b).to_lowercase(), format!("{}:", c as char))); }
        }
        m
    });
    for (d, l) in MAP.iter() {
        if let Some(rest) = dev.strip_prefix(d.as_str()) { if rest.starts_with('\\') { return format!("{l}{rest}"); } }
    }
    dev.to_string()
}

// ---------- property stores ----------

const PK_AUMID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
const PK_TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };
const PK_TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };
fn prop(ps: &IPropertyStore, k: &PROPERTYKEY) -> Option<String> {
    let s = unsafe { ps.GetValue(k) }.ok()?.to_string();
    (!s.is_empty()).then_some(s)
}
fn file_props(path: &str, keys: &[&PROPERTYKEY]) -> Vec<Option<String>> {
    let ps: Option<IPropertyStore> = unsafe { SHGetPropertyStoreFromParsingName(&hs(path), None::<&IBindCtx>, GPS_DEFAULT) }.ok();
    keys.iter().map(|k| ps.as_ref().and_then(|ps| prop(ps, k))).collect()
}
fn window_aumid(h: HWND) -> Option<String> {
    let ps: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(h) }.ok()?;
    prop(&ps, &PK_AUMID)
}

// ---------- names and icons ----------

/// FileDescription of an exe ("Opera GX Internet Browser"), else its file name
fn file_description(exe: &str) -> Option<String> {
    unsafe {
        let p = hs(exe);
        let size = GetFileVersionInfoSizeW(&p, None);
        if size == 0 { return None; }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&p, 0, size, data.as_mut_ptr() as _).ok()?;
        let query = |sub: &str| -> Option<(*mut c_void, u32)> {
            let (mut out, mut len) = (std::ptr::null_mut(), 0u32);
            VerQueryValueW(data.as_ptr() as _, &hs(sub), &mut out, &mut len).as_bool().then_some((out, len)).filter(|(o, l)| !o.is_null() && *l > 0)
        };
        let mut langs = vec![];
        if let Some((t, l)) = query("\\VarFileInfo\\Translation") {
            let pairs = std::slice::from_raw_parts(t as *const u16, (l / 2) as usize);
            for c in pairs.chunks_exact(2) { langs.push(format!("{:04x}{:04x}", c[0], c[1])); }
        }
        langs.extend(["040904b0".into(), "040904e4".into(), "041604b0".into()]);
        for l in langs {
            if let Some((s, n)) = query(&format!("\\StringFileInfo\\{l}\\FileDescription")) {
                let d = utf16z(std::slice::from_raw_parts(s as *const u16, n as usize)).trim().to_string();
                if !d.is_empty() { return Some(d); }
            }
        }
        None
    }
}
/// the shell's display name of a parsing name (shell:AppsFolder\<aumid> -> "Ferramenta de Captura")
fn shell_name(parsing: &str) -> Option<String> {
    unsafe {
        let it: IShellItem = SHCreateItemFromParsingName(&hs(parsing), None::<&IBindCtx>).ok()?;
        let p = it.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let n = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        (!n.is_empty() && !n.contains('\\') && !n.contains('!')).then_some(n) // not a friendly name otherwise
    }
}
/// Store apps whose window carries no AUMID (Snipping Tool): ask the process (read-only query, \WindowsApps\ exes only)
fn packaged_aumid(pid: u32, exe: &str) -> Option<String> {
    if !exe.contains("\\windowsapps\\") { return None; }
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetApplicationUserModelId(h: HANDLE, len: *mut u32, id: *mut u16) -> i32; }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut len, mut b) = (260u32, [0u16; 260]);
        let r = GetApplicationUserModelId(h, &mut len, b.as_mut_ptr());
        let _ = CloseHandle(h);
        (r == 0).then(|| utf16z(&b)).filter(|s| !s.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Icon { pub w: u32, pub h: u32, pub px: Vec<u8> }
/// the shell's 64 px icon of an exe, .lnk or shell:AppsFolder\<aumid>, alpha kept (premultiplied BGRA)
pub fn icon(parsing: &str) -> Option<Icon> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&hs(parsing), None::<&IBindCtx>).ok()?;
        let hb = f.GetImage(SIZE { cx: 64, cy: 64 }, SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY).ok()?;
        let mut bm = BITMAP::default();
        GetObjectW(HGDIOBJ(hb.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _));
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        let mut px = vec![0u8; (w.max(0) * h * 4) as usize];
        let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let got = if px.is_empty() { 0 } else { GetDIBits(dc, hb, 0, h as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS) };
        let _ = DeleteDC(dc);
        let _ = DeleteObject(HGDIOBJ(hb.0));
        (got > 0).then_some(Icon { w: w as u32, h: h as u32, px })
    }
}

/// A window's own icon (WM_GETICON, else its class icon), premultiplied BGRA: for windows the shell has no icon for, like
/// Edge/Chrome app windows (the Omega panel and installer, PWAs), which showed a letter tile, "M" for Microsoft Edge
fn window_icon(h: HWND) -> Option<Icon> {
    unsafe {
        let mut got = 0usize;
        let ask = |kind: u32, out: &mut usize| SendMessageTimeoutW(h, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(out)).0 != 0;
        if !(ask(ICON_BIG, &mut got) && got != 0) && !(ask(ICON_SMALL2, &mut got) && got != 0) { got = GetClassLongPtrW(h, GCLP_HICON); }
        if got == 0 { return None; }
        let icon = HICON(got as *mut c_void);
        let mut ii = ICONINFO::default();
        GetIconInfo(icon, &mut ii).ok()?;
        let mut bm = BITMAP::default();
        let src = if ii.hbmColor.is_invalid() { ii.hbmMask } else { ii.hbmColor };
        GetObjectW(HGDIOBJ(src.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _));
        let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
        let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        let n = bm.bmWidth.clamp(16, 64);
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: n, biHeight: -n, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else { let _ = DeleteDC(dc); return None };
        let old = SelectObject(dc, HGDIOBJ(dib.0));
        let drawn = DrawIconEx(dc, 0, 0, icon, n, n, 0, None, DI_NORMAL).is_ok();
        let mut px = std::slice::from_raw_parts(bits as *const u8, (n * n * 4) as usize).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(dc);
        if !drawn { return None; }
        if px.chunks_exact(4).all(|p| p[3] == 0) { for p in px.chunks_exact_mut(4) { p[3] = 255; } } // an old icon without alpha
        Some(Icon { w: n as u32, h: n as u32, px })
    }
}

// ---------- pins and open apps ----------

#[derive(Clone, Debug)]
pub struct Pin { pub key: String, pub name: String, pub lnk: String, pub target: Option<String> }
#[derive(Clone, Debug, Default)]
pub struct AppRef { pub key: String, pub exe: Option<String>, pub aumid: Option<String>, pub pin_lnk: Option<String>, pub wins: Vec<i64> }
#[derive(Default)]
struct State { pins: Vec<Pin>, refs: HashMap<String, AppRef>, known: HashSet<i64> }
static ST: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
fn st() -> MutexGuard<'static, State> { ST.lock().unwrap_or_else(|e| e.into_inner()) }
fn app_ref(key: &str) -> Option<AppRef> { st().refs.get(key).cloned() }

static APPS_WAKE: Wake = Wake::new();
static CHROME_WAKE: Wake = Wake::new();
static RESEND_APPS: AtomicBool = AtomicBool::new(false);
static RESEND_CHROME: AtomicBool = AtomicBool::new(false);
static PINS_STALE: AtomicBool = AtomicBool::new(true);
/// a game is in front (performance mode): no keyboard hook, no previews, slower rescans
pub static GAME: AtomicBool = AtomicBool::new(false);
pub static FULLSCREEN: AtomicBool = AtomicBool::new(false);

fn pin_dir() -> PathBuf { appdata().join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar") }
fn order_file() -> PathBuf { home().join(r".omega\dock-order.txt") }

fn read_pins() -> Vec<Pin> {
    let Ok(rd) = std::fs::read_dir(pin_dir()) else { return vec![] };
    // shortcut: creation time ≈ pin order; the taskbar's exact order lives in an undocumented registry blob
    let mut files: Vec<(SystemTime, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.created()).unwrap_or(SystemTime::UNIX_EPOCH), p))
        .collect();
    files.sort_by_key(|f| f.0);
    files
        .into_iter()
        .map(|(_, p)| {
            let lnk = p.to_string_lossy().into_owned();
            let v = file_props(&lnk, &[&PK_AUMID, &PK_TARGET]);
            let target = v[1].as_ref().map(|t| t.to_lowercase());
            let key = v[0].clone().unwrap_or_else(|| target.clone().unwrap_or_else(|| lnk.to_lowercase()));
            Pin { key, name: stem(&lnk), lnk, target }
        })
        .collect()
}
/// pins in the dragged order (shortcut file names in dock-order.txt), unknown ones after, in their own order
fn ordered(mut list: Vec<Pin>, order: &[String]) -> Vec<Pin> {
    let name = |p: &Pin| Path::new(&p.lnk).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut idx: Vec<(usize, Pin)> = list.drain(..).enumerate().map(|(i, p)| (order.iter().position(|o| *o == name(&p)).unwrap_or(1000 + i), p)).collect();
    idx.sort_by_key(|x| x.0);
    idx.into_iter().map(|x| x.1).collect()
}
fn read_order() -> Vec<String> { std::fs::read_to_string(order_file()).map(|s| s.lines().map(str::to_string).collect()).unwrap_or_default() }

struct RunApp { key: String, name: String, icon: String, exe: String, aumid: Option<String>, wins: Vec<i64> }
#[derive(Default)]
struct Caches { names: HashMap<String, String>, shell: HashMap<String, Option<String>>, pkg: HashMap<u32, Option<String>> }
impl Caches {
    fn app_name(&mut self, exe: &str) -> String {
        self.names.entry(exe.to_string()).or_insert_with(|| file_description(exe).unwrap_or_else(|| stem(exe))).clone()
    }
    fn shell_name(&mut self, parsing: &str) -> Option<String> { self.shell.entry(parsing.to_string()).or_insert_with(|| shell_name(parsing)).clone() }
}

const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
/// Start, Search, notification centre, quick settings, the touch keyboard: frameless screen-sized windows of the shell's
/// own hosts. Taken for a borderless game, they sent the dock down the moment Start opened (2026-12-08)
fn shell_ui(h: HWND) -> bool {
    if SHELL_CLASSES.contains(&class_of(h).as_str()) { return true; }
    let exe = stem(&image_path(pid_of(h)));
    ["startmenuexperiencehost", "searchhost", "searchapp", "shellexperiencehost", "shellhost", "textinputhost", "lockapp"].contains(&exe.as_str())
}
/// open apps by Alt+Tab rules (visible, not cloaked / tool / owned), and the key of the one in front
fn list_apps(pins: &[Pin], c: &mut Caches) -> (Vec<RunApp>, Option<String>) {
    let fg = unsafe { GetForegroundWindow() };
    let mut apps: Vec<RunApp> = vec![];
    let mut act = None;
    enum_windows(|h| unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) { return true; } // dialogs belong to their app
        if ex_style(h) & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || cloaked(h) { return true; }
        let cls = class_of(h);
        if SHELL_CLASSES.contains(&cls.as_str()) || cls == "Windows.UI.Core.CoreWindow" { return true; }
        let title = title_of(h);
        if title.is_empty() { return true; }
        let pid = pid_of(h);
        let dev = image_path(pid);
        if dev.is_empty() { return true; }
        let exe = dos_path(&dev).to_lowercase(); // pin targets are lowercase: same exe = same app
        if ["zebar", "omega-battery", "omega-dock"].contains(&stem(&exe).as_str()) { return true; } // ourselves
        let aumid = window_aumid(h).or_else(|| c.pkg.entry(pid).or_insert_with(|| packaged_aumid(pid, &exe)).clone());
        let mut key = aumid.clone().unwrap_or_else(|| exe.clone());
        // the pin and its window can carry different ids (Opera GX: AUMID on one, exe path on the other): same exe = same app
        if !pins.iter().any(|p| p.key == key) { if let Some(p) = pins.iter().find(|p| p.target.as_deref() == Some(exe.as_str())) { key = p.key.clone(); } }
        if h == fg { act = Some(key.clone()); }
        match apps.iter_mut().find(|a| a.key == key) {
            Some(a) => a.wins.push(hv(h)),
            None => {
                let shell = aumid.as_ref().map(|a| format!("shell:AppsFolder\\{a}"));
                // a browser's app window (own AUMID the shell doesn't know): named by its page, not "Microsoft Edge"
                let web_app = aumid.is_some() && ["msedge", "chrome", "brave", "vivaldi", "opera"].contains(&stem(&exe).as_str());
                let name = shell.as_ref().and_then(|s| c.shell_name(s)).unwrap_or_else(|| if web_app { title.clone() } else { c.app_name(&exe) });
                apps.push(RunApp { key, name, icon: shell.unwrap_or_else(|| exe.clone()), exe, aumid, wins: vec![hv(h)] });
            }
        }
        true
    });
    (apps, act)
}
/// what the dock shows: pins in order (with their windows if open), then the open apps that aren't pinned
fn merge(pins: &[Pin], run: &[RunApp], act: Option<&str>) -> Vec<App> {
    let mut out: Vec<App> = pins
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let r = run.iter().find(|r| r.key == p.key);
            App { key: p.key.clone(), name: p.name.clone(), pin: Some(i), wins: r.map(|r| r.wins.clone()).unwrap_or_default(), active: act == Some(p.key.as_str()) && r.is_some() }
        })
        .collect();
    for r in run {
        if out.iter().any(|a| a.key == r.key) { continue; }
        out.push(App { key: r.key.clone(), name: r.name.clone(), pin: None, wins: r.wins.clone(), active: act == Some(r.key.as_str()) });
    }
    out
}

fn apps_loop() {
    com_init(true);
    let mut c = Caches::default();
    let mut icons: HashMap<String, Option<Icon>> = HashMap::new();
    // apps the shell has no icon for: their window's own, re-read every scan (an app window sets its favicon after it opens)
    let mut win_icons: HashMap<String, Icon> = HashMap::new();
    let mut omega_icons: HashSet<String> = HashSet::new();
    let mut last: Option<Vec<App>> = None;
    let mut pins_at = Instant::now();
    loop {
        if PINS_STALE.swap(false, Relaxed) || pins_at.elapsed() > Duration::from_secs(10) {
            let p = ordered(read_pins(), &read_order());
            st().pins = p;
            pins_at = Instant::now();
        }
        let pins = st().pins.clone();
        let (run, act) = list_apps(&pins, &mut c);
        let mut refs: HashMap<String, AppRef> = HashMap::new();
        for p in &pins {
            refs.insert(p.key.clone(), AppRef { key: p.key.clone(), pin_lnk: Some(p.lnk.clone()), exe: p.target.clone().filter(|t| t.ends_with(".exe")), ..Default::default() });
        }
        for a in &run {
            let r = refs.entry(a.key.clone()).or_insert_with(|| AppRef { key: a.key.clone(), ..Default::default() });
            r.exe = Some(a.exe.clone());
            r.aumid = a.aumid.clone();
            r.wins = a.wins.clone();
        }
        {
            let mut s = st();
            s.known = run.iter().flat_map(|a| a.wins.iter().copied()).collect();
            s.refs = refs;
        }
        // icons first (once per app), then the list that refers to them
        let wanted = pins.iter().map(|p| (p.key.clone(), p.lnk.clone())).chain(run.iter().map(|a| (a.key.clone(), a.icon.clone())));
        for (key, src) in wanted.collect::<Vec<_>>() {
            if icons.contains_key(&key) { continue; }
            let i = icon(&src);
            if let Some(i) = &i { say(Msg::Icon { key: key.clone(), w: i.w, h: i.h, px: i.px.clone() }); }
            icons.insert(key, i);
        }
        for a in run.iter().filter(|a| matches!(icons.get(&a.key), Some(None))) {
            if omega_page(&a.name) {
                if omega_icons.insert(a.key.clone()) { say(Msg::OmegaIcon(a.key.clone())); }
                continue;
            }
            let Some(i) = a.wins.first().and_then(|&h| window_icon(hw(h))) else { continue };
            if win_icons.get(&a.key) != Some(&i) { say(Msg::Icon { key: a.key.clone(), w: i.w, h: i.h, px: i.px.clone() }); win_icons.insert(a.key.clone(), i); }
        }
        if RESEND_APPS.swap(false, Relaxed) {
            last = None;
            for (k, i) in icons.iter().filter_map(|(k, i)| Some((k, i.as_ref()?))).chain(win_icons.iter()) { say(Msg::Icon { key: k.clone(), w: i.w, h: i.h, px: i.px.clone() }); }
            for k in &omega_icons { say(Msg::OmegaIcon(k.clone())); }
        }
        let apps = merge(&pins, &run, act.as_deref());
        if last.as_ref() != Some(&apps) { say(Msg::Apps(apps.clone())); last = Some(apps); }
        // woken by window events and pin changes; the 30 s timeout only catches what they miss (pin folder edited by hand).
        // It was 2 s in the C# agent: a full rescan every ~2 s was its largest cost (A/B 2026-12-04)
        APPS_WAKE.wait(30_000);
        std::thread::sleep(Duration::from_millis(if GAME.load(Relaxed) { 400 } else { 120 })); // one burst = one rescan
    }
}

// ---------- commands ----------

pub fn refresh() {
    RESEND_APPS.store(true, Relaxed);
    RESEND_CHROME.store(true, Relaxed);
    APPS_WAKE.set();
    CHROME_WAKE.set();
}

/// opens on the dock's monitor (SEE_MASK_HMONITOR, what the taskbar does): with no monitor given, games and apps started
/// from the dock opened wherever Windows guessed, often the second screen (2026-12-08)
pub fn shell_open(file: &str, params: Option<&str>, verb: Option<&str>) {
    let (f, p, v) = (hs(file), params.map(hs), verb.map(hs));
    let pc = |s: &Option<HSTRING>| s.as_ref().map_or(PCWSTR::null(), |s| PCWSTR(s.as_ptr()));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_HMONITOR | SEE_MASK_FLAG_NO_UI, lpVerb: pc(&v), lpFile: PCWSTR(f.as_ptr()),
        lpParameters: pc(&p), nShow: SW_SHOWNORMAL.0, ..Default::default()
    };
    i.Anonymous.hMonitor = HANDLE(dock_monitor().0 .0);
    unsafe { let _ = ShellExecuteExW(&mut i); }
}

/// bring a window to the front (restored if minimized)
fn focus(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        let fg = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let me = GetCurrentThreadId();
        let _ = AttachThreadInput(me, fg, true);
        let _ = SetForegroundWindow(h);
        let _ = BringWindowToTop(h);
        let _ = AttachThreadInput(me, fg, false);
    }
}
/// "activate <hwnd>": the taskbar toggle (in front -> minimize, else to the front); "focus <hwnd>": the wheel stepping
/// through an app's windows (no toggle). Only windows the dock listed itself.
pub fn activate(arg: &str, toggle: bool) {
    let Ok(v) = arg.trim().parse::<i64>() else { return };
    if !st().known.contains(&v) { return; }
    let h = hw(v);
    unsafe {
        if toggle && GetForegroundWindow() == h && !IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_MINIMIZE); return; }
    }
    focus(h);
}
pub fn launch_pin(arg: &str) {
    let pins = st().pins.clone();
    if let Some(p) = arg.trim().parse::<usize>().ok().and_then(|i| pins.get(i)) { shell_open(&p.lnk, None, None); }
}
pub fn open_new(key: &str, admin: bool) {
    let Some(r) = app_ref(key) else { return };
    if admin {
        // Ctrl+Shift+click: a new window as administrator (Windows' own UAC prompt); Store apps can't
        if r.aumid.is_some() { return; }
        if let Some(t) = r.exe.as_ref().or(r.pin_lnk.as_ref()) { shell_open(t, None, Some("runas")); }
    } else {
        let t = r.pin_lnk.clone().or_else(|| r.aumid.as_ref().map(|a| format!("shell:AppsFolder\\{a}"))).or(r.exe.clone());
        if let Some(t) = t { shell_open(&t, None, None); }
    }
}
/// WM_CLOSE to every window of the app (it may still ask to save)
pub fn close_app(key: &str) {
    if let Some(r) = app_ref(key) { for h in r.wins { unsafe { let _ = PostMessageW(hw(h), WM_CLOSE, WPARAM(0), LPARAM(0)); } } }
}
/// pin = a shortcut in the taskbar's own pin folder (what the dock reads); unpin = that shortcut removed
pub fn pin_app(key: &str, pin: bool) {
    let Some(r) = app_ref(key) else { return };
    let dir = pin_dir();
    if !pin {
        if let Some(l) = r.pin_lnk.filter(|l| l.to_lowercase().starts_with(&dir.to_string_lossy().to_lowercase())) { let _ = std::fs::remove_file(l); }
    } else if let (Some(exe), None) = (&r.exe, &r.aumid) {
        let name: String = file_description(exe).unwrap_or_else(|| stem(exe)).chars().map(|c| if "<>:\"/\\|?*".contains(c) || c < ' ' { '_' } else { c }).collect();
        unsafe {
            if let Ok(sl) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) {
                let _ = sl.SetPath(&hs(exe));
                if let Some(d) = Path::new(exe).parent() { let _ = sl.SetWorkingDirectory(&hs(&d.to_string_lossy())); }
                if let Ok(pf) = sl.cast::<IPersistFile>() { let _ = pf.Save(&hs(&dir.join(format!("{name}.lnk")).to_string_lossy()), true); }
            }
        }
    }
    PINS_STALE.store(true, Relaxed);
    APPS_WAKE.set();
}
/// "order 2,0,1,3": the new order as indexes of the current pin list
pub fn set_order(arg: &str) {
    let cur = st().pins.clone();
    let idx: Vec<usize> = arg.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let mut seen = HashSet::new();
    if idx.len() != cur.len() || !idx.iter().all(|&i| i < cur.len() && seen.insert(i)) { return; }
    let text: String = idx.iter().map(|&i| format!("{}\r\n", Path::new(&cur[i].lnk).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).collect();
    let _ = std::fs::write(order_file(), text);
    PINS_STALE.store(true, Relaxed);
    APPS_WAKE.set();
}
/// "dropopen <key>\t<path>": a file dropped on an icon opens with that app
pub fn drop_open(arg: &str) {
    let Some((key, path)) = arg.split_once('\t') else { return };
    if !Path::new(path).exists() { return; }
    let Some(r) = app_ref(key) else { return };
    match (&r.exe, &r.aumid) {
        (Some(exe), None) => shell_open(exe, Some(&format!("\"{path}\"")), None),
        _ => shell_open(path, None, None), // Store app: Windows picks its handler
    }
}
pub fn win_key(k: u8) {
    unsafe {
        keybd_event(0x5B, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(k, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(k, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(0x5B, 0, KEYEVENTF_KEYUP, 0);
    }
}
pub fn start_menu() { unsafe { keybd_event(0x5B, 0, KEYBD_EVENT_FLAGS(0), 0); keybd_event(0x5B, 0, KEYEVENTF_KEYUP, 0); } }

// ---------- the Omega Start panel: all apps, their icons, power ----------

/// Start's "All apps" (shell:AppsFolder): (name, parsing name), minus uninstallers, readmes and web links; one per name,
/// sorted. The parsing name launches it ("shell:AppsFolder\<id>") and gives its icon, Store app or not.
pub fn all_apps() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    unsafe {
        let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&hs("shell:AppsFolder"), None::<&IBindCtx>) else { return out };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems) else { return out };
        let text = |it: &IShellItem, how| it.GetDisplayName(how).ok().map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s });
        loop {
            let (mut got, mut n) = ([None], 0u32);
            if en.Next(&mut got, Some(&mut n)).is_err() || n == 0 { break; }
            let Some(it) = got[0].take() else { break };
            let (Some(name), Some(id)) = (text(&it, SIGDN_NORMALDISPLAY), text(&it, SIGDN_PARENTRELATIVEPARSING)) else { continue };
            if launchable(&name, &id) { out.push((name, id)); }
        }
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    out
}
fn launchable(name: &str, id: &str) -> bool {
    let (n, i) = (name.to_lowercase(), id.to_lowercase());
    !n.trim().is_empty()
        && !["uninstall", "desinstal", "readme", "leia-me", "leiame", "website", "site da web"].iter().any(|s| n.contains(s))
        && ![".url", ".chm", ".txt", ".pdf", ".htm", ".html", ".hlp", ".rtf", ".log"].iter().any(|e| i.ends_with(e))
        && !i.starts_with("http")
}
/// "appicon <parsing name>": its icon for Start's grid, as Msg::Icon under the key "@<parsing name>"
pub fn app_icon(id: &str) {
    if let Some(i) = icon(&format!("shell:AppsFolder\\{id}")) { say(Msg::Icon { key: format!("@{id}"), w: i.w, h: i.h, px: i.px }); }
}
/// "fileicon <path>": a file's icon (the Start panel's recent files), as Msg::Icon under "@file:<path>"
pub fn file_icon(path: &str) {
    if let Some(i) = icon(path) { say(Msg::Icon { key: format!("@file:{path}"), w: i.w, h: i.h, px: i.px }); }
}
/// "power lock|sleep|restart|shutdown|signout": Start's power button. No console window flashes for shutdown.exe.
pub fn power(what: &str) {
    use std::os::windows::process::CommandExt;
    let run = |exe: &str, args: &[&str]| { let _ = std::process::Command::new(exe).args(args).creation_flags(0x0800_0000).spawn(); };
    match what.trim() {
        "lock" => run("rundll32.exe", &["user32.dll,LockWorkStation"]),
        "sleep" => unsafe { let _ = windows::Win32::System::Power::SetSuspendState(false, false, false); },
        "restart" => run("shutdown.exe", &["/r", "/t", "0"]),
        "shutdown" => run("shutdown.exe", &["/s", "/hybrid", "/t", "0"]),
        "signout" => run("shutdown.exe", &["/l"]),
        _ => {}
    }
}
/// "mediaapp": the app behind the media session (the dock's album art) comes to the front
pub fn media_app() {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as M;
    let Some(id) = M::RequestAsync().and_then(|op| op.get()).and_then(|m| m.GetCurrentSession()).and_then(|s| s.SourceAppUserModelId()).ok().map(|s| s.to_string()) else { return };
    if id.is_empty() { return; }
    let lower = id.to_lowercase();
    let bare = lower.strip_suffix(".exe").unwrap_or(&lower).to_string();
    let hit = st().refs.values().find(|r| {
        !r.wins.is_empty()
            && (r.aumid.as_ref().is_some_and(|a| a.eq_ignore_ascii_case(&id)) || r.exe.as_ref().is_some_and(|e| { let e = stem(e).to_lowercase(); e == bare || bare.contains(&e) }))
    }).map(|r| r.wins[0]);
    match hit {
        Some(h) => focus(hw(h)),
        None if id.contains('!') => shell_open(&format!("shell:AppsFolder\\{id}"), None, None),
        None => {}
    }
}

// ---- jump lists: the tasks an app registers for its taskbar menu (Opera: "Nova janela privada").
// Each %APPDATA%\...\CustomDestinations\*.customDestinations-ms embeds the app's shortcuts back to back; they are carved out
// to temp .lnk files and read through the shell (title, target); the file whose shortcuts launch this app's exe wins.
#[derive(Clone)]
struct Task { title: String, lnk: String, target: Option<String> }
thread_local! {
    static JL_CACHE: RefCell<HashMap<PathBuf, (SystemTime, Vec<Task>)>> = RefCell::new(HashMap::new());
    static JL_RUN: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}
const LNK_SIG: [u8; 20] = [0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
fn lnk_starts(b: &[u8]) -> Vec<usize> { b.windows(LNK_SIG.len()).enumerate().filter(|(_, w)| *w == LNK_SIG).map(|(i, _)| i).collect() }
fn carve(file: &Path) -> Vec<Task> {
    let Ok(b) = std::fs::read(file) else { return vec![] };
    let starts = lnk_starts(&b);
    let dir = std::env::temp_dir().join("omega-jumplists");
    let _ = std::fs::create_dir_all(&dir);
    let mut out = vec![];
    for (k, &s) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(b.len());
        let lnk = dir.join(format!("{}-{k}.lnk", file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()));
        if std::fs::write(&lnk, &b[s..end]).is_err() { continue; }
        let lnk = lnk.to_string_lossy().into_owned();
        let v = file_props(&lnk, &[&PK_TITLE, &PK_TARGET]);
        let mut title = v[0].clone().unwrap_or_default();
        if title.starts_with('@') {
            let mut buf = [0u16; 260];
            if unsafe { SHLoadIndirectString(&hs(&title), &mut buf, None) }.is_ok() { title = utf16z(&buf); }
        }
        if !title.is_empty() { out.push(Task { title, lnk, target: v[1].as_ref().map(|t| t.to_lowercase()) }); }
    }
    out
}
fn jump_tasks(exe: &str) -> Vec<Task> {
    let dir = appdata().join(r"Microsoft\Windows\Recent\CustomDestinations");
    let exe = exe.to_lowercase();
    let needle: Vec<u16> = Path::new(&exe).file_name().map(|n| n.to_string_lossy().encode_utf16().collect()).unwrap_or_default();
    let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
    let mut files: Vec<(SystemTime, PathBuf)> = rd.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".customDestinations-ms"))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), p)).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0)); // newest first
    for (when, f) in files {
        let tasks = JL_CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if c.get(&f).is_none_or(|e| e.0 != when) {
                // a cheap search for the exe name (UTF-16, case-insensitive) before carving anything
                let raw = std::fs::read(&f).unwrap_or_default();
                let units: Vec<u16> = raw.chunks_exact(2).map(|p| { let u = u16::from_le_bytes([p[0], p[1]]); if (65..=90).contains(&u) { u + 32 } else { u } }).collect();
                let mentions = !needle.is_empty() && units.windows(needle.len()).any(|w| w == needle.as_slice());
                c.insert(f.clone(), (when, if mentions { carve(&f) } else { vec![] }));
            }
            c[&f].1.clone()
        });
        // the "Tasks" category comes last in the file: reversed, the app's own tasks lead like in the native menu
        if tasks.iter().any(|t| t.target.as_deref() == Some(exe.as_str())) { return tasks.into_iter().rev().take(12).collect(); }
    }
    vec![]
}
pub fn menu_for(key: &str) {
    let Some(r) = app_ref(key) else { return };
    let pin_target = st().pins.iter().find(|p| p.key == key).and_then(|p| p.target.clone());
    let tasks = r.exe.clone().or(pin_target).map(|e| jump_tasks(&e)).unwrap_or_default();
    let tasks = JL_RUN.with(|run| {
        let mut run = run.borrow_mut();
        tasks.into_iter().enumerate().map(|(i, t)| { let id = format!("j{i}"); run.insert(id.clone(), t.lnk); (id, t.title) }).collect()
    });
    say(Msg::Menu { key: key.to_string(), tasks, pinned: r.pin_lnk.is_some(), wins: r.wins.len(), can_pin: r.exe.is_some() && r.aumid.is_none() });
}
pub fn run_jump(id: &str) {
    if let Some(l) = JL_RUN.with(|r| r.borrow().get(id).cloned()).filter(|l| Path::new(l).exists()) { shell_open(&l, None, None); }
}

/// the dock's items in its own order: pins, then the other open apps (what Win+1..9 counts)
fn activate_item(n: usize) {
    let (pins, refs) = { let s = st(); (s.pins.clone(), s.refs.clone()) };
    let mut keys: Vec<String> = pins.iter().map(|p| p.key.clone()).collect();
    let mut others: Vec<&AppRef> = refs.values().filter(|r| !r.wins.is_empty() && !keys.contains(&r.key)).collect();
    others.sort_by_key(|r| r.wins[0]); // shortcut: HashMap order isn't the dock's; the dock's open-app order would need the last list
    keys.extend(others.iter().map(|r| r.key.clone()));
    let Some(k) = keys.get(n) else { return };
    match refs.get(k).filter(|r| !r.wins.is_empty()) {
        Some(r) => activate(&r.wins[0].to_string(), true),
        None => if let Some(i) = pins.iter().position(|p| &p.key == k) { launch_pin(&i.to_string()) },
    }
}

// ---------- chrome: maximized / full screen ----------

/// the monitor the dock is on (HMONITOR; 0 = primary): it moves to the monitor whose bottom edge is pushed (edge.rs)
pub static DOCK_MON: AtomicIsize = AtomicIsize::new(0);
/// that monitor's handle and rectangle (the primary one if it is gone)
fn dock_monitor() -> (HMONITOR, RECT) {
    unsafe {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let m = HMONITOR(DOCK_MON.load(Relaxed) as *mut c_void);
        if !m.is_invalid() && GetMonitorInfoW(m, &mut mi).as_bool() { return (m, mi.rcMonitor); }
        let p = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(p, &mut mi);
        (p, mi.rcMonitor)
    }
}
fn monitor_rect(m: HMONITOR) -> Option<RECT> {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(m, &mut mi) }.as_bool().then_some(mi.rcMonitor)
}
/// Omega's own pages (customization panel, RAM panel, installer: Edge app windows titled by the page) are in front: the
/// dock stays up over them, so the changes made there can be seen on it (2026-12-08)
fn omega_page_in_front() -> bool { omega_page(&title_of(unsafe { GetForegroundWindow() })) }
fn omega_page(title: &str) -> bool { ["Omega · ", "Omega RAM", "Instalar o Omega", "Desinstalar o Omega"].iter().any(|p| title.starts_with(p)) }

/// QUNS_RUNNING_D3D_FULL_SCREEN (3), QUNS_PRESENTATION_MODE (4), or QUNS_BUSY (2) that isn't just a maximized window
/// (with the taskbar hidden, the shell calls any maximized window "busy"); plus borderless full screen.
pub fn fullscreen() -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if shell_ui(fg) { return false; } // Start / Search open: whatever is under them, the dock stays
    let shell = unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s.0 == 3 || s.0 == 4 || (s.0 == 2 && !unsafe { IsZoomed(fg) }.as_bool()));
    shell || borderless()
}
/// Borderless "windowed full screen" (Rocket League, most modern games): a foreground window without a title bar covering
/// the whole of its monitor, any monitor (a game on the second screen used to go unseen: hooks on, dock up)
fn borderless() -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || shell_ui(h) { return false; }
        // a real full screen drops the title bar AND the resizing frame (Chromium's F11 and video full screen, players,
        // borderless games); a maximized app keeps its frame even when it draws its own title (Opera GX): not full screen
        let st = GetWindowLongW(h, GWL_STYLE) as u32;
        if st & WS_CAPTION.0 == WS_CAPTION.0 || st & WS_THICKFRAME.0 != 0 || IsZoomed(h).as_bool() { return false; }
        let (Some(m), mut r) = (monitor_rect(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)), RECT::default()) else { return false };
        GetWindowRect(h, &mut r).is_ok() && r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}
/// "A maximized app is in front": the first LARGE window in z-order on the dock's monitor is maximized (or full-screen
/// sized: Opera GX at 0,0-1920,1080 isn't "maximized" to Windows). Small windows on top (side panels, popups) are skipped.
fn maximized_foreground() -> bool {
    unsafe {
        let (primary, m) = dock_monitor();
        let (sw, sh) = (m.right - m.left, m.bottom - m.top);
        let screen = sw as i64 * sh as i64;
        let mut result = false;
        enum_windows(|h| {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || ex_style(h) & WS_EX_TOOLWINDOW.0 != 0 || cloaked(h) { return true; }
            if MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != primary || shell_ui(h) { return true; }
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_err() { return true; }
            let (w, ht) = ((r.right - r.left) as i64, (r.bottom - r.top) as i64);
            if w * ht * 2 < screen { return true; } // smaller than half the screen: a panel/popup
            result = IsZoomed(h).as_bool() || (r.bottom >= m.bottom - 4 && w * 10 >= sw as i64 * 9);
            false // decided by the first large window
        });
        result
    }
}
fn chrome_loop() {
    let mut last: Option<(bool, bool)> = None;
    loop {
        if RESEND_CHROME.swap(false, Relaxed) { last = None; }
        // Start / Search open over a maximized app: the dock stays up with them, like the taskbar did
        let (maxed, fs) = (maximized_foreground() && !omega_page_in_front() && !shell_ui(unsafe { GetForegroundWindow() }), fullscreen());
        FULLSCREEN.store(fs, Relaxed);
        if last.map(|l| l.0) != Some(maxed) { say(Msg::Chrome { maxed }); }
        if last.map(|l| l.1) != Some(fs) { say(Msg::Fullscreen(fs)); }
        last = Some((maxed, fs));
        // after a window event (a burst is taken 30 ms apart), or once a second as a safety net
        if CHROME_WAKE.wait(1000) { std::thread::sleep(Duration::from_millis(30)); }
    }
}

// ---------- performance mode ----------
// A game in front: Windows' window/menu/client-area animations and transparency go off; restored 1.5 s after it leaves
// the front. The original values are saved to %LOCALAPPDATA%\Omega\perf-restore.txt first (the C# agent's format), so a
// killed dock still gets them back on its next start.
const GAME_DIRS: [&str; 8] = [r"\steamapps\common\", r"\epic games\", r"\riot games\", r"\xboxgames\", r"\gog galaxy\games\", r"\ubisoft game launcher\games\", r"\ea games\", r"\games\"];
// launchers and their helpers live next to the games: they don't count
const LAUNCHER_DIRS: [&str; 6] = [r"\riot client\", r"\epic games\launcher\", r"\epic online services\", r"\wallpaper_engine\", r"\battle.net\", r"\minecraft launcher\"];
/// + the folders and programs added (or excluded) in the customization panel
pub fn is_game_path(path: &str) -> bool { crate::settings::is_game(path, &GAME_DIRS, &LAUNCHER_DIRS) }
/// only the game IN FRONT counts (Alt+Tab out of a game gives the normal desktop back): one kernel lookup per second.
/// A game folder (or the panel's list), or exclusive full screen (D3D). Not any window that merely covers the screen:
/// Opera GX, maximized by itself, is a frameless 0,0-1920,1080 window, and as a "game" it took the dock's bottom edge,
/// the previews, Win+1..9 and Windows' animations away (2026-12-09). Such a window still hides the dock (fullscreen()).
fn game_in_front() -> bool {
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s.0 == 3) || is_game_path(&image_path(pid_of(unsafe { GetForegroundWindow() })))
}

#[derive(Default)]
pub struct PerfState { pub on: bool, pub game: bool, pub announced: bool, off_since: Option<Instant>, off_at: Option<Instant> }
/// the "Modo Omega" pill: a real game (not a full-screen video), and not again for an Alt+Tab back within 2 min
pub fn omega_due(real_game: bool, off_at: Option<Instant>) -> bool { real_game && off_at.is_none_or(|t| t.elapsed() > Duration::from_secs(120)) }
/// The Omega Turbo (turbo/, omega-turbo.exe next to the dock) for the game in front: started once per game window, it
/// runs until that window closes, hides itself when it can't help, and decides by itself (panel switches, anti-cheat
/// list) whether to run at all. Its last session's lines go to ~/.omega/turbo/last.txt.
static TURBO: Mutex<Option<(isize, std::process::Child)>> = Mutex::new(None);
fn turbo_for_front() {
    let h = unsafe { GetForegroundWindow() };
    // only a real game (not a full-screen video), and only when the panel has the Turbo on
    if h.0.is_null() || !crate::settings::flag("/turbo/enabled", true) || !is_game_path(&image_path(pid_of(h))) { return; }
    let mut t = TURBO.lock().unwrap_or_else(|e| e.into_inner());
    // one per game window: running, or already tried for this window (it said no, or the game closed it)
    if t.as_ref().is_some_and(|(w, _)| *w == h.0 as isize) { return; }
    let Some(exe) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("omega-turbo.exe"))).filter(|e| e.exists()) else { return };
    let dir = home().join(".omega").join("turbo");
    let _ = std::fs::create_dir_all(&dir);
    let Ok(log) = std::fs::File::create(dir.join("last.txt")) else { return };
    use std::os::windows::process::CommandExt;
    let child = std::process::Command::new(exe).args(["--hwnd", &(h.0 as isize).to_string(), "--auto"])
        .stdout(log.try_clone().map(std::process::Stdio::from).unwrap_or(std::process::Stdio::null())).stderr(std::process::Stdio::from(log))
        .creation_flags(0x0800_0000).spawn(); // no console window
    if let Ok(c) = child { *t = Some((h.0 as isize, c)); }
}

pub fn perf_tick(p: &mut PerfState) {
    if game_in_front() {
        turbo_for_front();
        p.off_since = None;
        if !p.on {
            p.on = true;
            if omega_due(is_game_path(&image_path(pid_of(unsafe { GetForegroundWindow() }))), p.off_at) { say(Msg::Omega); }
            perf_apply();
        }
        if !p.game || !p.announced { p.game = true; p.announced = true; say(Msg::Perf { on: true, game: true }); }
    } else if !p.on {
        if !p.announced { p.announced = true; say(Msg::Perf { on: false, game: false }); }
    } else {
        // 1.5 s: a quick Alt+Tab peek doesn't flap the desktop
        match p.off_since {
            None => p.off_since = Some(Instant::now()),
            Some(t) if t.elapsed() >= Duration::from_millis(1500) => {
                *p = PerfState { announced: true, off_at: Some(Instant::now()), ..Default::default() };
                perf_restore();
                say(Msg::Perf { on: false, game: false });
            }
            _ => {}
        }
    }
    GAME.store(p.game, Relaxed);
}

static PERF_LOCK: Mutex<()> = Mutex::new(());
static PERF_OWNER: AtomicBool = AtomicBool::new(false);
/// only one owner of the performance-mode state per session (the C# agent may still run during a switch-over)
fn perf_owner() -> bool {
    if PERF_OWNER.load(Relaxed) { return true; }
    unsafe {
        let Ok(m) = CreateMutexW(None, false, w!("Local\\OmegaPerfMode")) else { return false };
        let r = WaitForSingleObject(m, 0);
        if r != WAIT_OBJECT_0 && r != WAIT_ABANDONED { let _ = CloseHandle(m); return false; }
    }
    PERF_OWNER.store(true, Relaxed);
    true
}
fn restore_file() -> PathBuf { PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Omega\perf-restore.txt") }
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
fn spi(action: u32, param: u32, v: *mut c_void, flags: u32) -> bool {
    unsafe { SystemParametersInfoW(SYSTEM_PARAMETERS_INFO_ACTION(action), param, Some(v), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(flags)).is_ok() }
}
fn broadcast_theme() {
    let s = hs("ImmersiveColorSet");
    unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(s.as_ptr() as isize), SMTO_ABORTIFHUNG, 500, None); }
}
fn perf_apply() {
    let _g = PERF_LOCK.lock();
    let f = restore_file();
    if !perf_owner() || f.exists() { return; } // already applied (or a previous run died): keep the original values
    // the panel: performance mode off, or each effect on its own (the restore file still records everything, so the
    // restore puts back exactly what was there)
    let (anim_off, trans_off) = (crate::settings::flag("/games/perf_animations", true), crate::settings::flag("/games/perf_transparency", true));
    if !crate::settings::flag("/games/perf_mode", true) || !(anim_off || trans_off) { return; }
    let mut ai = ANIMATIONINFO { cbSize: 8, iMinAnimate: 0 };
    spi(0x0048, 8, &mut ai as *mut _ as _, 0); // SPI_GETANIMATION
    let (mut client, mut menu) = (1i32, 1i32);
    spi(0x1042, 0, &mut client as *mut _ as _, 0); // SPI_GETCLIENTAREAANIMATION
    spi(0x1002, 0, &mut menu as *mut _ as _, 0); // SPI_GETMENUANIMATION
    let tr = crate::agent_sys::reg_get_dword(PERSONALIZE, "EnableTransparency");
    let _ = std::fs::create_dir_all(f.parent().unwrap_or(Path::new(".")));
    if std::fs::write(&f, format!("{}\n{}\n{}\n{}", ai.iMinAnimate, client, tr.map(|v| v.to_string()).unwrap_or_default(), menu)).is_err() { return; }
    // Quietly, with the game in front (2026-12-17: games dropped out to the desktop "sometimes"): the values change
    // without WM_SETTINGCHANGE to every window (fWinIni 0), and transparency isn't touched while playing. It used to
    // broadcast "ImmersiveColorSet" the moment a game came to the front: Explorer re-themed the shell over the game.
    // Under a game in front transparency costs nothing anyway (nothing translucent is on screen).
    let _ = trans_off;
    let mut off = ANIMATIONINFO { cbSize: 8, iMinAnimate: 0 };
    if anim_off {
        spi(0x0049, 8, &mut off as *mut _ as _, 0); // SPI_SETANIMATION (not persisted, not broadcast)
        spi(0x1043, 0, std::ptr::null_mut(), 0); // client-area animation off
        spi(0x1003, 0, std::ptr::null_mut(), 0); // menu animation off
    }
}
pub fn perf_restore() {
    let _g = PERF_LOCK.lock();
    let f = restore_file();
    let Ok(text) = std::fs::read_to_string(&f) else { return };
    if !perf_owner() { return; }
    let v: Vec<&str> = text.split('\n').map(str::trim).collect();
    let num = |i: usize| v.get(i).and_then(|s| s.parse::<i32>().ok());
    let (Some(anim), Some(client)) = (num(0), num(1)) else { let _ = std::fs::remove_file(&f); return }; // truncated: nothing to restore
    let mut ai = ANIMATIONINFO { cbSize: 8, iMinAnimate: anim };
    spi(0x0049, 8, &mut ai as *mut _ as _, 2);
    spi(0x1043, 0, client as isize as *mut c_void, 2);
    if let Some(m) = num(3) { spi(0x1003, 0, m as isize as *mut c_void, 2); }
    // transparency: only if it differs from what was recorded (an older version turned it off during games); a theme
    // broadcast otherwise re-themes the shell for nothing
    let now = crate::agent_sys::reg_get_dword(PERSONALIZE, "EnableTransparency").map(|v| v as i32);
    if now != num(2) {
        match num(2) {
            Some(t) => crate::agent_sys::reg_set_dword(PERSONALIZE, "EnableTransparency", t as u32),
            None => crate::agent_sys::reg_delete(PERSONALIZE, "EnableTransparency"), // it did not exist before: Windows' default
        }
        broadcast_theme();
    }
    let _ = std::fs::remove_file(&f); // only after a restore: a bad read keeps the values for a retry
}

// ---------- the agent-ui thread: hooks, shell hook, devices, Win+1..9, previews ----------

pub fn start() {
    spawn("agent-apps", apps_loop);
    spawn("agent-chrome", chrome_loop);
    spawn("agent-ui", ui_loop);
}

static SHELLHOOK: AtomicU32 = AtomicU32::new(0);
static KB_HOOK: AtomicIsize = AtomicIsize::new(0);
static PREVIEW: AtomicIsize = AtomicIsize::new(0);
const T_HOOKS: usize = 1;
const T_HIDE: usize = 2;
const WM_PREVIEW: u32 = WM_APP + 1;

/// window events instead of polling: show / uncloak / foreground / restore / move-end can bring a new window in; anything
/// else (destroy, hide, rename, move, cloak, minimize) only matters for a window the dock already lists
unsafe extern "system" fn win_event(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if ev >= 0x8000 && (obj != 0 || child != 0 || h.is_invalid()) { return; } // the window itself, not its parts
    // Start (the dock's own button or the Win key) brings the auto-hidden taskbar up above every topmost window: the dock
    // goes back above it. The C# agent did this ("raise"); the Rust port had lost it and the dock looked frozen under the
    // taskbar until the cursor left the bottom edge (2026-12-08)
    if ev == 0x3 && matches!(class_of(h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow") { crate::post(crate::dock::WM_RAISE); }
    // ...and while the auto-hidden taskbar slides up or shows (it rises over every topmost window): its 54 px, invisible,
    // sat on the dock's icons, and a click only landed above them (2026-12-10)
    if matches!(ev, 0x800B | 0x8002) && matches!(class_of(h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") { crate::post(crate::dock::WM_RAISE); }
    let may_add = matches!(ev, 0x8002 | 0x8018 | 0x0003 | 0x0017 | 0x000B);
    if may_add {
        if ev >= 0x8000 && unsafe { GetAncestor(h, GA_ROOT) } != h { return; }
    } else if !st().known.contains(&hv(h)) {
        return;
    }
    if ev != 0x800B { APPS_WAKE.set(); } // a move doesn't change the app list
    if ev != 0x800C { CHROME_WAKE.set(); } // a title doesn't move anything
}

/// the Win key pressed with nothing else since: released like that it opens the Omega Start panel
static WIN_ALONE: AtomicBool = AtomicBool::new(false);

/// Win+1..9 in the dock's order (the hidden taskbar's handler would follow ITS order), and the Win key alone opening the
/// dock's own Start panel instead of Windows' (2026-12-17). Win+anything else (Win+E, Win+D, Win+Shift+S) is Windows'.
unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let msg = w.0 as u32;
    if code >= 0 && (msg == WM_KEYUP || msg == WM_SYSKEYUP) {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        let injected = k.flags.0 & 0x10 != 0; // LLKHF_INJECTED: our own mask key, or another program's
        if (k.vkCode == 0x5B || k.vkCode == 0x5C) && !injected && WIN_ALONE.swap(false, Relaxed) && crate::settings::flag("/dock/win_start", true) {
            unsafe {
                keybd_event(0xE8, 0, KEYBD_EVENT_FLAGS(0), 0); // Win + a key that does nothing: Windows' Start stays shut
                keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
            }
            say(Msg::StartKey);
        }
    }
    if code >= 0 && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.vkCode == 0x5B || k.vkCode == 0x5C { if k.flags.0 & 0x10 == 0 && !WIN_ALONE.load(Relaxed) { WIN_ALONE.store(unsafe { GetAsyncKeyState(0x5B) as u16 & 0x8000 == 0 && GetAsyncKeyState(0x5C) as u16 & 0x8000 == 0 }, Relaxed); } }
        else { WIN_ALONE.store(false, Relaxed); } // Win + something: that combination is Windows'
    }
    if code >= 0 && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
        let vk = unsafe { (*(l.0 as *const KBDLLHOOKSTRUCT)).vkCode };
        let down = |k: i32| unsafe { GetAsyncKeyState(k) } as u16 & 0x8000 != 0;
        if (down(0x5B) || down(0x5C)) && !(down(0x10) || down(0x11) || down(0x12)) && (0x31..=0x39).contains(&vk) {
            unsafe {
                keybd_event(0xE8, 0, KEYBD_EVENT_FLAGS(0), 0); // unassigned "mask" key: Win released alone would open Start
                keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
            }
            let n = (vk - 0x31) as usize;
            spawn("agent-winnum", move || { com_init(true); activate_item(n) });
            return LRESULT(1); // swallowed
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn hook_wnd(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let shell = SHELLHOOK.load(Relaxed);
    if shell != 0 && msg == shell {
        // HSHELL_FLASH = HSHELL_REDRAW | HSHELL_HIGHBIT: an app wants attention
        if wp.0 & 0x7FFF == 6 && wp.0 & 0x8000 != 0 { say(Msg::Attn(lp.0 as i64)); }
        return LRESULT(0);
    }
    match msg {
        // a device came or went: batteries are re-read 2 s later (a headset brings many interfaces at once)
        WM_DEVICECHANGE if wp.0 == 0x8000 || wp.0 == 0x8004 => { DEV_DUE.store(now_ms() + 2000, Relaxed); LRESULT(1) }
        WM_TIMER if wp.0 == T_HOOKS => {
            // a game in front: no keyboard hook at all (anti-cheat safety)
            let want = !GAME.load(Relaxed) && (crate::settings::flag("/dock/win_numbers", true) || crate::settings::flag("/dock/win_start", true));
            let cur = KB_HOOK.load(Relaxed);
            unsafe {
                if want && cur == 0 {
                    if let Ok(hk) = GetModuleHandleW(None).and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), HINSTANCE(m.0), 0)) { KB_HOOK.store(hk.0 as isize, Relaxed); }
                } else if !want && cur != 0 {
                    let _ = UnhookWindowsHookEx(HHOOK(cur as *mut c_void));
                    KB_HOOK.store(0, Relaxed);
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

fn ui_loop() {
    com_init(true);
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSW { lpfnWndProc: Some(hook_wnd), hInstance: inst.into(), lpszClassName: w!("OmegaAgentHook"), ..Default::default() };
        RegisterClassW(&wc);
        let pc = WNDCLASSW {
            lpfnWndProc: Some(preview_wnd), hInstance: inst.into(), lpszClassName: w!("OmegaPreview"),
            hbrBackground: CreateSolidBrush(COLORREF(0x00141212)), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default()
        };
        RegisterClassW(&pc);
        // a hidden top-level window: the shell hook needs one (a message-only window gets no shell messages)
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("OmegaAgentHook"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, HINSTANCE(inst.0), None) else { return };
        SHELLHOOK.store(RegisterWindowMessageW(w!("SHELLHOOK")), Relaxed);
        let _ = RegisterShellHookWindow(h);
        // DEV_BROADCAST_DEVICEINTERFACE: size 32, DBT_DEVTYP_DEVICEINTERFACE (5); every interface class
        let filter: [u32; 8] = [32, 5, 0, 0, 0, 0, 0, 0];
        let _ = RegisterDeviceNotificationW(HANDLE(h.0), filter.as_ptr() as _, REGISTER_NOTIFICATION_FLAGS(4));
        SetTimer(h, T_HOOKS, 1000, None);
        // foreground · move/size end · minimize · destroy/show/hide · location/name · cloak/uncloak
        for (a, b) in [(0x3, 0x3), (0xA, 0xB), (0x16, 0x17), (0x8001, 0x8003), (0x800B, 0x800C), (0x8017, 0x8018)] {
            SetWinEventHook(a, b, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        let s = GetDpiForSystemSafe();
        if let Ok(p) = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("OmegaPreview"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, HINSTANCE(inst.0), None) {
            PREVIEW.store(p.0 as isize, Relaxed);
            PV.lock().unwrap_or_else(|e| e.into_inner()).scale = s;
            SetTimer(p, T_HIDE, 120, None);
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
#[allow(non_snake_case)]
fn GetDpiForSystemSafe() -> f32 { unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0 } }

// ---- live window previews: DWM thumbnails (the taskbar's own technique) in a small window above the icon
//   "preview <key> <x> <y>" (physical px: icon centre, top of the pill) / "preview -" to hide
#[derive(Default)]
struct Preview { key: Option<String>, thumbs: Vec<isize>, hits: Vec<(RECT, i64)>, titles: Vec<String>, hide_at: Option<Instant>, scale: f32, tracking: bool, close_hot: Option<usize> }
static PV: LazyLock<Mutex<Preview>> = LazyLock::new(Default::default);
enum PvReq { Show { key: String, wins: Vec<i64>, names: Vec<String>, x: i32, y: i32 }, Hide }
static PV_REQ: Mutex<Option<PvReq>> = Mutex::new(None);

/// previews on screen: the dock stays up while they are looked at
pub fn preview_visible() -> bool {
    let p = PREVIEW.load(Relaxed);
    p != 0 && unsafe { IsWindowVisible(HWND(p as *mut c_void)) }.as_bool()
}
pub fn preview_cmd(arg: &str) {
    let req = if arg == "-" {
        PvReq::Hide
    } else {
        let mut it = arg.rsplitn(3, ' ');
        let (Some(y), Some(x), Some(key)) = (it.next().and_then(|v| v.parse().ok()), it.next().and_then(|v| v.parse().ok()), it.next()) else { return };
        let Some(r) = app_ref(key) else { return };
        if r.wins.is_empty() || GAME.load(Relaxed) { return; }
        let names = r.wins.iter().map(|&h| title_of(hw(h))).collect();
        PvReq::Show { key: key.to_string(), wins: r.wins, names, x, y }
    };
    *PV_REQ.lock().unwrap_or_else(|e| e.into_inner()) = Some(req);
    let p = PREVIEW.load(Relaxed);
    if p != 0 { unsafe { let _ = PostMessageW(HWND(p as *mut c_void), WM_PREVIEW, WPARAM(0), LPARAM(0)); } }
}
fn close_box(t: &RECT, s: f32) -> RECT { let k = |v: f32| (v * s) as i32; RECT { left: t.right - k(20.0), top: t.top + k(1.0), right: t.right - k(2.0), bottom: t.top + k(19.0) } }
fn inside(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }
fn hide_now(h: HWND, p: &mut Preview) {
    for t in p.thumbs.drain(..) { unsafe { let _ = DwmUnregisterThumbnail(t); } }
    p.hits.clear();
    p.key = None;
    p.hide_at = None;
    p.close_hot = None;
    unsafe { let _ = ShowWindow(h, SW_HIDE); }
}
fn show_for(h: HWND, p: &mut Preview, key: String, wins: Vec<i64>, names: Vec<String>, cx: i32, top: i32) {
    p.hide_at = None;
    if p.key.as_deref() == Some(key.as_str()) && unsafe { IsWindowVisible(h) }.as_bool() { return; }
    for t in p.thumbs.drain(..) { unsafe { let _ = DwmUnregisterThumbnail(t); } }
    p.hits.clear();
    p.titles.clear();
    p.key = Some(key);
    let s = p.scale.max(1.0);
    let k = |v: f32| (v * s).round() as i32;
    let (tw_max, th_max, pad, title_h) = (k(232.0), k(140.0), k(10.0), k(22.0));
    let n = wins.len().min(4) as i32;
    let (width, height) = (pad + n * (tw_max + pad), pad + title_h + th_max + pad);
    unsafe {
        let _ = SetWindowPos(h, HWND_TOPMOST, (cx - width / 2).max(0), top - height - k(10.0), width, height, SWP_NOACTIVATE);
        SetWindowRgn(h, CreateRoundRectRgn(0, 0, width + 1, height + 1, k(22.0), k(22.0)), true);
        for i in 0..n {
            let src = hw(wins[i as usize]);
            let Ok(th) = DwmRegisterThumbnail(h, src) else { continue };
            let sz = DwmQueryThumbnailSourceSize(th).unwrap_or(SIZE { cx: 1, cy: 1 });
            let f = (tw_max as f32 / sz.cx.max(1) as f32).min(th_max as f32 / sz.cy.max(1) as f32);
            let (tw, tht) = ((sz.cx as f32 * f) as i32, (sz.cy as f32 * f) as i32);
            let (x0, y0) = (pad + i * (tw_max + pad) + (tw_max - tw) / 2, pad + title_h + (th_max - tht) / 2);
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: 0x1 | 0x4 | 0x8 | 0x10, rcDestination: RECT { left: x0, top: y0, right: x0 + tw, bottom: y0 + tht },
                opacity: 255, fVisible: TRUE, fSourceClientAreaOnly: FALSE, ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(th, &props);
            p.thumbs.push(th);
            p.hits.push((RECT { left: pad + i * (tw_max + pad), top: pad, right: pad + i * (tw_max + pad) + tw_max, bottom: pad + title_h + th_max }, wins[i as usize]));
            p.titles.push(names.get(i as usize).cloned().unwrap_or_default());
        }
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(h, None, true);
    }
}
unsafe extern "system" fn preview_wnd(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SetWindowPos/ShowWindow/BeginPaint below send messages straight back into this procedure: those nested calls find
    // the state already held (by this same thread) and go to DefWindowProc. Blocking on it here hung this thread and,
    // through PV_REQ, the command thread with it (2026-12-07: no dock icon reacted to clicks).
    let mut p = match PV.try_lock() {
        Ok(p) => p,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    };
    let (x, y) = ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
    unsafe {
        match msg {
            WM_PREVIEW => match { let req = PV_REQ.lock().unwrap_or_else(|e| e.into_inner()).take(); req } {
                Some(PvReq::Show { key, wins, names, x, y }) => show_for(h, &mut p, key, wins, names, x, y),
                Some(PvReq::Hide) => p.hide_at = Some(Instant::now() + Duration::from_millis(300)),
                None => {}
            },
            WM_TIMER if wp.0 == T_HIDE => {
                let mut c = POINT::default();
                let mut r = RECT::default();
                let over = GetCursorPos(&mut c).is_ok() && GetWindowRect(h, &mut r).is_ok() && inside(&r, c.x, c.y);
                if IsWindowVisible(h).as_bool() && p.hide_at.is_some_and(|t| Instant::now() > t) && !over { hide_now(h, &mut p); }
            }
            WM_MOUSEMOVE => {
                if !p.tracking {
                    p.tracking = true;
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                let s = p.scale.max(1.0);
                let hot = p.hits.iter().position(|(r, _)| inside(&close_box(r, s), x, y));
                if hot != p.close_hot { p.close_hot = hot; let _ = InvalidateRect(h, None, true); }
            }
            0x02A3 => {
                p.tracking = false;
                p.hide_at = Some(Instant::now() + Duration::from_millis(250));
                if p.close_hot.take().is_some() { let _ = InvalidateRect(h, None, true); }
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONUP => {
                // the X on a preview closes that window (WM_CLOSE: the app may still ask to save); elsewhere brings it front
                let s = p.scale.max(1.0);
                let target = p.hits.iter().find(|(r, _)| inside(&close_box(r, s), x, y)).map(|t| (t.1, true))
                    .or_else(|| p.hits.iter().find(|(r, _)| inside(r, x, y)).map(|t| (t.1, false)));
                if let Some((win, close)) = target {
                    hide_now(h, &mut p);
                    drop(p);
                    if close { let _ = PostMessageW(hw(win), WM_CLOSE, WPARAM(0), LPARAM(0)); } else { activate(&win.to_string(), true); }
                }
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let s = p.scale.max(1.0);
                let font = CreateFontW(-(12.0 * s) as i32, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 5, 0, w!("Segoe UI Variable Text"));
                let old = SelectObject(dc, HGDIOBJ(font.0));
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0x00F0EBEB));
                for (i, (r, _)) in p.hits.iter().enumerate() {
                    // the close button: an X drawn with lines (the "✕" glyph isn't in Segoe UI, it came out as nothing),
                    // on Windows' red under the cursor
                    let cb = close_box(r, s);
                    let hot = p.close_hot == Some(i);
                    let rg = CreateRoundRectRgn(cb.left, cb.top, cb.right + 1, cb.bottom + 1, (6.0 * s) as i32, (6.0 * s) as i32);
                    let br = CreateSolidBrush(if hot { COLORREF(0x001C2BC4) } else { COLORREF(0x00302D2D) }); // #C42B1C / #2D2D30
                    let _ = FillRgn(dc, rg, br);
                    let _ = DeleteObject(HGDIOBJ(br.0));
                    let _ = DeleteObject(HGDIOBJ(rg.0));
                    let pen = CreatePen(PS_SOLID, (1.4 * s).round().max(1.0) as i32, if hot { COLORREF(0x00FFFFFF) } else { COLORREF(0x00D8D4D4) });
                    let old_pen = SelectObject(dc, HGDIOBJ(pen.0));
                    let (cx, cy, k) = ((cb.left + cb.right) / 2, (cb.top + cb.bottom) / 2, (4.0 * s) as i32);
                    let _ = MoveToEx(dc, cx - k, cy - k, None);
                    let _ = LineTo(dc, cx + k + 1, cy + k + 1);
                    let _ = MoveToEx(dc, cx + k, cy - k, None);
                    let _ = LineTo(dc, cx - k - 1, cy + k + 1);
                    SelectObject(dc, old_pen);
                    let _ = DeleteObject(HGDIOBJ(pen.0));
                    let mut tr = RECT { left: r.left + (2.0 * s) as i32, top: r.top, right: r.right - (26.0 * s) as i32, bottom: r.top + (18.0 * s) as i32 };
                    let mut t: Vec<u16> = p.titles.get(i).map(|t| t.encode_utf16().collect()).unwrap_or_default();
                    DrawTextW(dc, &mut t, &mut tr, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
                }
                SelectObject(dc, old);
                let _ = DeleteObject(HGDIOBJ(font.0));
                let _ = EndPaint(h, &ps);
            }
            _ => { drop(p); return DefWindowProcW(h, msg, wp, lp); }
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn games_and_launchers() {
        assert!(is_game_path(r"\device\harddiskvolume5\games\rocketleague\binaries\win64\rocketleague.exe"));
        assert!(is_game_path(r"c:\riot games\valorant\live\shootergame\binaries\win64\valorant-win64-shipping.exe"));
        assert!(!is_game_path(r"c:\riot games\riot client\riotclientservices.exe"));
        assert!(!is_game_path(r"c:\program files (x86)\epic games\launcher\portal\binaries\win64\epicgameslauncher.exe"));
        assert!(!is_game_path(r"c:\program files\opera gx\opera.exe"));
    }
    #[test]
    fn omega_pill_once_per_game_session() {
        assert!(omega_due(true, None));
        assert!(!omega_due(false, None), "full-screen video: no pill");
        assert!(!omega_due(true, Some(Instant::now())), "Alt+Tab back: no pill again");
    }
    #[test]
    fn pins_follow_the_saved_order() {
        let p = |n: &str| Pin { key: n.into(), name: n.into(), lnk: format!(r"c:\pins\{n}.lnk"), target: None };
        let o = ordered(vec![p("a"), p("b"), p("c"), p("d")], &["c.lnk".into(), "a.lnk".into()]);
        assert_eq!(o.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["c", "a", "b", "d"]);
    }
    #[test]
    fn merge_like_tray_js() {
        let pins = vec![Pin { key: "opera".into(), name: "Opera".into(), lnk: "o.lnk".into(), target: None }, Pin { key: "chrome".into(), name: "Chrome".into(), lnk: "c.lnk".into(), target: None }];
        let r = |k: &str, w: Vec<i64>| RunApp { key: k.into(), name: format!("{k}!"), icon: String::new(), exe: String::new(), aumid: None, wins: w };
        let a = merge(&pins, &[r("chrome", vec![1234, 99]), r("code", vec![55])], Some("chrome"));
        assert_eq!(a.len(), 3);
        assert_eq!((a[0].key.as_str(), a[0].pin, a[0].wins.len(), a[0].active), ("opera", Some(0), 0, false));
        assert_eq!((a[1].name.as_str(), a[1].pin, a[1].wins.clone(), a[1].active), ("Chrome", Some(1), vec![1234, 99], true));
        assert_eq!((a[2].name.as_str(), a[2].pin, a[2].wins.clone()), ("code!", None, vec![55]));
    }
    #[test]
    fn lnk_carving_finds_every_shortcut() {
        let mut b = vec![1, 2, 3];
        b.extend(LNK_SIG);
        b.extend([9; 10]);
        b.extend(LNK_SIG);
        assert_eq!(lnk_starts(&b), vec![3, 33]);
    }
    #[test]
    fn live_system() {
        // the kernel's image path of this test process, its DOS form, the app list and one icon
        let me = image_path(std::process::id());
        assert!(me.ends_with(".exe") && dos_path(&me).chars().nth(1) == Some(':'), "{me}");
        com_init(true);
        let pins = ordered(read_pins(), &read_order());
        let (run, act) = list_apps(&pins, &mut Caches::default());
        let apps = merge(&pins, &run, act.as_deref());
        eprintln!("apps: {:?}", apps.iter().map(|a| (&a.name, &a.key, a.pin, a.wins.len(), a.active)).collect::<Vec<_>>());
        // every open window is grouped under its pin when the pin launches the same exe (Opera GX, rustyfiles)
        for p in &pins { assert!(run.iter().filter(|r| r.exe == p.target.clone().unwrap_or_default()).all(|r| r.key == p.key), "{}", p.key); }
        if let Some(o) = run.iter().find(|r| r.exe.ends_with("opera.exe")) { eprintln!("opera jump list: {:?}", jump_tasks(&o.exe).iter().map(|t| &t.title).collect::<Vec<_>>()); }
        let i = icon(r"C:\Windows\explorer.exe").expect("icon");
        assert!(i.w >= 32 && i.px.len() == (i.w * i.h * 4) as usize);
    }
}
