// NVML (telemetry) and NVAPI Driver Settings (the driver's profile database), loaded at run time. Interface ids from
// github.com/NVIDIA/nvapi (MIT). No driver file is touched, nothing is patched, no clock/voltage is ever written.
use crate::sys::{sym, wide, P};
use std::sync::Mutex;

// ---------------------------------------------------------------- NVML
#[derive(Clone, Copy)]
pub struct Nvml {
    dev: P,
    clock: unsafe extern "C" fn(P, i32, *mut u32) -> i32,
    temp: unsafe extern "C" fn(P, i32, *mut u32) -> i32,
    power: unsafe extern "C" fn(P, *mut u32) -> i32,
    reasons: unsafe extern "C" fn(P, *mut u64) -> i32,
    pcie: unsafe extern "C" fn(P, *mut u32) -> i32,
    util: unsafe extern "C" fn(P, *mut [u32; 2]) -> i32,
    mem: unsafe extern "C" fn(P, *mut [u64; 3]) -> i32,
    driver: unsafe extern "C" fn(*mut u8, u32) -> i32,
}
unsafe impl Send for Nvml {}
static NVML: Mutex<Option<Nvml>> = Mutex::new(None);

/// = NvmlUp(): initialised once, retried on every call until it works
pub fn nvml() -> Option<Nvml> {
    let mut g = NVML.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() { *g = load_nvml(); }
    *g
}
fn load_nvml() -> Option<Nvml> {
    let f = |n: &str| { let p = sym("nvml.dll", n); if p.is_null() { None } else { Some(p) } };
    unsafe {
        let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(f("nvmlInit_v2")?);
        let handle: unsafe extern "C" fn(u32, *mut P) -> i32 = std::mem::transmute(f("nvmlDeviceGetHandleByIndex_v2")?);
        if init() != 0 { return None; }
        let mut dev: P = std::ptr::null_mut();
        if handle(0, &mut dev) != 0 { return None; }
        Some(Nvml {
            dev,
            clock: std::mem::transmute(f("nvmlDeviceGetClockInfo")?),
            temp: std::mem::transmute(f("nvmlDeviceGetTemperature")?),
            power: std::mem::transmute(f("nvmlDeviceGetPowerUsage")?),
            reasons: std::mem::transmute(f("nvmlDeviceGetCurrentClocksEventReasons")?),
            pcie: std::mem::transmute(f("nvmlDeviceGetCurrPcieLinkGeneration")?),
            util: std::mem::transmute(f("nvmlDeviceGetUtilizationRates")?),
            mem: std::mem::transmute(f("nvmlDeviceGetMemoryInfo")?),
            driver: std::mem::transmute(f("nvmlSystemGetDriverVersion")?),
        })
    }
}
pub fn driver_version() -> Option<String> {
    let n = nvml()?;
    let mut b = [0u8; 96];
    if unsafe { (n.driver)(b.as_mut_ptr(), 96) } != 0 { return None; }
    Some(String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(96)]).into_owned())
}
/// one telemetry sample: (graphics clock MHz, temp C, power mW, util %, clock-event reasons, vram used, vram total, PCIe pcie_gen)
pub struct Sample { pub clock: u32, pub temp: u32, pub power_mw: u32, pub util: u32, pub reasons: u64, pub used: u64, pub total: u64, pub pcie_gen: u32 }
pub fn sample() -> Option<Sample> {
    let n = nvml()?;
    let (mut clock, mut temp, mut power, mut reasons, mut pcie_gen) = (0u32, 0u32, 0u32, 0u64, 0u32);
    let (mut u, mut m) = ([0u32; 2], [0u64; 3]);
    unsafe {
        (n.clock)(n.dev, 0, &mut clock); (n.temp)(n.dev, 0, &mut temp); (n.power)(n.dev, &mut power);
        (n.util)(n.dev, &mut u); (n.reasons)(n.dev, &mut reasons); (n.mem)(n.dev, &mut m); (n.pcie)(n.dev, &mut pcie_gen);
    }
    Some(Sample { clock, temp, power_mw: power, util: u[0], reasons, used: m[2], total: m[0], pcie_gen })
}

