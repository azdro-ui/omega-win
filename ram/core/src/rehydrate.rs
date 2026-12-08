// P4 — memory rehydration (port of Rehydrate.cs). When the game/heavy app that made P1/P5 compress CLOSES, the pages each app
// had in RAM right before are read back in the background, so the alt-tab back is instant (lab: 1.2 s compressed vs 3-5 ms
// rehydrated). PrefetchVirtualMemory is refused for other processes, so the pages are read with ReadProcessMemory into a
// scratch buffer that is overwritten and cleared — nothing is kept. Only what was resident (QueryWorkingSet, private pages),
// same PID + start time, within free memory minus 2 GB, most recently used app first.
use crate::engine::*;
use crate::ffi::*;
use crate::util::*;
use std::ffi::c_void;

#[derive(Clone)]
pub struct Snap { pub pid: u32, pub ticks: i64, pub name: String, pub ranges: Vec<(u64, u64)>, pub bytes: u64, pub at: Ft }

/// private (unshared) resident pages, coalesced into (start, length) byte ranges
pub fn ws_ranges(h: HANDLE) -> (Vec<(u64, u64)>, u64) {
    let mut size = 1usize << 20;
    for _ in 0..4 {
        let mut buf = vec![0u64; size / 8];
        if unsafe { K32QueryWorkingSet(h, buf.as_mut_ptr() as *mut c_void, (buf.len() * 8) as u32) } == 0 {
            if unsafe { GetLastError() } != 24 { return (vec![], 0); }   // ERROR_BAD_LENGTH: first slot holds the count
            size = ((buf[0] as usize + 8192) * 8 + 16).min(i32::MAX as usize / 2); continue;
        }
        let cnt = buf[0] as usize;
        let mut vpns: Vec<u64> = buf[1..=cnt.min(buf.len() - 1)].iter().filter(|e| *e & 0x100 == 0).map(|e| e >> 12).collect();   // bit 8 = shared
        vpns.sort_unstable();
        let mut ranges = vec![]; let (mut start, mut prev) = (u64::MAX, u64::MAX - 1);
        for v in vpns { if v != prev.wrapping_add(1) { if start != u64::MAX { ranges.push((start << 12, (prev - start + 1) << 12)); } start = v; } prev = v; }
        if start != u64::MAX { ranges.push((start << 12, (prev - start + 1) << 12)); }
        let bytes = ranges.iter().map(|r| r.1).sum(); return (ranges, bytes);
    }
    (vec![], 0)
}

impl Engine {
    /// called right before EmptyWorkingSet by P1/P5
    pub fn snap_before_trim(&mut self, pid: u32, ticks: i64, name: &str) {
        if !policy_on("p4") { return; }
        let Some(h) = Proc::open(pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ) else { return };
        let (r, bytes) = ws_ranges(h.0);
        if bytes < 32 << 20 { return; }   // too small to matter
        self.snaps.retain(|x| x.pid != pid);
        self.snaps.push(Snap { pid, ticks, name: name.into(), ranges: r, bytes, at: now() });
    }
    pub fn p4_tick(&mut self, s: &S) {
        if s.front_kind == "jogo" || s.front_kind == "pesado" { self.episode_app = Some(s.front.clone()); return; }
        self.snaps.retain(|x| secs(now(), x.at) <= 3.0 * 3600.0);   // stale: the user moved on
        let Some(ep) = self.episode_app.clone() else { return };
        if self.snaps.is_empty() || groups_of(s, &ep).is_some() { return; }   // still running
        let mut todo = std::mem::take(&mut self.snaps);
        todo.sort_by_key(|x| std::cmp::Reverse(self.apps.get(&x.name.to_lowercase()).map(|a| a.last_front).unwrap_or(MIN)));   // most recently used first
        self.episode_app = None;
        if !policy_on("p4") { return; }
        let budget = s.avail - 2e9;
        std::thread::Builder::new().name("P4".into()).spawn(move || {
            let t0 = std::time::Instant::now(); let mut buf = vec![0u8; 1 << 20]; let mut total = 0u64; let mut names: Vec<String> = vec![];
            for sn in &todo {
                if (total + sn.bytes) as f64 > budget { continue; }   // only what fits with 2 GB to spare
                let b = rehydrate_one(sn, &mut buf); if b > 0 { total += b; if !names.contains(&sn.name) { names.push(sn.name.clone()); } }
            }
            if total > 0 { act(now(), &format!("P4 reidratou {} MB de {} ({} s) depois que {} fechou — voltar a eles é instantâneo",
                n((total >> 20) as f64, 0), names.iter().take(5).cloned().collect::<Vec<_>>().join(", "), n(t0.elapsed().as_secs_f64(), 1), ep)); }
        }).ok();
    }
}
/// reads the recorded ranges back (pages fault in from the store / pagefile); returns bytes
pub fn rehydrate_one(sn: &Snap, buf: &mut [u8]) -> u64 {
    if crate::procs::start_ticks(sn.pid) != sn.ticks { return 0; }   // gone or PID reused
    let Some(h) = Proc::open(sn.pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ) else { return 0 };
    let mut done = 0u64;
    for r in &sn.ranges {
        let mut off = 0u64;
        while off < r.1 {
            let len = (buf.len() as u64).min(r.1 - off); let mut got = 0usize;
            unsafe { ReadProcessMemory(h.0, (r.0 + off) as *const c_void, buf.as_mut_ptr() as *mut c_void, len as usize, &mut got) };
            done += len; off += len;
            if done & ((64 << 20) - 1) == 0 { std::thread::sleep(std::time::Duration::from_millis(5)); }   // gentle: never a disk storm
        }
    }
    buf.fill(0); done
}
