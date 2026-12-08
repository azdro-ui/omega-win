// Hardware advisor (omega-ram.exe --hardware, 2026-12-04): reads this PC's hardware and settings through official, read-only
// sources and reports what limits it, with the evidence. Never changes anything. No WMI:
//   CPU   registry name + GetLogicalProcessorInformationEx (cores, L3 caches = CCDs)
//   RAM   SMBIOS type 16/17 (the modules' own data: slots, size, rated vs configured speed, channel)
//   GPU   NVML (NVIDIA's official library): PCIe generation the GPU+board support vs now, ReBAR (BAR1 vs VRAM), driver
//   disks IOCTL_STORAGE_QUERY_PROPERTY (bus: NVMe/SATA/USB, seek penalty = HDD), free space, where games/pagefile live
//   Windows power plan, HAGS, VBS/HVCI (registry), the GPU layer's own session warnings
// Found by hand on 2026-12-03/04 and now detected: one 16 GB module (single channel) rated 3600 running at 3200.
use crate::ffi::*;
use crate::util::*;
use std::ffi::c_void;
use std::fmt::Write as _;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLogicalProcessorInformationEx(rel: u32, buf: *mut u8, len: *mut u32) -> BOOL;
    fn GetSystemFirmwareTable(provider: u32, id: u32, buf: *mut u8, size: u32) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *const c_void, disp: u32, flags: u32, tpl: HANDLE) -> HANDLE;
    fn DeviceIoControl(h: HANDLE, code: u32, inb: *const c_void, inl: u32, outb: *mut c_void, outl: u32, ret: *mut u32, ov: *mut c_void) -> BOOL;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(root: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> BOOL;
    fn LoadLibraryW(name: *const u16) -> HANDLE;
    fn GetProcAddress(m: HANDLE, name: *const u8) -> *const c_void;
}

pub fn reg_sz(key: &str, value: &str) -> Option<String> {
    let mut buf = vec![0u16; 512]; let mut len = 1024u32;
    if unsafe { RegGetValueW(0x80000002u32 as i32 as isize, wide(key).as_ptr(), wide(value).as_ptr(), 0x2, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len) } != 0 { return None; }
    Some(String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]).trim().to_string())
}
pub fn reg_dw(key: &str, value: &str) -> Option<u32> {
    let mut v = 0u32; let mut len = 4u32;
    if unsafe { RegGetValueW(0x80000002u32 as i32 as isize, wide(key).as_ptr(), wide(value).as_ptr(), 0x10, std::ptr::null_mut(), &mut v as *mut u32 as *mut c_void, &mut len) } != 0 { return None; }
    Some(v)
}

