// P3 — alerts only, never act: commit near the limit, VRAM spilling into system RAM, pagefile health, memory leaks.
// The C# read the pagefile and GPU memory through WMI; here the pagefile comes from the kernel (SystemPageFileInformation +
// the PagingFiles registry value) and GPU memory from PDH, so the engine has no COM/WMI dependency.
use crate::engine::*;
use crate::ffi::*;
use crate::util::*;
use std::ffi::c_void;

pub struct Trend { pub privs: Vec<i64>, pub count: i32, pub last_alert: Ft }

impl Engine {
    pub fn guards(&mut self, s: &S) {
        let c = s.committed / s.commit_limit;
        if policy_on("p3") && c >= 0.90 && mins(s.at, self.last_commit_alert) >= 15.0 {
            self.last_commit_alert = s.at;
            emit(if c >= 0.97 { "error" } else { "warn" }, &format!("Memória comprometida em {}%", (100.0 * c) as i64),
                &format!("{} de {} GB · salve seu trabalho (risco de 'memória insuficiente')", n(gb(s.committed), 1), n(gb(s.commit_limit), 1)));
            act(s.at, &format!("P3 alertou: commit em {}% do limite", (100.0 * c) as i64));
        }
        // VRAM spill: with a game in front, GPU allocations living in system RAM ("shared") mean the 8 GB card overflowed
        if policy_on("p3") && s.front_kind == "jogo" && s.at == self.groups_at && mins(s.at, self.last_spill_alert) >= 20.0 {
            let shared = game_shared_gpu_bytes(s.groups.iter().find(|g| g.front).map(|g| g.pids.clone()).unwrap_or_default());
            if shared > 600e6 {
                self.last_spill_alert = s.at;
                emit("warn", &format!("VRAM transbordou em {}", s.front), &format!("{} MB de texturas na RAM do sistema · baixe texturas/resolução", n(mb(shared), 0)));
                act(s.at, &format!("alerta: {} usando {} MB de memória compartilhada da GPU", s.front, n(mb(shared), 0)));
            }
        }
    }

    // hourly, alert only — never changes the pagefile (measured here: system-managed on NVMe, the right setup)
    pub fn check_pagefile(&mut self, s: &S) {
        self.last_pf_check = s.at;
        let auto = paging_files().map(|v| v.iter().any(|x| x.starts_with("?:"))).unwrap_or(true);
        let files = pagefiles();
        let exists = !files.is_empty();
        let (alloc, peak): (i64, i64) = files.iter().fold((0, 0), |a, f| (a.0 + f.1, a.1 + f.2));
        // shortcut: with several pagefiles only the last one's volume is checked; fine for one pagefile, revisit if you split it
        let name = files.last().map(|f| f.0.clone()).unwrap_or_default();
        let free = if exists { free_gb(&name).unwrap_or(999.0) } else { 999.0 };
        self.pf_info = if exists { format!("{} · {} · {} GB alocados · pico de uso {} GB · {} GB livres no disco", name, if auto { "gerenciado pelo sistema" } else { "tamanho fixo" },
            n(alloc as f64 / 1024.0, 1), n(peak as f64 / 1024.0, 1), n(free, 0)) } else { "desligado".into() };
        self.pf_warn = pagefile_verdict(exists, auto, alloc, peak, free).unwrap_or_default();
        if !self.pf_warn.is_empty() && policy_on("p3") && secs(s.at, self.last_pf_alert) >= 6.0 * 3600.0 {
            self.last_pf_alert = s.at; emit("warn", "Pagefile precisa de atenção", &self.pf_warn); act(s.at, &format!("P3 pagefile: {}", self.pf_warn));
        }
    }

    // every 5 min each app's private memory goes into a 3 h series; a leak = grew >= 800 MB and >= 40 % over >= 2 h, steadily
    pub fn leak_watch(&mut self, s: &S) {
        if mins(s.at, self.last_trend_at) < 5.0 { return; } self.last_trend_at = s.at;
        let mut present = std::collections::HashSet::new();
        for g in &s.groups {
            if matches!(g.kind, "sistema" | "jogo" | "pesado") { continue; }
            let key = g.name.to_lowercase(); present.insert(key.clone());
            let restart = self.trends.get(&key).is_none_or(|t| (t.count - g.count).abs() > 2);   // ±2: browsers' helpers come and go
            if restart { let la = self.trends.get(&key).map(|t| t.last_alert).unwrap_or(MIN); self.trends.insert(key.clone(), Trend { privs: vec![], count: g.count, last_alert: la }); }
            let t = self.trends.get_mut(&key).unwrap();
            t.privs.push(g.private); if t.privs.len() > 37 { t.privs.remove(0); }   // 3 h
            if let Some(v) = leak_verdict(&t.privs) {
                if policy_on("p3") && secs(s.at, t.last_alert) >= 6.0 * 3600.0 {
                    t.last_alert = s.at;
                    emit("warn", &format!("{} parece estar vazando memória", g.name), &format!("{} · fechar e reabrir devolve essa memória", v));
                    act(s.at, &format!("P3 vazamento: {} {} (agora {} GB)", g.name, v, n(gb(g.private as f64), 1)));
                }
            }
        }
        self.trends.retain(|k, _| present.contains(k));
    }
}

