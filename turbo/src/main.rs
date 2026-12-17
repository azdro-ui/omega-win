//! Omega Turbo: captures a game window (Windows.Graphics.Capture, nothing injected into the game) and shows it again on
//! a layer above it, one frame per screen refresh. Each frame is the last real one turned to where the mouse has the
//! camera now (M1), drawn a moment before the refresh so the mouse reading is as fresh as possible. How the camera
//! follows the mouse is learnt from the frames themselves (calib.rs). The layer never takes focus or clicks and is
//! excluded from screen captures, so the game stays in front and the Turbo never captures itself. See README.md.
mod calib;
mod motion;
mod game;
mod input;
mod testgame;
mod warp;

use input::Mouse;
use std::sync::{Arc, Mutex};
use windows::{
    core::*,
    Foundation::TypedEventHandler,
    Graphics::{Capture::*, DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat}},
    Win32::{
        Foundation::*,
        Graphics::{Direct3D::*, Direct3D11::*, DirectComposition::*, Dwm::*, Dxgi::{Common::*, *}, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Performance::*, Threading::*, WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop}},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

/// QueryPerformanceCounter in 100 ns units
pub fn now100() -> i64 {
    let (mut c, mut f) = (0i64, 0i64);
    unsafe { let _ = QueryPerformanceCounter(&mut c); let _ = QueryPerformanceFrequency(&mut f); }
    (c as i128 * 10_000_000 / f as i128) as i64
}

/// The Turbo's GPU work goes ahead of the game's (2026-12-11: with the game holding the GPU, the Turbo's tiny draw
/// waited behind a whole game frame: Present 4 ms median, 13 ms p95, half the refreshes missed). Two levers that need no
/// administrator: the device's GPU thread priority, and the process's GPU scheduling class. Returns what took.
fn gpu_first(dxgi: &IDXGIDevice) -> String {
    let mut got = vec![];
    // the highest the system accepts, from 7 down
    if let Some(p) = (1..=7).rev().find(|p| unsafe { dxgi.SetGPUThreadPriority(*p) }.is_ok()) { got.push(format!("prioridade de GPU {p}")); }
    unsafe {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        if let Ok(lib) = LoadLibraryW(w!("gdi32.dll")) {
            if let Some(f) = GetProcAddress(lib, s!("D3DKMTSetProcessSchedulingPriorityClass")) {
                let f: extern "system" fn(HANDLE, i32) -> i32 = std::mem::transmute(f);
                // 5 realtime (needs administrator), 4 high, 3 above normal
                if let Some(c) = [5, 4, 3].into_iter().find(|c| f(GetCurrentProcess(), *c) >= 0) { got.push(format!("classe de GPU {}", ["", "", "", "acima do normal", "alta", "tempo real"][c as usize])); }
            }
        }
    }
    if got.is_empty() { "sem prioridade de GPU".into() } else { got.join(", ") }
}

pub fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut d, mut c) = (None, None);
    unsafe { D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))? };
    Ok((d.unwrap(), c.unwrap()))
}

/// The test target writes times into its top-left pixels: per row 64 blocks of 4×4 px, one per bit (MSB first).
pub const STAMP_BITS: i32 = 64;
pub const STAMP_PX: i32 = 4;

struct Opts { no_priority: bool, flow: bool, pano: bool, walk: bool, objects: bool, sim: bool, warp: bool, hud: bool, flat: bool, predict: f64, margin: i64, secs: f64, auto: bool, upscale: Option<bool> }

fn main() {
    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    let a: Vec<String> = std::env::args().collect();
    let flag = |k: &str| a.iter().any(|x| x == k);
    let arg = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned();
    let num = |k: &str, d: f64| arg(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let extras = testgame::Extras { walk: flag("--walk"), objects: flag("--objects"), load: num("--load", 0.0) as u32 };
    let r = if flag("--testgame") { testgame::run(num("--fps", 40.0), flag("--fullscreen"), num("--secs", 15.0), flag("--sim"), extras) }
        else if let Some(t) = arg("--pass").or_else(|| arg("--hwnd").map(|h| format!("#{h}"))) {
            // --hwnd <n> --auto: started by the dock when a game comes to the front; runs until the game closes
            let auto = flag("--auto");
            let upscale = if flag("--upscale") { Some(true) } else if flag("--no-upscale") { Some(false) } else { None };
            pass(&t, Opts { no_priority: flag("--no-priority"), flow: !flag("--no-flow"), pano: !flag("--no-pano"), walk: extras.walk, objects: extras.objects, sim: flag("--sim"), warp: !flag("--no-warp"), hud: !flag("--no-hud"), flat: flag("--flat"), predict: num("--predict", 1.0),
                margin: (num("--margin", 1.0) * 1e4) as i64, secs: if auto { 0.0 } else { num("--secs", 20.0) }, auto, upscale })
        }
        else if flag("--list") { for (_, t) in windows_list() { println!("{t}"); } Ok(()) }
        else { println!("omega-turbo --list | --testgame [--sim] [--fps 40] [--fullscreen] [--secs 15] | --pass <parte do título> | --hwnd <n> [--auto] [--upscale|--no-upscale] [--sim] [--no-warp] [--no-hud] [--flat] [--predict 0..1 (1)] [--margin ms] [--secs 20 (0 = até o jogo fechar)]"); Ok(()) };
    if let Err(e) = r { eprintln!("erro: {e}"); std::process::exit(1); }
}

fn windows_list() -> Vec<(HWND, String)> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = unsafe { &mut *(l.0 as *mut Vec<(HWND, String)>) };
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
        if n > 0 && unsafe { IsWindowVisible(h) }.as_bool() { v.push((h, String::from_utf16_lossy(&buf[..n]))); }
        TRUE
    }
    let mut v: Vec<(HWND, String)> = vec![];
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize)); }
    v.retain(|(_, t)| t != "Omega Turbo");
    v
}

/// the target's client area on screen, and where it sits inside the captured image (which covers DWM's frame bounds)
fn client_area(h: HWND) -> (RECT, POINT) {
    unsafe {
        let mut c = RECT::default(); let _ = GetClientRect(h, &mut c);
        let mut o = POINT::default(); let _ = ClientToScreen(h, &mut o);
        let mut fb = RECT::default();
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut fb as *mut _ as *mut _, size_of::<RECT>() as u32);
        (RECT { left: o.x, top: o.y, right: o.x + c.right, bottom: o.y + c.bottom }, POINT { x: o.x - fb.left, y: o.y - fb.top })
    }
}

unsafe extern "system" fn layer_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }

/// a topmost layer that never activates, lets every click through and stays out of screen captures
fn layer_window(r: RECT) -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let class = w!("OmegaTurboLayer");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(layer_proc), hInstance: inst.into(), lpszClassName: class, ..Default::default() });
        let ex = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP;
        let h = CreateWindowExW(ex, class, w!("Omega Turbo"), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, inst, None)?;
        SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?;
        let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
        // hidden until the reprojection is ready: until then the game shows on its own, with nothing added
        SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)?;
        Ok(h)
    }
}