// ---------------------------------------------------------------- NVAPI DRS
pub const SETTING_SIZE: usize = 12320;
const SETTING_VER: u32 = SETTING_SIZE as u32 | (1 << 16);
pub const NOT_FOUND: i32 = -160; // NVAPI_SETTING_NOT_FOUND: inherited / driver default
pub const NO_ADMIN: i32 = -137; // NVAPI_INVALID_USER_PRIVILEGE

fn q(id: u32) -> Result<P, String> {
    let qi = sym("nvapi64.dll", "nvapi_QueryInterface");
    if qi.is_null() { return Err("nvapi64.dll indisponível".into()); }
    let qi: unsafe extern "C" fn(u32) -> P = unsafe { std::mem::transmute(qi) };
    let p = unsafe { qi(id) };
    if p.is_null() { Err(format!("NVAPI 0x{:08X} indisponível", id)) } else { Ok(p) }
}
macro_rules! nv { ($id:expr, fn($($t:ty),*)) => { { let p = q($id)?; #[allow(unused_unsafe)] let f: unsafe extern "C" fn($($t),*) -> i32 = unsafe { std::mem::transmute(p) }; f } } }

/// a DRS session with the settings loaded; closed on drop (closing without Commit discards writes)
pub struct Drs(P);
impl Drop for Drs { fn drop(&mut self) { if let Ok(f) = (|| -> Result<_, String> { Ok(nv!(0xdad9cff8, fn(P))) })() { unsafe { f(self.0) }; } } }
impl Drs {
    pub fn open() -> Result<Drs, String> {
        let rc = unsafe { nv!(0x0150e828, fn())() };
        if rc != 0 { return Err(format!("NvAPI_Initialize {}", rc)); }
        let mut s: P = std::ptr::null_mut();
        let rc = unsafe { nv!(0x0694d52e, fn(*mut P))(&mut s) };
        if rc != 0 { return Err(format!("DRS_CreateSession {}", rc)); }
        let d = Drs(s);
        let rc = unsafe { nv!(0x375dbd6b, fn(P))(s) };
        if rc != 0 { return Err(format!("DRS_LoadSettings {}", rc)); }
        Ok(d)
    }
    pub fn save_to_file(&self, path: &str) -> Result<i32, String> { Ok(unsafe { nv!(0x2be25df8, fn(P, *const u16))(self.0, wide(path).as_ptr()) }) }
    pub fn load_from_file_and_commit(&self, path: &str) -> Result<i32, String> {
        let rc = unsafe { nv!(0xd3ede889, fn(P, *const u16))(self.0, wide(path).as_ptr()) };
        if rc != 0 { Ok(rc) } else { self.commit() }
    }
    pub fn commit(&self) -> Result<i32, String> { Ok(unsafe { nv!(0xfcbc7e14, fn(P))(self.0) }) }
    pub fn num_profiles(&self) -> Result<u32, String> {
        let mut n = 0u32;
        let rc = unsafe { nv!(0x1dae4fbc, fn(P, *mut u32))(self.0, &mut n) };
        if rc != 0 { Err(format!("DRS_GetNumProfiles {}", rc)) } else { Ok(n) }
    }
    fn profile(&self, id: u32, what: &str) -> Result<P, String> {
        let mut p: P = std::ptr::null_mut();
        let rc = unsafe { nv!(id, fn(P, *mut P))(self.0, &mut p) };
        if rc != 0 { Err(format!("{} {}", what, rc)) } else { Ok(p) }
    }
    pub fn base(&self) -> Result<P, String> { self.profile(0xda8466a0, "DRS_GetBaseProfile") }
    pub fn global(&self) -> Result<P, String> { self.profile(0x617bff9f, "DRS_GetCurrentGlobalProfile") }
    /// the game's own profile, None when the driver has none for that exe
    pub fn find_app(&self, exe: &str) -> Result<Option<P>, String> {
        let mut a = vec![0u8; 16392];
        a[..4].copy_from_slice(&(16392u32 | (2 << 16)).to_le_bytes()); // NVDRS_APPLICATION_VER_V2
        let mut p: P = std::ptr::null_mut();
        let rc = unsafe { nv!(0xeee566b2, fn(P, *const u16, *mut P, *mut u8))(self.0, wide(exe).as_ptr(), &mut p, a.as_mut_ptr()) };
        Ok(if rc == 0 { Some(p) } else { None })
    }
    /// raw NvAPI_DRS_GetSetting: 0 = set, -160 = not set; anything else = incompatible
    pub fn probe(&self, prof: P, id: u32) -> Result<(i32, Vec<u8>), String> {
        let mut b = vec![0u8; SETTING_SIZE];
        b[..4].copy_from_slice(&SETTING_VER.to_le_bytes());
        let rc = unsafe { nv!(0x73bf8338, fn(P, P, u32, *mut u8))(self.0, prof, id, b.as_mut_ptr()) };
        Ok((rc, b))
    }
    /// DWORD stored on this very profile, None when inherited / driver default
    pub fn own(&self, prof: P, id: u32) -> Result<Option<u32>, String> {
        let (rc, b) = self.probe(prof, id)?;
        let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        Ok(if rc == 0 && u(4108) == 0 { Some(u(8220)) } else { None }) // settingLocation 0 = this profile
    }
    pub fn set_dword(&self, prof: P, id: u32, v: u32) -> Result<i32, String> {
        let mut b = vec![0u8; SETTING_SIZE];
        b[..4].copy_from_slice(&SETTING_VER.to_le_bytes());
        b[4100..4104].copy_from_slice(&id.to_le_bytes());
        b[8220..8224].copy_from_slice(&v.to_le_bytes()); // type 0 = DWORD
        Ok(unsafe { nv!(0x577dd202, fn(P, P, *mut u8))(self.0, prof, b.as_mut_ptr()) })
    }
    pub fn restore_default(&self, prof: P, id: u32) -> Result<i32, String> { Ok(unsafe { nv!(0x53f0381e, fn(P, P, u32))(self.0, prof, id) }) }
}

/// VRR of the first active display (NvAPI_Disp_GetVRRInfo): bit0 enabled, bit1 possible, bit2 requested, bit4 in VRR mode; -1 on error
pub fn vrr_bits() -> i32 {
    let r = || -> Result<i32, String> {
        if unsafe { nv!(0x0150e828, fn())() } != 0 { return Ok(-1); }
        let mut h = [std::ptr::null_mut::<std::ffi::c_void>(); 64];
        let mut ng = 0u32;
        if unsafe { nv!(0xe5ac921f, fn(*mut P, *mut u32))(h.as_mut_ptr(), &mut ng) } != 0 || ng == 0 { return Ok(-1); }
        const SZ: usize = 16;
        let mut n = 8u32;
        let mut ids = vec![0u8; SZ * 8];
        for i in 0..8 { ids[i * SZ..i * SZ + 4].copy_from_slice(&(SZ as u32 | (3 << 16)).to_le_bytes()); } // NV_GPU_DISPLAYIDS_VER2
        if unsafe { nv!(0x0078dba2, fn(P, *mut u8, *mut u32, u32))(h[0], ids.as_mut_ptr(), &mut n, 0) } != 0 { return Ok(-1); }
        let u = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        for i in 0..(n as usize).min(8) {
            if (u(&ids, i * SZ + 12) >> 2) & 1 == 0 { continue; } // isActive
            let mut v = [0u8; 24];
            v[..4].copy_from_slice(&(24u32 | (1 << 16)).to_le_bytes()); // NV_GET_VRR_INFO_VER1
            return Ok(if unsafe { nv!(0xdf8fda57, fn(u32, *mut u8))(u(&ids, i * SZ + 8), v.as_mut_ptr()) } == 0 { (u(&v, 4) & 0x1F) as i32 } else { -1 });
        }
        Ok(-1)
    };
    r().unwrap_or(-1)
}