pub struct Cpu { pub name: String, pub cores: u32, pub threads: u32, pub l3: u32 }
pub fn cpu() -> Cpu {
    let name = reg_sz(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default();
    let mut len = 0u32; unsafe { GetLogicalProcessorInformationEx(0xFFFF, std::ptr::null_mut(), &mut len) };
    let mut buf = vec![0u8; len as usize]; let (mut cores, mut l3) = (0, 0);
    if unsafe { GetLogicalProcessorInformationEx(0xFFFF, buf.as_mut_ptr(), &mut len) } != 0 {
        let mut off = 0usize;
        while off + 8 <= len as usize {
            let rel = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap()); let size = u32::from_le_bytes(buf[off + 4..off + 8].try_into().unwrap()) as usize;
            if rel == 0 { cores += 1; }                       // RelationProcessorCore
            if rel == 2 && buf[off + 8] == 3 { l3 += 1; }     // RelationCache, Level 3
            if size == 0 { break; } off += size;
        }
    }
    Cpu { name, cores, threads: std::thread::available_parallelism().map(|x| x.get() as u32).unwrap_or(0), l3 }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dimm { pub locator: String, pub bank: String, pub mb: u32, pub rated: u32, pub configured: u32, pub maker: String, pub part: String }
/// SMBIOS (RSMB): slots from type 16, populated modules from type 17
pub fn ram() -> (u32, Vec<Dimm>) {
    let size = unsafe { GetSystemFirmwareTable(0x52534D42, 0, std::ptr::null_mut(), 0) };
    let mut buf = vec![0u8; size as usize];
    if size == 0 || unsafe { GetSystemFirmwareTable(0x52534D42, 0, buf.as_mut_ptr(), size) } == 0 { return (0, vec![]); }
    parse_smbios(&buf[8.min(buf.len())..])
}
pub fn parse_smbios(t: &[u8]) -> (u32, Vec<Dimm>) {
    let (mut slots, mut dimms, mut off) = (0u32, vec![], 0usize);
    while off + 4 <= t.len() {
        let (ty, len) = (t[off], t[off + 1] as usize); if len < 4 || off + len > t.len() { break; }
        let f = &t[off..off + len];
        let mut end = off + len; let mut strings = vec![];
        loop {   // string set after the formatted area, double-NUL terminated
            let s = end; while end < t.len() && t[end] != 0 { end += 1; }
            if end == s { end += 1; break; }
            strings.push(String::from_utf8_lossy(&t[s..end]).trim().to_string()); end += 1;
            if end >= t.len() { break; }
        }
        if end < t.len() && t[end] == 0 && strings.is_empty() { end += 1; }
        let st = |i: u8| if i == 0 { String::new() } else { strings.get(i as usize - 1).cloned().unwrap_or_default() };
        let w = |o: usize| if o + 2 <= f.len() { u16::from_le_bytes([f[o], f[o + 1]]) as u32 } else { 0 };
        if ty == 16 && len >= 0x0F { slots += w(0x0D); }
        if ty == 17 && len >= 0x1B {
            let raw = w(0x0C); let mb = if raw == 0x7FFF && len >= 0x20 { u32::from_le_bytes(f[0x1C..0x20].try_into().unwrap()) } else if raw & 0x8000 != 0 { (raw & 0x7FFF) / 1024 } else { raw };
            if mb > 0 && raw != 0xFFFF {
                dimms.push(Dimm { locator: st(f[0x10]), bank: st(f[0x11]), mb, rated: w(0x15), configured: if len >= 0x22 { w(0x20) } else { 0 }, maker: st(f[0x17]), part: st(f[0x1A]) });
            }
        }
        if ty == 127 { break; }
        off = end;
    }
    (slots, dimms)
}
/// channels in use: the bank/locator names say "CHANNEL A/B" on most boards; one module is always one channel
/// the rated speed printed in the part number (Kingston KF3600C18, G.Skill F4-3600C16, Corsair ...3200C16): SMBIOS only has the
/// JEDEC base speed (3200 here), the XMP/EXPO profile is not exposed to Windows; 0 when no plausible speed is in the name
pub fn part_speed(part: &str) -> u32 {
    let b = part.as_bytes(); let mut best = 0;
    for i in 0..b.len().saturating_sub(3) {
        if b[i..i + 4].iter().all(u8::is_ascii_digit) && (i + 4 == b.len() || !b[i + 4].is_ascii_digit()) && (i == 0 || !b[i - 1].is_ascii_digit()) {
            let v: u32 = part[i..i + 4].parse().unwrap_or(0); if (2400..=8400).contains(&v) { best = best.max(v); }
        }
    }
    best
}
pub fn channels(d: &[Dimm]) -> usize {
    let mut ch: Vec<String> = d.iter().map(|x| {
        let s = format!("{} {}", x.bank, x.locator).to_uppercase();
        s.split("CHANNEL").nth(1).map(|r| r.trim().chars().next().map(String::from).unwrap_or_default()).unwrap_or_else(|| x.locator.clone())
    }).collect();
    ch.sort(); ch.dedup(); ch.len().min(d.len())
}

pub struct Gpu { pub name: String, pub driver: String, pub vram_mb: u64, pub bar1_mb: u64, pub gen_now: u32, pub gen_max: u32, pub gen_gpu: u32, pub width_now: u32, pub width_max: u32 }
/// NVML loaded at run time (only on machines with the NVIDIA driver)
pub fn gpu() -> Option<Gpu> {
    unsafe {
        let m = LoadLibraryW(wide(r"C:\Windows\System32\nvml.dll").as_ptr()); if m.is_null() { return None; }
        let f = |n: &[u8]| GetProcAddress(m, n.as_ptr());
        type Init = unsafe extern "C" fn() -> i32; type Handle = unsafe extern "C" fn(u32, *mut HANDLE) -> i32;
        type U32 = unsafe extern "C" fn(HANDLE, *mut u32) -> i32; type Str = unsafe extern "C" fn(HANDLE, *mut u8, u32) -> i32;
        type Mem = unsafe extern "C" fn(HANDLE, *mut [u64; 3]) -> i32; type SysStr = unsafe extern "C" fn(*mut u8, u32) -> i32;
        if f(b"nvmlInit_v2\0").is_null() { return None; }
        let init: Init = std::mem::transmute(f(b"nvmlInit_v2\0")); if init() != 0 { return None; }
        let by_index: Handle = std::mem::transmute(f(b"nvmlDeviceGetHandleByIndex_v2\0")); let mut d = std::ptr::null_mut(); if by_index(0, &mut d) != 0 { return None; }
        let u = |name: &[u8]| -> u32 { let p = f(name); if p.is_null() { return 0; } let g: U32 = std::mem::transmute(p); let mut v = 0; if g(d, &mut v) == 0 { v } else { 0 } };
        let mut nb = [0u8; 96]; let gn: Str = std::mem::transmute(f(b"nvmlDeviceGetName\0")); gn(d, nb.as_mut_ptr(), 96);
        let mut db = [0u8; 80]; let dv: SysStr = std::mem::transmute(f(b"nvmlSystemGetDriverVersion\0")); dv(db.as_mut_ptr(), 80);
        let cs = |b: &[u8]| String::from_utf8_lossy(&b[..b.iter().position(|x| *x == 0).unwrap_or(b.len())]).to_string();
        let (mut mem, mut bar) = ([0u64; 3], [0u64; 3]);
        let gm: Mem = std::mem::transmute(f(b"nvmlDeviceGetMemoryInfo\0")); gm(d, &mut mem);
        let gb_: Mem = std::mem::transmute(f(b"nvmlDeviceGetBAR1MemoryInfo\0")); gb_(d, &mut bar);
        Some(Gpu { name: cs(&nb), driver: cs(&db), vram_mb: mem[0] >> 20, bar1_mb: bar[0] >> 20,
            gen_now: u(b"nvmlDeviceGetCurrPcieLinkGeneration\0"), gen_max: u(b"nvmlDeviceGetMaxPcieLinkGeneration\0"), gen_gpu: u(b"nvmlDeviceGetGpuMaxPcieLinkGeneration\0"),
            width_now: u(b"nvmlDeviceGetCurrPcieLinkWidth\0"), width_max: u(b"nvmlDeviceGetMaxPcieLinkWidth\0") })
    }
}

pub struct Disk { pub number: u32, pub model: String, pub bus: &'static str, pub hdd: bool, pub letters: Vec<char>, pub free_gb: f64, pub total_gb: f64 }
pub fn disks() -> Vec<Disk> {
    let mut out: Vec<Disk> = vec![]; let mask = unsafe { GetLogicalDrives() };
    for i in 2..26u32 {
        if mask & (1 << i) == 0 { continue; }
        let c = (b'A' + i as u8) as char; let root = wide(&format!("{}:\\", c));
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 { continue; }   // fixed disks only
        let h = unsafe { CreateFileW(wide(&format!(r"\\.\{}:", c)).as_ptr(), 0, 3, std::ptr::null(), 3, 0, std::ptr::null_mut()) };
        if h as isize == -1 { continue; }
        let h = Proc(h);   // closed on drop
        let mut num = [0u32; 3]; let mut ret = 0u32;
        let number = if unsafe { DeviceIoControl(h.0, 0x2D1080, std::ptr::null(), 0, num.as_mut_ptr() as *mut c_void, 12, &mut ret, std::ptr::null_mut()) } != 0 { num[1] } else { 1000 + i };
        let (mut free, mut total) = (0u64, 0u64); unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
        if let Some(d) = out.iter_mut().find(|d| d.number == number) { d.letters.push(c); d.free_gb += gb(free as f64); d.total_gb += gb(total as f64); continue; }
        let q = [0u32; 3]; let mut desc = vec![0u8; 1024];   // STORAGE_PROPERTY_QUERY is 12 bytes: StorageDeviceProperty, PropertyStandardQuery
        let ok = unsafe { DeviceIoControl(h.0, 0x2D1400, q.as_ptr() as *const c_void, 12, desc.as_mut_ptr() as *mut c_void, 1024, &mut ret, std::ptr::null_mut()) } != 0;
        let r32 = |o: usize| u32::from_le_bytes(desc[o..o + 4].try_into().unwrap()) as usize;
        let s = |o: usize| if o == 0 || o >= desc.len() { String::new() } else { String::from_utf8_lossy(&desc[o..desc[o..].iter().position(|x| *x == 0).map(|e| o + e).unwrap_or(o)]).trim().to_string() };
        let model = if ok { format!("{} {}", s(r32(0x0C)), s(r32(0x10))).trim().to_string() } else { String::new() };
        let bus = if !ok { "?" } else { match r32(0x1C) { 0x11 => "NVMe", 0x0B => "SATA", 0x07 => "USB", 0x0E => "virtual", 0x0F => "virtual", 0x08 => "RAID", _ => "outro" } };
        let sq = [7u32, 0, 0]; let mut sp = [0u8; 12];   // StorageDeviceSeekPenaltyProperty
        let hdd = ok && unsafe { DeviceIoControl(h.0, 0x2D1400, sq.as_ptr() as *const c_void, 12, sp.as_mut_ptr() as *mut c_void, 12, &mut ret, std::ptr::null_mut()) } != 0 && sp[8] != 0;
        out.push(Disk { number, model, bus, hdd, letters: vec![c], free_gb: gb(free as f64), total_gb: gb(total as f64) });
    }
    out.sort_by_key(|d| d.number); out
}
/// game install folders (Epic manifests, Steam libraries, Riot) with their drive letter
pub fn game_dirs() -> Vec<String> {
    let mut v: Vec<String> = vec![];
    if let Ok(rd) = std::fs::read_dir(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests") {
        for e in rd.flatten() { if let Some(l) = std::fs::read_to_string(e.path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|j| j.get("InstallLocation").and_then(|x| x.as_str()).map(String::from)) { v.push(l); } }
    }
    for p in [r"C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf", r"D:\Steam\steamapps\libraryfolders.vdf"] {
        for l in std::fs::read_to_string(p).unwrap_or_default().lines() { if let Some(x) = l.trim().strip_prefix("\"path\"") { v.push(x.trim().trim_matches('"').replace(r"\\", r"\") + r"\steamapps\common"); } }
    }
    for p in [r"D:\Games\Riot Games\VALORANT", r"C:\Riot Games\VALORANT"] { if std::path::Path::new(p).exists() { v.push(p.into()); } }
    v.sort(); v.dedup(); v
}

/// the recommendations, from the facts (deterministic; each says what it is based on)
pub fn advice(c: &Cpu, slots: u32, d: &[Dimm], g: &Option<Gpu>, disks: &[Disk], games: &[String], gpu_warn_gen: usize) -> Vec<String> {
    let mut a = vec![];
    if d.len() == 1 && slots >= 2 {
        let x = &d[0];
        a.push(format!("RAM em canal único: 1 módulo de {} GB em {} slots. Um segundo módulo igual ({} {}) no slot do outro canal dobra a largura de banda e a capacidade — o maior ganho possível neste PC (CPU-bound: placa de vídeo a 35–52% nos jogos medidos)", x.mb / 1024, slots, x.maker, x.part));
    } else if !d.is_empty() && channels(d) == 1 && d.len() > 1 { a.push("RAM: os módulos parecem estar no mesmo canal; confira no manual os slots do canal duplo (geralmente A2/B2)".into()); }
    if let Some(x) = d.iter().find(|x| x.configured > 0 && x.rated.max(part_speed(&x.part)) > x.configured + 100) {
        let r = x.rated.max(part_speed(&x.part));
        a.push(format!("RAM a {} MT/s, mas o módulo é de {} MT/s ({}): perfil XMP/EXPO desligado na BIOS (DOCP/A-XMP em placas AMD). Ligar é grátis; depois vale um teste de estabilidade", x.configured, r,
            if r > x.rated { format!("pelo código {}; o SMBIOS só mostra a velocidade base de {}", x.part, x.rated) } else { "velocidade nominal do SMBIOS".into() }));
    }
    if c.l3 > 1 { a.push(format!("CPU com {} blocos de cache L3 (CCDs): jogos ganham ficando num bloco só; aqui afinidade de núcleos faria sentido", c.l3)); }
    if let Some(g) = g {
        if g.gen_max > 0 && g.gen_gpu > g.gen_max { a.push(format!("PCIe: a placa de vídeo aceita Gen{} mas o slot/placa-mãe só dá Gen{}", g.gen_gpu, g.gen_max)); }
        if g.bar1_mb > 0 && g.bar1_mb < g.vram_mb / 2 { a.push("Resizable BAR desligado (BAR1 pequeno): ligue na BIOS (Above 4G Decoding + ReBAR) se a placa-mãe permitir".into()); }
        if gpu_warn_gen > 0 && g.gen_max >= 4 { a.push(format!("PCIe 'caiu para Gen2 sob carga' em {} sessão(ões) de jogo: com o slot suportando Gen{}, isso é economia de energia em carga parcial (a placa trabalha a 35–52% nesses jogos), não defeito", gpu_warn_gen, g.gen_max)); }
    }
    let nvme_free: f64 = disks.iter().filter(|x| x.bus == "NVMe").map(|x| x.free_gb).sum();
    for gdir in games {
        let Some(letter) = gdir.chars().next().map(|c| c.to_ascii_uppercase()) else { continue };
        if let Some(dk) = disks.iter().find(|x| x.letters.contains(&letter)) {
            if dk.hdd { a.push(format!("{} está num HD (disco giratório): mover para SSD reduz carregamentos e travadas de leitura", gdir)); }
            else if dk.bus == "SATA" && nvme_free > 100.0 { a.push(format!("{} está no SSD SATA ({}:); há {} GB livres no NVMe. Só vale mover se o perito mostrar travadas de leitura de disco nesse disco (ele separa por disco desde 04/12)", gdir, letter, n(nvme_free, 0))); }
        }
    }
    a
}

pub fn run() -> i32 {
    let c = cpu(); let (slots, d) = ram(); let g = gpu(); let dk = disks(); let games = game_dirs();
    let gpu_warn = std::fs::read_dir(home().parent().unwrap().join("gpu").join("sessions")).into_iter().flatten().flatten()
        .filter(|e| std::fs::read_to_string(e.path()).map(|t| t.contains("PCIe caiu")).unwrap_or(false)).count();
    let mut r = String::new();
    let _ = writeln!(r, "Omega · consultor de hardware · {}", fmt_time(now(), "dd/MM/yyyy HH:mm"));
    let _ = writeln!(r, "\nCPU   {} · {} núcleos / {} threads · {} bloco(s) de L3", c.name, c.cores, c.threads, c.l3);
    let _ = writeln!(r, "RAM   {} slot(s), {} módulo(s), {} canal(is) em uso", slots, d.len(), channels(&d));
    for x in &d { let _ = writeln!(r, "      {} · {} GB · {} {} · base {} MT/s{}, rodando a {} MT/s", if x.bank.is_empty() { &x.locator } else { &x.bank }, x.mb / 1024, x.maker, x.part, x.rated, if part_speed(&x.part) > x.rated { format!(" (o código diz {})", part_speed(&x.part)) } else { String::new() }, x.configured); }
    match &g {
        Some(g) => { let _ = writeln!(r, "GPU   {} · driver {} · {} MB VRAM · ReBAR {} (BAR1 {} MB) · PCIe agora Gen{} x{}, máximo da placa Gen{} x{}, máximo com esta placa-mãe Gen{}",
            g.name, g.driver, g.vram_mb, if g.bar1_mb >= g.vram_mb / 2 { "ligado" } else { "desligado" }, g.bar1_mb, g.gen_now, g.width_now, g.gen_gpu, g.width_max, g.gen_max); }
        None => { let _ = writeln!(r, "GPU   (sem NVML: placa não NVIDIA ou driver ausente)"); }
    }
    for x in &dk { let _ = writeln!(r, "Disco {} · {} · {}{} · {} · {} de {} GB livres", x.number, if x.model.is_empty() { "?" } else { &x.model }, x.bus, if x.hdd { " (HD)" } else if x.bus != "virtual" { " (SSD)" } else { "" },
        x.letters.iter().map(|l| format!("{}:", l)).collect::<Vec<_>>().join(" "), n(x.free_gb, 0), n(x.total_gb, 0)); }
    let plan = std::process::Command::new("powercfg").arg("/getactivescheme").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).split('(').nth(1).map(|x| x.trim_end_matches([')', '\r', '\n', ' ']).to_string()).unwrap_or_default()).unwrap_or_default();
    let hags = reg_dw(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode") == Some(2);
    let vbs = reg_dw(r"SYSTEM\CurrentControlSet\Control\DeviceGuard", "EnableVirtualizationBasedSecurity") == Some(1);
    let hvci = reg_dw(r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity", "Enabled") == Some(1);
    let _ = writeln!(r, "Windows plano de energia: {} · HAGS {} · VBS {} · integridade de memória (HVCI) {}", plan, if hags { "ligado" } else { "desligado" }, if vbs { "ligado" } else { "desligado" }, if hvci { "ligada" } else { "desligada" });
    let _ = writeln!(r, "Jogos {}", if games.is_empty() { "(nenhuma pasta encontrada)".into() } else { games.join(" · ") });
    let adv = advice(&c, slots, &d, &g, &dk, &games, gpu_warn);
    let _ = writeln!(r, "\nRecomendações ({}):", adv.len());
    for (i, a) in adv.iter().enumerate() { let _ = writeln!(r, "  {}. {}", i + 1, a); }
    if adv.is_empty() { let _ = writeln!(r, "  nada a recomendar: o hardware está bem aproveitado"); }
    let _ = std::fs::write(hf("hardware.txt"), r.replace('\n', "\r\n"));
    print!("{}", r);
    0
}