/// the next vertical blank at or after t (100 ns) and the refresh period, from DWM's timing
fn vblank_after(t: i64) -> Option<(i64, i64)> {
    let mut i = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    unsafe { DwmGetCompositionTimingInfo(None, &mut i).ok()? };
    let mut f = 0i64; unsafe { let _ = QueryPerformanceFrequency(&mut f); }
    let to100 = |q: u64| (q as i128 * 10_000_000 / f as i128) as i64;
    let (vb, per) = (to100(i.qpcVBlank), to100(i.qpcRefreshPeriod));
    if per <= 0 { return None; }
    Some((vb + ((t - vb) as f64 / per as f64).ceil() as i64 * per, per))
}

/// waits until t (100 ns): a high-resolution timer for most of it, then a short spin for the last 0.3 ms
fn sleep_until(timer: HANDLE, t: i64) {
    let left = t - now100();
    if left > 5_000 {
        let due = -(left - 3_000);
        unsafe { if SetWaitableTimer(timer, &due, 0, None, None, false).is_ok() { WaitForSingleObject(timer, 100); } }
    }
    while now100() < t { std::hint::spin_loop(); }
}

/// a texture to a 32-bit BMP (test aid)
fn dump(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, (w, h): (i32, i32), path: &str) -> Result<()> {
    let st = staging(dev, w, h)?;
    unsafe {
        ctx.CopyResource(&st, tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let src = std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * h as usize);
        let mut out = Vec::with_capacity(54 + (w * h * 4) as usize);
        let size = 54 + (w * h * 4) as u32;
        out.extend_from_slice(b"BM"); out.extend_from_slice(&size.to_le_bytes()); out.extend_from_slice(&[0; 4]); out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes()); out.extend_from_slice(&w.to_le_bytes()); out.extend_from_slice(&(-h).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); out.extend_from_slice(&32u16.to_le_bytes()); out.extend_from_slice(&[0; 24]);
        for y in 0..h as usize { out.extend_from_slice(&src[y * m.RowPitch as usize..][..w as usize * 4]); }
        ctx.Unmap(&st, 0);
        std::fs::write(path, out).map_err(|e| Error::new(E_FAIL, e.to_string()))
    }
}

fn median(v: &[f64]) -> f64 { pct(v, 0.5) }
fn pct(v: &[f64], p: f64) -> f64 {
    if v.is_empty() { return f64::NAN; }
    let mut s = v.to_vec(); s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() - 1) as f64 * p).round() as usize]
}

/// one real frame as the Turbo saw it
#[derive(Clone, Copy, Default)]
struct Real { id: u64, arrive: i64, present: i64, sample: i64, dx: f32, dy: f32, moved: bool,
    /// the share of the picture's blocks that agree on the turn
    agree: f32 }
/// one frame the Turbo showed
#[derive(Clone, Copy)]
struct Shown { vb: i64, call: i64, done: i64, frame: u64, yaw: f32, f: f32 }

struct Shared {
    fr: Option<warp::Frames>, size: (i32, i32),
    frame: u64, arrive: i64, focal: Option<f64>,
    /// the fit in use: the live one once it is good, else what was remembered from the last session (checked live)
    fit: Option<calib::Fit>,
    /// learnt in this session
    live: Option<calib::Fit>,
    /// remembered from the last session with this game (~/.omega/turbo/games.json)
    saved: Option<game::Learnt>,
    /// does the picture follow the mouse right now (false in a menu, the map, with a cursor)
    ok_now: bool,
    /// the panel's upscaling switch (or the command line's)
    upscale: bool,
    reals: Vec<Real>, shown: Vec<Shown>, stop: bool,
    /// crosshair checks on the test target: (checked, still in place)
    hud_check: (u32, u32),
    /// the game's own frame rate (frames reaching the Turbo, smoothed)
    fps: f64,
    /// seconds: in all, with the layer showing, and hidden because: still learning / game already fast / a menu,
    /// a cursor or another window in front
    time: [f64; 7],
    state: &'static str,
    /// when the state changed and to what (the session's log)
    changes: Vec<(i64, &'static str)>,
    /// the layer's size the last time it drew, and the game picture's (they differ when upscaling)
    out: ((i32, i32), (i32, i32)),
    /// Turbo 2's switches: the left-over motion (objects, walking) and the panorama for revealed edges
    flow: bool, pano: bool,
    /// the panorama's age stamp of the newest real frame (1..255)
    stamp: u8,
    /// the moving object's edges as shown (test target with --objects): (when on screen, left, right) in px
    obj: Vec<(i64, f32, f32)>,
}
// D3D objects are used from the capture and presenter threads; the device is multithread-protected
unsafe impl Send for Shared {}

/// what the capture thread keeps between frames: read-back textures (two slots: each is read one frame later, so the
/// read never waits for the GPU), the previous small picture, and the last left-over motion per block
struct Cap {
    slots: [Option<Slot>; 2], i: usize, prev: Option<(u64, i64, motion::Lum)>, learn: Option<warp::Learn>,
    lock: Vec<f32>, resid: Vec<(f32, f32)>, focals: Vec<f32>,
}
struct Slot { id: u64, arrive: i64, size: (i32, i32), stamp: ID3D11Texture2D, small: ID3D11Texture2D }
unsafe impl Send for Cap {}

fn staging(dev: &ID3D11Device, w: i32, h: i32) -> Result<ID3D11Texture2D> { staging_fmt(dev, w, h, DXGI_FORMAT_B8G8R8A8_UNORM) }
fn staging_fmt(dev: &ID3D11Device, w: i32, h: i32, fmt: DXGI_FORMAT) -> Result<ID3D11Texture2D> {
    let d = D3D11_TEXTURE2D_DESC { Width: w as u32, Height: h as u32, MipLevels: 1, ArraySize: 1, Format: fmt,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..Default::default() };
    let mut t = None; unsafe { dev.CreateTexture2D(&d, None, Some(&mut t))? }; Ok(t.unwrap())
}

/// maps a staging texture without waiting; None while the GPU hasn't finished the copy
fn with_map<R>(ctx: &ID3D11DeviceContext, t: &ID3D11Texture2D, f: impl FnOnce(&[u8], usize) -> R) -> Option<R> {
    unsafe {
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(t, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut m)).ok()?;
        let mut d = D3D11_TEXTURE2D_DESC::default(); t.GetDesc(&mut d);
        let r = f(std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * d.Height as usize), m.RowPitch as usize);
        ctx.Unmap(t, 0);
        Some(r)
    }
}

fn stamps(px: &[u8], pitch: usize) -> Option<(i64, i64)> {
    let row = |r: i32| -> Option<i64> {
        let y = (r * STAMP_PX + STAMP_PX / 2) as usize;
        let mut v: i64 = 0;
        for i in 0..STAMP_BITS {
            let g = px[y * pitch + ((i * STAMP_PX + STAMP_PX / 2) * 4) as usize + 1];
            if g > 90 && g < 160 { return None; }   // a block is either clearly white or clearly black
            v = (v << 1) | (g >= 160) as i64;
        }
        (v > 0).then_some(v)
    };
    Some((row(0)?, row(1)?))
}

