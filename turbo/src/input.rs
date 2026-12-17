//! The mouse, read the way games read it (Raw Input, read-only: nothing is injected or blocked), kept as a short history
//! of positions in counts so any moment can be looked up. `--sim` replaces it with a known movement that the test target
//! uses too, so the camera delay can be measured exactly without touching the real mouse.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
use windows::{core::*, Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::{Input::*, WindowsAndMessaging::*}}};

/// the simulated mouse: horizontal position in counts at time t (100 ns, QPC), the same in every process. Smooth sweeps,
/// or with OMEGA_SIM_FLICKS set (in both processes' environment) flicks the way a hand makes them: a quick turn of
/// 600 to 1800 counts in 90 to 150 ms, then a rest, so a prediction that overshoots the stop shows
pub fn sim_x(t: i64) -> f64 {
    static FLICKS: OnceLock<bool> = OnceLock::new();
    let s = t as f64 / 1e7;
    if !*FLICKS.get_or_init(|| std::env::var_os("OMEGA_SIM_FLICKS").is_some()) {
        return 3000.0 * (std::f64::consts::TAU * s / 2.3).sin() + 1200.0 * (std::f64::consts::TAU * s / 0.9 + 1.0).sin();
    }
    // every 0.45 s one flick, in pairs: out by a size from the pair's number (so both processes agree), back by the same
    // (so where the mouse is needs no history: the report and the fit look it up thousands of times a second)
    let (k, u) = ((s / 0.45).floor(), s % 0.45);
    let h = |i: f64| { let x = (i * 12.9898).sin() * 43758.5453; x - x.floor() };
    let pair = (k / 2.0).floor();
    let size = 600.0 + 1200.0 * h(pair);
    let f = (u / (0.09 + 0.06 * h(k + 0.5))).clamp(0.0, 1.0);
    let step = f * f * f * (10.0 - 15.0 * f + 6.0 * f * f);   // minimum jerk, like a hand
    if (k as i64).rem_euclid(2) == 0 { size * step } else { size * (1.0 - step) }
}
/// counts per second
pub fn sim_rate(t: i64) -> f64 { (sim_x(t + 5_000) - sim_x(t - 5_000)) / 1e-3 }
/// the test target's camera, known only to the target and the report (never to the Turbo itself): radians of turn per
/// count, and a 90° horizontal field of view
pub const SIM_RAD: f64 = 0.00052;
pub const SIM_FOV: f64 = std::f64::consts::FRAC_PI_2;

/// The 3D test scene (--walk, --objects), the same in the test target and in the Turbo's report (which knows the truth,
/// the Turbo itself never does): the camera walks forward and back, pillars stand at different depths (parallax), and an
/// orange object moves sideways on its own.
pub fn sim_walk(t: i64) -> f64 { 0.9 * (std::f64::consts::TAU * t as f64 / 1e7 / 3.1).sin() }
pub const OBJ_Z: f64 = 3.0;
pub fn sim_obj_x(t: i64) -> f64 { 1.1 * (std::f64::consts::TAU * t as f64 / 1e7 / 1.3).sin() }
/// pillars: world (x, z) and half-width, spread around the camera at 2.5 to 8 units
pub fn pillars() -> Vec<(f64, f64, f64)> {
    (0..18).map(|i| { let a = i as f64 * 0.349 + 0.11 * (i % 3) as f64; let r = 2.5 + (i * 7 % 11) as f64 * 0.5; (r * a.sin(), r * a.cos(), 0.12 + 0.05 * (i % 4) as f64) }).collect()
}
/// where a world point shows at time t: (screen x in px, depth along the view) for a view `w` px wide with focal `f`;
/// None behind the camera. `walk`: the camera walks (else it stays at the origin).
pub fn sim_project(t: i64, x: f64, z: f64, w: f64, f: f64, walk: bool) -> Option<(f64, f64)> {
    let yaw = sim_x(t) * SIM_RAD;
    let zr = z - if walk { sim_walk(t) } else { 0.0 };
    let (xc, zc) = (x * yaw.cos() - zr * yaw.sin(), x * yaw.sin() + zr * yaw.cos());
    (zc > 0.2).then(|| (w / 2.0 + f * xc / zc, zc))
}