pub fn pagefile_verdict(exists: bool, auto: bool, alloc_mb: i64, peak_mb: i64, vol_free_gb: f64) -> Option<String> {
    if !exists { return Some("pagefile desligado: o limite de commit fica igual à RAM e apps pesados fecham com 'memória insuficiente' · reative em Memória virtual > gerenciado pelo sistema".into()); }
    if auto && vol_free_gb < 10.0 { return Some(format!("só {} GB livres no disco do pagefile: o Windows não consegue aumentá-lo sob pressão · libere espaço", n(vol_free_gb, 0))); }
    if !auto && alloc_mb > 0 && peak_mb as f64 > 0.8 * alloc_mb as f64 { return Some(format!("pagefile de tamanho fixo ({} MB) já chegou a {} MB de uso · prefira 'gerenciado pelo sistema'", n(alloc_mb as f64, 0), n(peak_mb as f64, 0))); }
    None
}
pub fn leak_verdict(p: &[i64]) -> Option<String> {
    let cnt = p.len(); if cnt < 25 { return None; }   // >= 2 h of 5-min points
    let growth = (p[cnt - 1] - p[0]) as f64;
    if growth < 800e6 || growth < 0.4 * p[0] as f64 { return None; }
    let mx = (cnt - 1) as f64 / 2.0; let my = p.iter().map(|x| *x as f64).sum::<f64>() / cnt as f64;
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (i, v) in p.iter().enumerate() { let dx = i as f64 - mx; let dy = *v as f64 - my; sxy += dx * dy; sxx += dx * dx; syy += dy * dy; }
    if syy == 0.0 || sxy * sxy / (sxx * syy) < 0.8 { return None; }
    Some(format!("+{} GB em {} h sem abrir janelas novas", n(gb(growth), 1), n((cnt - 1) as f64 * 5.0 / 60.0, 1)))
}

/// (name like C:\pagefile.sys, allocated MB, peak MB) per pagefile, from SystemPageFileInformation (18)
pub fn pagefiles() -> Vec<(String, i64, i64)> {
    let mut buf = vec![0u8; 4096]; let mut ret = 0u32;
    if unsafe { NtQuerySystemInformation(18, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut ret) } != 0 || ret == 0 { return vec![]; }
    let mut out = vec![]; let mut off = 0usize;
    loop {
        let b = &buf[off..]; let r = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let len = u16::from_le_bytes(b[16..18].try_into().unwrap()) as usize; let ptr = u64::from_le_bytes(b[24..32].try_into().unwrap()) as *const u16;
        let mut name = if len > 0 && !ptr.is_null() { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len / 2) }) } else { String::new() };
        if let Some(x) = name.strip_prefix(r"\??\") { name = x.to_string(); }
        out.push((name, r(4) as i64 * 4096 >> 20, r(12) as i64 * 4096 >> 20));   // TotalSize, PeakUsage (pages)
        let next = r(0) as usize; if next == 0 { break; } off += next;
    }
    out
}
fn paging_files() -> Option<Vec<String>> {
    let key = wide(r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management"); let val = wide("PagingFiles");
    let mut buf = vec![0u16; 2048]; let mut len = (buf.len() * 2) as u32;
    if unsafe { RegGetValueW(0x80000002u32 as i32 as isize, key.as_ptr(), val.as_ptr(), 0x20, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len) } != 0 { return None; }   // HKLM, RRF_RT_REG_MULTI_SZ
    Some(String::from_utf16_lossy(&buf[..len as usize / 2]).split('\0').filter(|x| !x.is_empty()).map(String::from).collect())
}
#[link(name = "kernel32")]
unsafe extern "system" { fn GetDiskFreeSpaceExW(root: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> BOOL; }
fn free_gb(path: &str) -> Option<f64> {
    let root = wide(&format!("{}\\", path.get(..2)?)); let mut a = 0u64;
    if unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut a, std::ptr::null_mut(), std::ptr::null_mut()) } == 0 { return None; }
    Some(a as f64 / 1073741824.0)
}
/// the game's largest "shared" GPU allocation (system RAM used as VRAM), from \GPU Process Memory(pid_<pid>_*)\Shared Usage
pub fn game_shared_gpu_bytes(pids: Vec<u32>) -> f64 {
    const PATH: &str = r"\GPU Process Memory(*)\Shared Usage";
    let pdh = Pdh::open(&[PATH]); pdh.collect();
    pdh.array(PATH).into_iter().filter(|(name, _)| pids.iter().any(|p| name.starts_with(&format!("pid_{}_", p)))).map(|x| x.1).fold(0.0, f64::max)
}