fn find_target(want: &str) -> Result<(HWND, String)> {
    if let Some(h) = want.strip_prefix('#').and_then(|n| n.parse::<isize>().ok()) {
        let h = HWND(h as *mut _);
        if !unsafe { IsWindow(h) }.as_bool() { return Err(Error::new(E_FAIL, "a janela do jogo não existe mais")); }
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
        return Ok((h, String::from_utf16_lossy(&buf[..n])));
    }
    let low = want.to_lowercase();
    windows_list().into_iter().find(|(_, t)| t.to_lowercase().contains(&low))
        .ok_or_else(|| Error::new(E_FAIL, format!("nenhuma janela com \"{want}\" no título (veja --list)")))
}
/// the whole monitor the window is on
fn monitor_rect(h: HWND) -> RECT {
    unsafe {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
        mi.rcMonitor
    }
}
/// a mouse cursor showing over the game: a menu, the map, a shop. In play, games hide it in ways that don't all clear
/// CURSOR_SHOWING (2026-12-11: a session stayed hidden 99% of the time): an empty cursor, or the cursor held in a tiny
/// clip rectangle (the usual mouse-look) count as no cursor.
fn cursor_over(r: &RECT) -> bool {
    let mut ci = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    unsafe {
        if GetCursorInfo(&mut ci).is_err() || ci.flags.0 & CURSOR_SHOWING.0 == 0 || ci.hCursor.is_invalid() { return false; }
        let p = ci.ptScreenPos;
        if p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom { return false; }
        let mut clip = RECT::default();
        !(GetClipCursor(&mut clip).is_ok() && clip.right - clip.left < 64 && clip.bottom - clip.top < 64)
    }
}
/// the game is in front: its window, or another window of the same program (some engines put a child or a second
/// top-level window in front of the one that renders)
fn in_front(target: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg == target { return true; }
        let (mut a, mut b) = (0u32, 0u32);
        GetWindowThreadProcessId(fg, Some(&mut a));
        GetWindowThreadProcessId(target, Some(&mut b));
        a != 0 && a == b
    }
}
fn area(r: &RECT) -> i64 { ((r.right - r.left) as i64).max(0) * ((r.bottom - r.top) as i64).max(0) }