#[derive(Default)]
pub struct History { v: VecDeque<(i64, f64, f64)>, x: f64, y: f64 }
impl History {
    fn push(&mut self, t: i64, dx: f64, dy: f64) {
        self.x += dx; self.y += dy;
        self.v.push_back((t, self.x, self.y));
        while self.v.front().is_some_and(|f| t - f.0 > 300_000_000) { self.v.pop_front(); }   // 30 s: the fit looks back 20 s
    }
    /// position at t: between two reports the mouse is taken to move evenly; after the last one it stays put
    fn at(&self, t: i64) -> (f64, f64) {
        let i = self.v.partition_point(|p| p.0 <= t);
        if i == 0 { return self.v.front().map_or((0.0, 0.0), |p| (p.1, p.2)); }
        let a = self.v[i - 1];
        match self.v.get(i) {
            Some(b) if b.0 > a.0 => { let f = (t - a.0) as f64 / (b.0 - a.0) as f64; (a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f) }
            _ => (a.1, a.2),
        }
    }
}

#[derive(Clone)]
pub enum Mouse { Sim, Raw(Arc<Mutex<History>>) }
impl Mouse {
    pub fn at(&self, t: i64) -> (f64, f64) {
        match self { Mouse::Sim => (sim_x(t), 0.0), Mouse::Raw(h) => h.lock().unwrap().at(t) }
    }
    /// counts per second, for predicting where the mouse will be when the frame reaches the screen. Over the last 8 ms,
    /// but never more than the last 3 ms say: a hand stopping a flick slows down first, and a prediction that kept the
    /// older speed would overshoot the stop and spring back. Zero once the mouse has sent nothing for 3 ms (a moving
    /// mouse reports every 1 to 8 ms; a stopped one is silent).
    pub fn rate(&self, t: i64) -> (f64, f64) {
        if let Mouse::Raw(h) = self { if h.lock().unwrap().v.back().map_or(true, |l| t - l.0 > 30_000) { return (0.0, 0.0); } }
        let (a, m, b) = (self.at(t - 80_000), self.at(t - 30_000), self.at(t));
        let axis = |long: f64, short: f64| if long * short <= 0.0 { 0.0 } else if short.abs() < long.abs() { short } else { long };
        (axis((b.0 - a.0) / 8e-3, (b.0 - m.0) / 3e-3), axis((b.1 - a.1) / 8e-3, (b.1 - m.1) / 3e-3))
    }
}

static RAW: OnceLock<Arc<Mutex<History>>> = OnceLock::new();

unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_INPUT {
        let t = crate::now100();
        let mut ri = RAWINPUT::default();
        let mut size = size_of::<RAWINPUT>() as u32;
        let n = unsafe { GetRawInputData(HRAWINPUT(l.0 as _), RID_INPUT, Some(&mut ri as *mut _ as *mut _), &mut size, size_of::<RAWINPUTHEADER>() as u32) };
        if n != u32::MAX && ri.header.dwType == RIM_TYPEMOUSE.0 {
            let mo = unsafe { ri.data.mouse };
            if mo.usFlags.0 & 1 == 0 {   // relative movement (not a tablet or remote desktop's absolute position)
                if let Some(hist) = RAW.get() { hist.lock().unwrap().push(t, mo.lLastX as f64, mo.lLastY as f64); }
            }
        }
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// starts reading the real mouse on its own thread, in the background even while the game has the focus
pub fn raw() -> Mouse {
    let hist = RAW.get_or_init(|| Arc::new(Mutex::new(History::default()))).clone();
    std::thread::spawn(|| unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let class = w!("OmegaTurboInput");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: inst.into(), lpszClassName: class, ..Default::default() });
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, inst, None) else { return };
        let dev = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: h };
        if let Err(e) = RegisterRawInputDevices(&[dev], size_of::<RAWINPUTDEVICE>() as u32) { eprintln!("mouse: {e}"); return; }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() { DispatchMessageW(&msg); }
    });
    Mouse::Raw(hist)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_interpolates_and_holds() {
        let mut h = History::default();
        h.push(100, 10.0, 0.0); h.push(200, 10.0, -4.0);
        assert_eq!(h.at(150), (15.0, -2.0));
        assert_eq!(h.at(500), (20.0, -4.0));
        assert_eq!(h.at(50), (10.0, 0.0));
    }
}
