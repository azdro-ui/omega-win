// The compression store's real numbers (SystemStoreInformation / MemCompressionInfoRequest, read-only, unelevated, bytes) and
// the real effect of each action, logged 30 s later: available RAM and the store (logical, physical, how much went to the
// pagefile). Before 2026-12-04 the engine reported trimmed working sets as "compressed": 4.9 GB claimed vs +2.9 GB measured.
use crate::engine::*;
use crate::ffi::*;
use crate::util::*;
use std::ffi::c_void;

#[repr(C)] struct Ssi { version: u32, class: u32, data: *mut c_void, length: u32 }
#[repr(C)] #[derive(Default)] struct Mci { ver: u32, pid: u32, ws_bytes: u32, data: u64, compressed: u64, unique: u64 }

pub fn read_store(s: &mut S) {
    let mut m = Mci { ver: 3, ..Default::default() };
    let mut q = Ssi { version: 1, class: 22, data: &mut m as *mut Mci as *mut c_void, length: std::mem::size_of::<Mci>() as u32 };
    let mut ret = 0;
    if unsafe { NtQuerySystemInformation(109, &mut q as *mut Ssi as *mut c_void, std::mem::size_of::<Ssi>() as u32, &mut ret) } != 0 { return; }
    s.store_logical = m.data as f64; s.store_bytes = m.compressed as f64; s.store_resident = (m.ws_bytes as f64).min(m.compressed as f64);
}

pub struct Note { pub label: String, pub at: Ft, pub avail: f64, pub logical: f64, pub bytes: f64, pub resident: f64 }
impl Engine {
    pub fn note_effect(&mut self, label: &str, s: &S) {
        self.notes.push(Note { label: label.into(), at: s.at, avail: s.avail, logical: s.store_logical, bytes: s.store_bytes, resident: s.store_resident });
    }
    pub fn effect_tick(&mut self, s: &S) {
        let (due, keep): (Vec<Note>, Vec<Note>) = std::mem::take(&mut self.notes).into_iter().partition(|x| secs(s.at, x.at) >= 30.0);
        self.notes = keep;
        for x in due { act(s.at, &effect_line(&x, s)); }
    }
}
pub fn effect_line(x: &Note, s: &S) -> String {
    let g = |v: f64| format!("{}{} GB", if v >= 0.0 { "+" } else { "−" }, n(gb(v.abs()), 2));
    format!("efeito real de {} ({} s depois, aproximado): disponível {} · depósito {} lógicos ocupando {}, {} no pagefile", x.label, secs(s.at, x.at) as i64,
        g(s.avail - x.avail), g(s.store_logical - x.logical), g(s.store_bytes - x.bytes), g((s.store_bytes - s.store_resident) - (x.bytes - x.resident)))
}