fn pass(want: &str, o: Opts) -> Result<()> {
    let (target, title) = find_target(want)?;
    let key = game::exe_key(target);
    let settings = game::settings();
    if let Some(why) = game::refused(&settings, &key) { println!("Turbo não iniciado ({key}): {why}."); return Ok(()); }
    let saved = game::recall(&key);
    println!("alvo: {title} ({key}) · mouse {} · reprojeção {}{}", if o.sim { "simulado" } else { "real" }, if o.warp { "ligada" } else { "desligada" },
        if saved.is_some() { " · lembrando a última sessão com este jogo" } else { "" });
    let upscale_cli = o.upscale;
    let mouse = if o.sim { Mouse::Sim } else { input::raw() };
    let (dev, ctx) = device()?;
    unsafe {
        let _ = ctx.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let dxgi: IDXGIDevice = dev.cast()?;
        if !o.no_priority { println!("{}", gpu_first(&dxgi)); }
        let rtdev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
        let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(target)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&rtdev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, item.Size()?)?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        // Windows 11 delivers window captures at most every ~16.7 ms by default: ask for every frame
        let _ = session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 10_000 });

        let (cr, _) = client_area(target);
        let (w, h) = (cr.right - cr.left, cr.bottom - cr.top);
        let layer = layer_window(cr)?;
        let desc = DXGI_SWAP_CHAIN_DESC1 { Width: w as u32, Height: h as u32, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_STRETCH, SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE, Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32, ..Default::default() };
        let sc = CreateDXGIFactory1::<IDXGIFactory2>()?.CreateSwapChainForComposition(&dev, &desc, None)?;
        sc.cast::<IDXGISwapChain2>()?.SetMaximumFrameLatency(1)?;
        let dc: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
        let tgt = dc.CreateTargetForHwnd(layer, true)?;
        let vis = dc.CreateVisual()?;
        vis.SetContent(&sc)?; tgt.SetRoot(&vis)?; dc.Commit()?;

        let shared = Arc::new(Mutex::new(Shared { fr: None, size: (0, 0), frame: 0, arrive: 0, focal: None, fit: None, live: None, saved, ok_now: true,
            upscale: upscale_cli.unwrap_or(game::flag(&settings, "/turbo/upscale", false)), reals: vec![], shown: vec![], stop: false, hud_check: (0, 0), fps: 0.0,
            time: [0.0; 7], state: "aprendendo", changes: vec![], out: ((0, 0), (0, 0)), flow: o.flow, pano: o.pano, stamp: 1, obj: vec![] }));

        // ---- capture thread: keep the newest real frame, measure how the picture moved, learn the mouse → camera fit
        let cap = Mutex::new(Cap { slots: [None, None], i: 0, prev: None, learn: None, lock: vec![], resid: vec![], focals: vec![] });
        let (sh, m2, env) = (shared.clone(), mouse.clone(), SendBox((dev.clone(), ctx.clone(), rtdev.clone(), target)));
        let pool_size = Mutex::new(item.Size()?);
        pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |fp, _| {
            let arrive = now100();
            let Some(fp) = fp.as_ref() else { return Ok(()) };
            let f = fp.TryGetNextFrame()?;
            let tex: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            let (d2, c2, rt2, target) = env.get();
            if let Err(e) = on_frame(&sh, &mut cap.lock().unwrap(), d2, c2, &m2, *target, &tex, arrive) { eprintln!("quadro: {e}"); }
            let content = f.ContentSize()?;
            let mut ps = pool_size.lock().unwrap();
            if content != *ps { fp.Recreate(rt2, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, content)?; *ps = content; }
            Ok(())
        }))?;
        session.StartCapture()?;

        // ---- presenter thread: one frame per refresh, a moment before it, turned to where the mouse has the camera now
        let (sh, m2, env) = (shared.clone(), mouse.clone(), SendBox((dev.clone(), ctx.clone(), sc.clone(), layer, target)));
        let (warp_on, predict, margin, use_hud, flat, sim) = (o.warp, o.predict, o.margin, o.hud, o.flat, o.sim);
        let presenter = std::thread::spawn(move || -> Result<()> {
            let (d2, c2, sc, layer, target) = env.take();
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL); // the refresh deadline is its whole job
            let (mut visible, mut switched, mut last_t) = (false, 0i64, now100());
            let warp = warp::Warp::new(&d2)?;
            let timer = CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)?;
            let (mut sc_size, mut layer_rect) = ((0, 0), RECT::default());
            // the crosshair check (test target only): a 48×48 copy of the centre, read a few frames later
            let check = staging(&d2, 48, 48)?;
            let (mut pending, mut n) = (false, 0u64);
            // the moving object check (--objects): one row below the crosshair, read a few frames later
            let (mut row, mut row_at): (Option<(ID3D11Texture2D, i32)>, i64) = (None, 0);
            let objects = o.objects;
            loop {
                let Some((mut vb, per)) = vblank_after(now100()) else { std::thread::sleep(std::time::Duration::from_millis(1)); continue };
                // ---- should the layer be up? Only when it helps:
                //  · in a window smaller than the screen with upscaling on: always (it fills the screen);
                //  · otherwise, when the turn is learnt and the picture follows the mouse right now, and the game runs
                //    below 85% of the screen's rate (close to it there are no gaps to fill, and the capture adds a refresh);
                //  · never over a menu with a cursor or when another window is in front (Alt+Tab).
                // Showing waits a second after the last switch (no flicker on the edge); hiding is immediate.
                // --no-warp keeps it up, for measuring.
                let t = now100();
                let (cr, _) = client_area(target);
                let mon = monitor_rect(target);
                let mut s = sh.lock().unwrap();
                if s.stop { break; }
                if s.fr.is_none() { drop(s); std::thread::sleep(std::time::Duration::from_millis(5)); continue; }
                let upscale = s.upscale && area(&cr) * 10 < area(&mon) * 9;
                let front = sim || in_front(target);
                let cursor = !sim && cursor_over(&cr);
                let ready = s.fit.is_some_and(|f| f.r >= calib::R_MIN);
                let warping = warp_on && ready && s.ok_now;
                let fast = s.fps >= 0.85 * 1e7 / per as f64;
                let want = !warp_on || (front && !cursor && (upscale || (warping && !fast)));
                let dt = (t - last_t) as f64 / 1e7; last_t = t;
                s.time[0] += dt;
                // each reason on its own (they used to share one line, and a session hidden 99% of the time couldn't say why)
                let why = if want && visible { 1 } else if !front { 4 } else if cursor { 5 } else if ready && !s.ok_now { 6 } else if !ready { 2 } else if fast { 3 } else { 6 };   // last: wanted again, waiting the 1 s before showing
                s.time[why] += dt;
                let state = STATES[why];
                if state != s.state { s.changes.push((t, state)); }
                s.state = state;
                if !want && visible { visible = false; switched = t; let _ = ShowWindowAsync(layer, SW_HIDE); }
                if want && !visible && t - switched > 10_000_000 { visible = true; switched = t; }
                if !visible { drop(s); std::thread::sleep(std::time::Duration::from_millis(15)); continue; }
                drop(s);
                // ---- a moment before the refresh: draw with the freshest mouse
                if vb - margin < now100() + 2_000 { vb += per; }
                sleep_until(timer, vb - margin);
                let t = now100();
                let mut s = sh.lock().unwrap();
                if s.stop { break; }
                if s.fr.is_none() { continue; }
                let rect = if upscale { mon } else { cr };
                let out = (rect.right - rect.left, rect.bottom - rect.top);
                if out.0 < 16 || out.1 < 16 { continue; }
                if rect != layer_rect { let _ = SetWindowPos(layer, HWND_TOPMOST, rect.left, rect.top, out.0, out.1, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); layer_rect = rect; }
                if out != sc_size {
                    sc.ResizeBuffers(0, out.0 as u32, out.1 as u32, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT)?;
                    sc_size = out;
                }
                let size = s.size;
                let fitting = if upscale { warp::Fitting::upscale(size, out, 0.5) } else { warp::Fitting::same(size) };
                // the focal length (field of view) once learnt; until then a very long one, which turns into a flat shift
                let fl = s.focal.unwrap_or(size.0 as f64 * 50.0);
                let (mut yaw, mut pitch, mut fori) = (0f64, 0f64, (0f32, 0f32));
                if let (true, Some(f)) = (warping, s.fit) {
                    // where the mouse will be when this frame reaches the screen (composed: the refresh after vb)
                    let ahead = predict * ((vb + per) - t) as f64 / 1e7;
                    let (now, rate) = (m2.at(t), m2.rate(t));
                    let (cx, cy) = (now.0 + rate.0 * ahead, now.1 + rate.1 * ahead);
                    let r = m2.at(s.arrive - f.lag);
                    // k is the picture's movement at the centre per count: the turn is k·counts/f radians, the other way
                    yaw = -f.kx * (cx - r.0) / fl; pitch = -f.ky * (cy - r.1) / fl;
                    fori = ((-f.kx * r.0 / fl) as f32, (-f.ky * r.1 / fl) as f32);
                }
                // the left-over motion runs for the time since this real frame arrived, at most a real frame and a half
                let tau = if s.fps > 1.0 { (((vb + per) - s.arrive) as f64 / 1e7).clamp(0.0, 1.5 / s.fps) as f32 } else { 0.0 };
                let tb = warping && s.focal.is_some() && s.fit.is_some_and(|f| f.r >= calib::R_MIN);
                let bb: ID3D11Texture2D = sc.GetBuffer(0)?;
                let mut rtv = None; d2.CreateRenderTargetView(&bb, None, Some(&mut rtv))?;
                let view = warp::View { yaw: yaw as f32, pitch: pitch as f32, f: fl as f32, hud: use_hud, flat, tau, flow: tb && s.flow, pano: tb && s.pano, fori, stamp: s.stamp };
                warp.draw(&c2, &rtv.unwrap(), s.fr.as_ref().unwrap(), size, view, fitting);
                n += 1;
                // OMEGA_TURBO_DUMP=<file.bmp>: the 480th frame the Turbo draws, saved as it is (for looking at it in tests,
                // since the layer stays out of screen captures)
                if n == 480 { if let Ok(path) = std::env::var("OMEGA_TURBO_DUMP") { let _ = dump(&d2, &c2, &bb, out, &path); } }
                if sim && !upscale {
                    if pending {
                        let r = with_map(&c2, &check, |px, pitch| {
                            // magenta pixels on the crosshair's two bars (centre ±2 px) versus anywhere else
                            let (mut on, mut off) = (0, 0);
                            for y in 0..48 { for x in 0..48 {
                                let p = &px[y * pitch + x * 4..];
                                if p[2] > 200 && p[1] < 60 && p[0] > 200 { if (x as i32 - 24).abs() <= 2 || (y as i32 - 24).abs() <= 2 { on += 1 } else { off += 1 } }
                            } }
                            on >= 30 && off < 10
                        });
                        if let Some(ok) = r { pending = false; s.hud_check.0 += 1; s.hud_check.1 += ok as u32; }
                    } else if n % 12 == 0 && (yaw * fl).abs() > 10.0 {
                        let b = D3D11_BOX { left: (sc_size.0 / 2 - 24) as u32, top: (sc_size.1 / 2 - 24) as u32, right: (sc_size.0 / 2 + 24) as u32, bottom: (sc_size.1 / 2 + 24) as u32, front: 0, back: 1 };
                        c2.CopySubresourceRegion(&check, 0, 0, 0, 0, &bb, 0, Some(&b));
                        pending = true;
                    }
                    if objects {
                        if row_at > 0 {
                            // the orange object's left and right edges on that row (not touching the picture's sides)
                            let w = row.as_ref().map_or(0, |r| r.1);
                            let r = with_map(&c2, &row.as_ref().unwrap().0, |px, _| {
                                let xs: Vec<usize> = (0..w as usize).filter(|&x| { let p = &px[x * 4..]; p[2] > 220 && p[1] > 100 && p[1] < 185 && p[0] < 70 }).collect();
                                (xs.len() >= 4).then(|| (xs[0], xs[xs.len() - 1]))
                            });
                            if let Some(e) = r { if let Some((l, rr)) = e { if l > 0 && rr + 1 < w as usize { s.obj.push((row_at, l as f32, rr as f32 + 1.0)); } } row_at = 0; }
                        } else if n % 4 == 2 {
                            if row.as_ref().map_or(true, |r| r.1 != sc_size.0) { row = Some((staging(&d2, sc_size.0, 1)?, sc_size.0)); }
                            let y = (sc_size.1 / 2 + 40) as u32;
                            let b = D3D11_BOX { left: 0, top: y, right: sc_size.0 as u32, bottom: y + 1, front: 0, back: 1 };
                            c2.CopySubresourceRegion(&row.as_ref().unwrap().0, 0, 0, 0, 0, &bb, 0, Some(&b));
                            row_at = vb + per;   // composed: on screen the refresh after the one it's presented for
                        }
                    }
                }
                let frame = s.frame;
                s.out = (out, size);
                drop(s);
                let call = now100();
                sc.Present(0, DXGI_PRESENT(0)).ok()?;
                let done = now100();
                // shown only once a frame is in the swapchain, so it never flashes an empty layer
                if !IsWindowVisible(layer).as_bool() { let _ = ShowWindowAsync(layer, SW_SHOWNOACTIVATE); }
                sh.lock().unwrap().shown.push(Shown { vb, call, done, frame, yaw: yaw as f32, f: fl as f32 });
            }
            Ok(())
        });

        // ---- this thread: progress lines, the panel's switches, remembering what was learnt
        let end = if o.secs > 0.0 { now100() + (o.secs * 1e7) as i64 } else { i64::MAX };
        let every = if o.auto { 100_000_000 } else { 10_000_000 };   // the dock's log: a line every 10 s
        let mut msg = MSG::default();
        let (mut last_print, mut last_check, mut last_save) = (now100(), now100(), now100());
        let (started, mut last_change) = (now100(), 0i64);
        let remember = |s: &Shared| if let Some(f) = s.live.filter(|f| f.r >= calib::R_MIN) { game::remember(&key, &game::Learnt::from(&f, s.focal, s.size.0)); };
        while now100() < end && IsWindow(target).as_bool() {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            std::thread::sleep(std::time::Duration::from_millis(5));
            let now = now100();
            if now - last_check >= 20_000_000 {
                last_check = now;
                let v = game::settings();
                if let Some(why) = game::refused(&v, &key) { println!("parando: {why}"); break; }
                let mut s = shared.lock().unwrap();
                s.upscale = upscale_cli.unwrap_or(game::flag(&v, "/turbo/upscale", false));
                // a long session keeps only the last minute of detail (the fit needs 20 s)
                let old = now - 600_000_000;
                s.reals.retain(|r| r.arrive > old);
                s.shown.retain(|x| x.done > old);
            }
            if now - last_save >= 300_000_000 { last_save = now; remember(&shared.lock().unwrap()); }
            // the state's changes, at most a line a second (the dock's log says why it hid, when)
            if now - last_change >= 10_000_000 {
                let mut s = shared.lock().unwrap();
                if let Some(&(_, st)) = s.changes.last() {
                    let n = s.changes.len();
                    println!("[{:>6.1} s] {st}{}", (now - started) as f64 / 1e7, if n > 1 { format!(" ({n} trocas no último segundo)") } else { String::new() });
                    s.changes.clear();
                    last_change = now;
                }
            }
            if now - last_print >= every {
                last_print = now;
                let s = shared.lock().unwrap();
                let recent = |t: i64| t > now - every;
                println!("{:>4} q/s do jogo · {:>4} mostrados/s · {} · {}", s.reals.iter().filter(|r| recent(r.arrive)).count() * 10_000_000 / every as usize,
                    s.shown.iter().filter(|x| recent(x.done)).count() * 10_000_000 / every as usize, s.state,
                    s.fit.map_or("aprendendo o mouse…".into(), |f| format!("mouse→câmera: atraso {:.1} ms, {:.3} px/contagem, confiança {:.3}", f.lag as f64 / 1e4, f.kx, f.r)));
            }
        }
        shared.lock().unwrap().stop = true;
        let _ = presenter.join();
        let _ = session.Close(); let _ = pool.Close();
        let _ = DestroyWindow(layer);
        let s = shared.lock().unwrap();
        remember(&s);
        report(&s, o.sim);
        record(&s, &key, o.sim);
        if o.sim && o.objects { report_object(&s, o.walk); }
    }
    Ok(())
}

/// moves D3D handles and window handles into the capture and presenter threads (methods, not `.0`: a closure that
/// named the field would capture just the field, which isn't Send)
struct SendBox<T>(T);
impl<T> SendBox<T> { fn get(&self) -> &T { &self.0 } fn take(self) -> T { self.0 } }
unsafe impl<T> Send for SendBox<T> {}
unsafe impl<T> Sync for SendBox<T> {}

#[allow(clippy::too_many_arguments)]
fn on_frame(sh: &Mutex<Shared>, cap: &mut Cap, dev: &ID3D11Device, ctx: &ID3D11DeviceContext, mouse: &Mouse, target: HWND, tex: &ID3D11Texture2D, arrive: i64) -> Result<()> {
    unsafe {
        let (cr, off) = client_area(target);
        let (w, h) = (cr.right - cr.left, cr.bottom - cr.top);
        if w < 64 || h < 64 { return Ok(()); }
        let mut d = D3D11_TEXTURE2D_DESC::default(); tex.GetDesc(&mut d);
        let bx = D3D11_BOX { left: off.x.max(0) as u32, top: off.y.max(0) as u32, front: 0, right: ((off.x + w) as u32).min(d.Width), bottom: ((off.y + h) as u32).min(d.Height), back: 1 };
        let slot_i = cap.i; cap.i ^= 1;
        // the newest real frame, for the presenter; its small copy and its place in the panorama
        let (ssize, grid, _pano) = {
            let mut s = sh.lock().unwrap();
            if s.size != (w, h) || s.fr.is_none() {
                s.fr = Some(warp::Frames::new(dev, ctx, w, h)?); s.size = (w, h);
                cap.prev = None; cap.lock.clear(); cap.resid.clear(); cap.focals.clear();
                // what was learnt last time, in this window's pixels, until the live fit is good (checked live below)
                if let (None, Some(l)) = (s.live.filter(|f| f.r >= calib::R_MIN), s.saved) {
                    let (f, focal) = l.fit(w);
                    s.fit = Some(f);
                    if s.focal.is_none() { s.focal = focal; }
                }
            }
            let s = &mut *s;   // field by field from here (the frames and the counters are borrowed together)
            let fr = s.fr.as_ref().unwrap();
            let ssize = fr.ssize;
            if cap.slots[slot_i].as_ref().map_or(true, |s| s.size != (w, h)) {
                cap.slots[slot_i] = Some(Slot { id: 0, arrive: 0, size: (w, h), stamp: staging(dev, STAMP_BITS * STAMP_PX, 2 * STAMP_PX)?, small: staging_fmt(dev, ssize.0 as i32, ssize.1 as i32, DXGI_FORMAT_R8G8B8A8_UNORM)? });
            }
            let cur = fr.cur.clone();
            ctx.CopySubresourceRegion(&cur, 0, 0, 0, 0, tex, 0, Some(&bx));
            fr.shrink(ctx, (w, h));
            // HUD mask: a vote whenever the camera turned at least 6 px between the previous real frame and this one
            if let Some(f) = s.fit.filter(|f| f.r >= calib::R_MIN) {
                let (a, b) = (mouse.at(s.arrive - f.lag), mouse.at(arrive - f.lag));
                if (f.kx * (b.0 - a.0)).hypot(f.ky * (b.1 - a.1)) > 6.0 {
                    if cap.learn.is_none() { cap.learn = Some(warp::Learn::new(dev)?); }
                    cap.learn.as_ref().unwrap().vote(ctx, fr, (w, h), 0.05);
                }
            }
            // the panorama: this frame, where the camera pointed when the game drew it
            let pano = if let (true, Some(f), Some(focal)) = (s.pano, s.fit.filter(|f| f.r >= calib::R_MIN), s.focal) {
                let m = mouse.at(arrive - f.lag);
                s.stamp = s.stamp % 255 + 1;
                fr.to_pano(ctx, (w, h), focal as f32, ((-f.kx * m.0 / focal) as f32, (-f.ky * m.1 / focal) as f32), s.stamp);
                true
            } else { false };
            ctx.CopySubresourceRegion(&fr.prev, 0, 0, 0, 0, &cur, 0, None);
            // the game's frame rate, smoothed over ~10 frames
            if s.arrive > 0 && arrive > s.arrive { let f = 1e7 / (arrive - s.arrive) as f64; s.fps = if s.fps == 0.0 { f } else { s.fps * 0.9 + f * 0.1 }; }
            s.frame += 1; s.arrive = arrive;
            let slot = cap.slots[slot_i].as_mut().unwrap();
            slot.id = s.frame; slot.arrive = arrive;
            let b = |l: i32, t: i32, r: i32, btm: i32| D3D11_BOX { left: l as u32, top: t as u32, right: r as u32, bottom: btm as u32, front: 0, back: 1 };
            ctx.CopySubresourceRegion(&slot.stamp, 0, 0, 0, 0, &cur, 0, Some(&b(0, 0, STAMP_BITS * STAMP_PX, 2 * STAMP_PX)));
            ctx.CopyResource(&slot.small, &fr.small);
            (ssize, fr.grid, pano)
        };
        // the previous frame's read-back (copied a frame ago, so normally ready): stamps and its small picture
        let Some(prev) = cap.slots[slot_i ^ 1].as_ref().filter(|p| p.id > 0) else { return Ok(()) };
        let st = with_map(ctx, &prev.stamp, |px, pitch| stamps(px, pitch)).flatten();
        let Some(lum) = with_map(ctx, &prev.small, |px, pitch| motion::Lum::from_bgra(px, pitch, ssize.0 as usize, ssize.1 as usize)) else { return Ok(()) };
        let mut real = Real { id: prev.id, arrive: prev.arrive, ..Default::default() };
        if let Some((p, sm)) = st { real.present = p; real.sample = sm; }
        let (fit, focal, flow_on) = { let s = sh.lock().unwrap(); (s.fit, s.focal, s.flow) };
        if let Some((last_id, last_arrive, last)) = &cap.prev {
            if *last_id + 1 == prev.id && last.w == lum.w && last.h == lum.h {
                // where the mouse says the picture went: the search starts there (big flicks at a low frame rate)
                let prior = fit.filter(|f| f.r >= calib::R_MIN).map(|f| {
                    let (a, b) = (mouse.at(last_arrive - f.lag), mouse.at(prev.arrive - f.lag));
                    ((f.kx * (b.0 - a.0)) as f32, (f.ky * (b.1 - a.1)) as f32)
                });
                let fl = focal.unwrap_or(w as f64 / 2.0) as f32;   // until learnt: a 90° view
                let e = motion::estimate(last, &lum, w as f32, prior, fl);
                if e.good() {
                    real.dx = e.a; real.dy = e.b; real.moved = true;
                    real.agree = e.inliers as f32 / e.valid.max(1) as f32;
                }
                // the field of view: the median of what the last big turns showed (each turn is noisy on its own)
                if let (true, Some(f)) = (e.good(), e.focal) {
                    cap.focals.push(f);
                    if cap.focals.len() > 61 { cap.focals.remove(0); }
                    if cap.focals.len() >= 9 {
                        let mut v = cap.focals.clone(); v.sort_by(|a, b| a.total_cmp(b));
                        sh.lock().unwrap().focal = Some(v[v.len() / 2] as f64);
                    }
                }
                // per block: locked on screen (interface, a menu panel), and what moved on its own after the turn
                let scale = w as f32 / ssize.0 as f32;
                let lock = e.locked(scale);
                let dt = ((prev.arrive - last_arrive) as f32 / 1e7).max(1e-3);
                let resid: Vec<(f32, f32)> = e.blocks.iter().zip(&lock).map(|(b, l)| if b.valid && !b.inlier && *l < 0.5 && b.ru.is_finite() && b.ru.hypot(b.rv) > 1.2 * scale { (b.ru, b.rv) } else { (0.0, 0.0) }).collect();
                let n = (grid.0 * grid.1) as usize;
                if lock.len() == n {
                    // a block stays locked a moment after it last looked locked (no flicker while a panel is open)
                    if cap.lock.len() != n { cap.lock = vec![0.0; n]; }
                    for (c, l) in cap.lock.iter_mut().zip(&lock) { *c = if *l > 0.5 { 1.0 } else { *c * 0.7 }; }
                    // values per block carried to where the block's content went, `steps` of its movement on (the blocks sit
                    // where the content was two real frames before the newest; the flow is drawn on the newest)
                    let (gxu, gyu) = (grid.0 as usize, grid.1 as usize);
                    let splat = |vals: &[(f32, f32)], steps: f32| -> Vec<(f32, f32)> {
                        let mut g = vec![(0.0f32, 0.0f32); n];
                        for (k, b) in e.blocks.iter().enumerate() {
                            let v = vals[k];
                            if v == (0.0, 0.0) { continue; }
                            let i = ((k % gxu) as f32 + steps * b.u / (8.0 * scale)).round() as isize;
                            let j = ((k / gxu) as f32 + steps * b.v / (8.0 * scale)).round() as isize;
                            if i >= 0 && j >= 0 && (i as usize) < gxu && (j as usize) < gyu { let c = &mut g[j as usize * gxu + i as usize]; if v.0.hypot(v.1) > c.0.hypot(c.1) { *c = v; } }
                        }
                        g
                    };
                    // left-over motion only where it held between two measurements (same way, similar size): a moving
                    // object or the parallax of walking, not a one-off mismatch. The last one was carried one step on,
                    // so it sits on these blocks.
                    let vel: Vec<(f32, f32)> = resid.iter().enumerate().map(|(k, r)| {
                        let p = cap.resid.get(k).copied().unwrap_or((0.0, 0.0));
                        let same = r.0 * p.0 + r.1 * p.1 > 0.0 && (r.0.hypot(r.1) / p.0.hypot(p.1).max(1e-3)).clamp(0.0, 9.0) - 1.0 < 1.0;
                        if flow_on && same { (((r.0 + p.0) / 2.0 / dt).clamp(-4000.0, 4000.0), ((r.1 + p.1) / 2.0 / dt).clamp(-4000.0, 4000.0)) } else { (0.0, 0.0) }
                    }).collect();
                    cap.resid = splat(&resid, 1.0);
                    let vel = splat(&vel, 2.0);
                    let s = sh.lock().unwrap();
                    if let Some(fr) = s.fr.as_ref() { if fr.grid == grid { fr.grids(ctx, &cap.lock, &vel); } }
                }
            }
        }
        cap.prev = Some((prev.id, prev.arrive, lum));
        let mut s = sh.lock().unwrap();
        s.reals.push(real);
        // right now, does the picture follow the mouse as the fit says? (every 5 frames, over the last 1.5 s)
        if s.reals.len() % 5 == 0 {
            if let Some(f) = s.fit {
                let since = arrive - 15_000_000;
                let recent = pairs(&s.reals, since, usize::MAX);
                drop(s);
                let c = calib::check(&recent, |t| mouse.at(t), &f);
                s = sh.lock().unwrap();
                if let Some(c) = c { s.ok_now = c >= calib::CHECK_MIN; }
            }
        }
        // refit every 30 real frames, from the moving pairs of the last 20 s (up to 600)
        if s.reals.len() % 30 == 0 {
            let since = arrive - 200_000_000;
            let pairs = pairs(&s.reals, since, 600);
            drop(s);
            let f = calib::fit(&pairs, |t| mouse.at(t));
            let mut s = sh.lock().unwrap();
            s.live = f;
            // the live fit once it is good; until then the remembered one (if any), else the live one as it stands
            s.fit = match (f.filter(|f| f.r >= calib::R_MIN), s.saved) {
                (Some(l), _) => Some(l),
                (None, Some(saved)) => Some(saved.fit(w).0),
                (None, None) => f,
            };
        }
    }
    Ok(())
}

/// Pairs of real frames for the mouse fit: runs of consecutive measured frames joined until they span 25 ms, newest
/// first, so the jitter of when each frame reached the Turbo (a few ms) stays small next to the time between the two ends
/// (at 144 frames/s a single step is 7 ms, and the jitter shrank the learnt scale by a sixth)
fn pairs(reals: &[Real], since: i64, max: usize) -> Vec<calib::Pair> {
    let (mut out, mut cur): (Vec<calib::Pair>, Option<calib::Pair>) = (vec![], None);
    for w in reals.windows(2).rev().take_while(|w| w[0].arrive > since) {
        if !(w[1].moved && w[0].id + 1 == w[1].id) { cur = None; continue; }
        let p = cur.get_or_insert(calib::Pair { a0: w[1].arrive, a1: w[1].arrive, dx: 0.0, dy: 0.0 });
        p.a0 = w[0].arrive; p.dx += w[1].dx; p.dy += w[1].dy;
        if p.a1 - p.a0 >= 250_000 { out.push(*p); cur = None; if out.len() >= max { break; } }
    }
    out
}

const STATES: [&str; 7] = ["", "Turbo ATIVO", "escondido: aprendendo o mouse", "escondido: o jogo já está rápido", "escondido: outra janela na frente",
    "escondido: cursor do mouse sobre o jogo", "escondido: a imagem não está seguindo o mouse (menu, mapa)"];

/// The moving object (test target with --objects): how far its edges are from where they truly are at the moment they're
/// on screen, as the Turbo shows them and as the game alone would (its newest frame, composed)
fn report_object(s: &Shared, walk: bool) {
    let w = s.size.0 as f64;
    let f = w / 2.0 / (input::SIM_FOV / 2.0).tan();
    let edges = |t: i64| input::sim_project(t, input::sim_obj_x(t), input::OBJ_Z, w, f, walk).map(|(x, z)| (x - f * 0.13 / z, x + f * 0.13 / z));
    let native: Vec<(i64, i64)> = s.reals.iter().filter(|r| r.present > 0).filter_map(|r| { let (v, p) = vblank_after(r.present)?; Some((v + p, r.sample)) }).collect();
    let (mut turbo, mut game) = (vec![], vec![]);
    for &(t, l, r) in &s.obj {
        let Some((tl, tr)) = edges(t) else { continue };
        // an edge can hide behind a pillar: the nearer of the two
        turbo.push(((l as f64 - tl).abs()).min((r as f64 - tr).abs()));
        if let Some(&(_, sample)) = native.iter().rev().find(|n| n.0 <= t) {
            if let Some((gl, gr)) = edges(sample) { game.push(((gl - tl).abs()).min((gr - tr).abs())); }
        }
    }
    if turbo.is_empty() { println!("objeto em movimento: não visto na tela"); return; }
    println!("\nobjeto que se move sozinho: distância da posição verdadeira no instante em que aparece, em {} verificações:", turbo.len());
    println!("  jogo sozinho (composto)               mediana {:>6.1} px · p95 {:>6.1} px", median(&game), pct(&game, 0.95));
    println!("  com o Omega Turbo                     mediana {:>6.1} px · p95 {:>6.1} px", median(&turbo), pct(&turbo, 0.95));
}

/// The session on disk (~/.omega/turbo/sessions, the last 20 kept): a summary, and each real frame (what the measurement
/// saw), so a session in a real game can be looked at afterwards
fn record(s: &Shared, key: &str, sim: bool) {
    let dir = game::omega().join(r"turbo\sessions");
    if std::fs::create_dir_all(&dir).is_err() { return; }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let f_true = s.size.0 as f64 / 2.0 / (input::SIM_FOV / 2.0).tan();
    let mut csv = String::from("id,arrive_ms,present_ms,dx,dy,moved,agree,true_dx\n");
    let mut last: Option<&Real> = None;
    for r in &s.reals {
        // in the test target: the true movement of the centre between this frame and the one before (from the stamps)
        let truth = match last { Some(p) if sim && p.id + 1 == r.id && p.sample > 0 && r.sample > 0 => format!("{:.2}", -f_true * input::SIM_RAD * (input::sim_x(r.sample) - input::sim_x(p.sample))), _ => String::new() };
        csv += &format!("{},{:.2},{:.2},{:.2},{:.2},{},{:.2},{}\n", r.id, r.arrive as f64 / 1e4, r.present as f64 / 1e4, r.dx, r.dy, r.moved as u8, r.agree, truth);
        last = Some(r);
    }
    let t = s.time;
    let summary = serde_json::json!({
        "game": key, "size": [s.size.0, s.size.1], "fps": s.fps, "focal": s.focal,
        "fit": s.fit.map(|f| serde_json::json!({ "lag_ms": f.lag as f64 / 1e4, "kx": f.kx, "ky": f.ky, "r": f.r })),
        "seconds": t[0], "active": t[1], "learning": t[2], "fast": t[3], "window": t[4], "cursor": t[5], "not_following": t[6],
        "reals": s.reals.len(), "shown": s.shown.len(),
        "moved": s.reals.iter().filter(|r| r.moved).count(),
    });
    let _ = std::fs::write(dir.join(format!("{stamp}-reals.csv")), csv);
    let _ = std::fs::write(dir.join(format!("{stamp}.json")), serde_json::to_string_pretty(&summary).unwrap_or_default());
    // the last 20 sessions
    let mut all: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    all.sort();
    for old in all.iter().rev().skip(20) { let _ = std::fs::remove_file(old); let _ = std::fs::remove_file(old.with_file_name(format!("{}-reals.csv", old.file_stem().unwrap_or_default().to_string_lossy()))); }
}

fn report(s: &Shared, sim: bool) {
    let Some((_, per)) = vblank_after(now100()) else { return };
    let hz = 1e7 / per as f64;
    let dur = |v: &[i64]| if v.len() > 1 { (v[v.len() - 1] - v[0]) as f64 / 1e7 } else { 1.0 };
    let reals: Vec<&Real> = s.reals.iter().filter(|r| r.present > 0).collect();
    // handed over after the refresh it was meant for (Present itself may block past it; that is not a miss)
    let missed = s.shown.iter().filter(|x| x.call > x.vb).count();
    let blocked: Vec<f64> = s.shown.iter().map(|x| (x.done - x.call) as f64 / 1e4).collect();
    println!("\nresumo · tela {:.0} Hz", hz);
    if !blocked.is_empty() { println!("chamada Present: mediana {:.2} ms · p95 {:.2} ms", median(&blocked), pct(&blocked, 0.95)); }
    println!("quadros reais {:.1}/s · mostrados {:.1}/s · entregues depois da atualização: {} de {}",
        s.reals.len() as f64 / dur(&s.reals.iter().map(|r| r.arrive).collect::<Vec<_>>()), s.shown.len() as f64 / dur(&s.shown.iter().map(|x| x.done).collect::<Vec<_>>()), missed, s.shown.len());
    if !reals.is_empty() {
        let cap: Vec<f64> = reals.iter().map(|r| (r.arrive - r.present) as f64 / 1e4).collect();
        println!("do jogo apresentar até o Turbo ter o quadro: mediana {:.2} ms · p95 {:.2} ms", median(&cap), pct(&cap, 0.95));
    }
    let f_true = s.size.0 as f64 / 2.0 / (input::SIM_FOV / 2.0).tan();
    match s.focal {
        Some(f) => println!("campo de visão aprendido: {:.1}°{}", 2.0 * (s.size.0 as f64 / 2.0 / f).atan().to_degrees(),
            if sim { format!(" (verdadeiro {:.1}°)", input::SIM_FOV.to_degrees()) } else { String::new() }),
        None => println!("campo de visão: não aprendido (a imagem se move por igual: jogo 2D, ou pouco movimento)"),
    }
    let ((ow, oh), (gw, gh)) = s.out;
    if ow > gw { println!("ampliação: o jogo em {gw}×{gh}, mostrado em {ow}×{oh} ({:.2}×)", (ow as f64 / gw as f64).min(oh as f64 / gh as f64)); }
    let t = s.time;
    if t[0] > 0.0 {
        let pc = |x: f64| x * 100.0 / t[0];
        println!("Turbo ativo em {:.0}% do tempo · escondido: aprendendo o mouse {:.0}% · jogo já rápido {:.0}% · outra janela {:.0}% · cursor {:.0}% · imagem não segue o mouse {:.0}%",
            pc(t[1]), pc(t[2]), pc(t[3]), pc(t[4]), pc(t[5]), pc(t[6]));
    }
    if s.hud_check.0 > 0 { println!("mira no lugar durante as viradas: {} de {} verificações", s.hud_check.1, s.hud_check.0); }
    match s.fit {
        Some(f) => println!("mouse→câmera aprendido: atraso {:.1} ms · {:.4} px por contagem{} · confiança {:.3}{}", f.lag as f64 / 1e4, f.kx,
            if sim { format!(" (verdadeiro {:.4})", -f_true * input::SIM_RAD) } else { String::new() }, f.r, if f.r >= calib::R_MIN { "" } else { " (baixa: reprojeção desligada)" }),
        None => println!("mouse→câmera: não aprendido (movimento insuficiente)"),
    }
    if !sim { return; }
    // camera age at each refresh: how old the camera on screen is, against the simulated mouse at that instant
    let by_id: std::collections::HashMap<u64, &Real> = reals.iter().map(|r| (r.id, *r)).collect();
    let native: Vec<(i64, i64, i64)> = reals.iter().filter_map(|r| { let (v, p) = vblank_after(r.present)?; Some((v + p, v, r.sample)) }).collect();
    let (mut turbo, mut comp, mut indep, mut e_rot, mut e_flat, mut e_mid) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    for x in &s.shown {
        let v = x.vb + per;   // composed: shown the refresh after the one it was presented for
        let rate = input::sim_rate(v);
        // moving, or stopped in the last 15 ms (where a prediction would overshoot the stop): position errors count;
        // the camera's age only while moving (it's the error divided by the speed)
        let moving = rate.abs() >= 1500.0;
        if !moving && !(1..=3).any(|i| input::sim_rate(v - i * 50_000).abs() >= 1500.0) { continue; }
        let Some(r) = by_id.get(&x.frame) else { continue };
        let (yf, yv, d, fu) = (input::sim_x(r.sample) * input::SIM_RAD, input::sim_x(v) * input::SIM_RAD, x.yaw as f64, x.f as f64);
        // what the centre of the screen shows: the real frame's content at fu·tan(d), in the true camera's angles
        let shown = yf + (fu * d.tan() / f_true).atan();
        if moving { turbo.push((yv - shown) / (rate * input::SIM_RAD) * 1e3); }
        e_mid.push((f_true * (yv - shown).tan()).abs());
        // near the edges (80% of the way from the centre): where the Turbo puts what should be there, rotated vs flat
        for xe in [-0.8, 0.8].map(|k| k * s.size.0 as f64 / 2.0) {
            let a = yv + (xe / f_true).atan();
            if (a - yf).abs() > 1.4 { continue; }
            let xsrc = f_true * (a - yf).tan();
            e_rot.push((fu * ((xsrc / fu).atan() - d).tan() - xe).abs());
            e_flat.push((xsrc - fu * d - xe).abs());
        }
        if let Some(n) = native.iter().rev().find(|n| n.0 <= v) { comp.push((v - n.2) as f64 / 1e4); }
        if let Some(n) = native.iter().rev().find(|n| n.1 <= v) { indep.push((v - n.2) as f64 / 1e4); }
    }
    if turbo.is_empty() { return; }   // the layer never showed: nothing of the Turbo's to compare
    println!("\nidade da câmera na tela (quanto o que você vê está atrás do mouse), em {} atualizações:", turbo.len());
    println!("  jogo sozinho, composto pelo Windows   mediana {:>6.2} ms · p95 {:>6.2} ms", median(&comp), pct(&comp, 0.95));
    println!("  jogo sozinho, flip independente       mediana {:>6.2} ms · p95 {:>6.2} ms", median(&indep), pct(&indep, 0.95));
    println!("  com o Omega Turbo                     mediana {:>6.2} ms · p95 {:>6.2} ms", median(&turbo), pct(&turbo, 0.95));
    println!("\nerro de posição no centro da tela                mediana {:>6.1} px · p95 {:>6.1} px", median(&e_mid), pct(&e_mid, 0.95));
    println!("erro de posição perto das bordas (80% do centro), com o mesmo giro:");
    println!("  deslocamento plano (M1)               mediana {:>6.1} px · p95 {:>6.1} px", median(&e_flat), pct(&e_flat, 0.95));
    println!("  rotação de câmera (M2)                mediana {:>6.1} px · p95 {:>6.1} px", median(&e_rot), pct(&e_rot, 0.95));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joins_short_steps_into_25_ms_pairs() {
        // 144 frames/s: 7 ms steps of 10 px each, one frame not measured in the middle
        let reals: Vec<Real> = (0..20).map(|i| Real { id: i, arrive: i as i64 * 70_000, dx: 10.0, moved: i != 10, ..Default::default() }).collect();
        let p = pairs(&reals, -1, usize::MAX);
        assert!(p.iter().all(|p| p.a1 - p.a0 >= 250_000 && p.dx == 10.0 * ((p.a1 - p.a0) / 70_000) as f32), "{:?}", p);
        // newest first, nothing across the unmeasured frame (9 → 10)
        assert_eq!((p[0].a1, p.len()), (19 * 70_000, 4));
        assert!(p.iter().all(|p| !(p.a0 < 10 * 70_000 && p.a1 >= 10 * 70_000)));
    }
}
