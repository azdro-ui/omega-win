// P4 — memory rehydration. P1 compresses idle apps so a game has room; the price came when you went back to them (lab, 27/11:
// 2.3–3.1 s to reopen a 3 GB app). When the game/heavy app that caused it CLOSES, P4 brings back exactly the pages each app had
// in RAM before P1 compressed it, in the background, so the alt-tab back is instant.
// Lab (ram\lab\run-rehydrate-ab.ps1, 1.2 GB app, 2 rounds): reopening took 1.2 s compressed vs 3–5 ms after rehydration
// (~300x); PrefetchVirtualMemory is refused for other processes (error 5), so the pages are read with ReadProcessMemory.
// Only what was resident: right before P1's EmptyWorkingSet, QueryWorkingSet records the app's private resident pages as
// ranges; reading all committed memory instead would inflate RAM with pages the app never touched (Opera: 9 GB committed vs
// 2.7 GB resident). The pages are read into a scratch buffer that is overwritten and cleared — nothing is kept or logged.
// Only apps P1 itself compressed (never games, anti-cheat, system), same PID + start time, within free memory minus 2 GB.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;

static partial class OmegaRam
{
    class Snap { public int Pid; public long Ticks; public string Name; public List<long[]> Ranges; public long Bytes; public DateTime At; }
    static readonly List<Snap> snaps = new List<Snap>(); static readonly object SnapLock = new object();
    static string episodeApp; // the game/heavy app whose arrival made P1 compress
    [DllImport("psapi.dll", SetLastError = true)] static extern bool QueryWorkingSet(IntPtr h, IntPtr buf, int size);
    [DllImport("kernel32.dll")] static extern bool ReadProcessMemory(IntPtr h, IntPtr addr, byte[] buf, UIntPtr len, out UIntPtr read);
    [DllImport("kernel32.dll")] static extern IntPtr VirtualAlloc(IntPtr a, UIntPtr size, uint type, uint prot);
    [DllImport("kernel32.dll")] static extern bool VirtualFree(IntPtr a, UIntPtr size, uint type);

    // private (unshared) resident pages of a process, coalesced into [start, length] byte ranges
    static List<long[]> WsRanges(IntPtr h, out long bytes)
    {
        bytes = 0; var ranges = new List<long[]>(); int size = 1 << 20;
        for (int tries = 0; tries < 4; tries++)
        {
            var buf = Marshal.AllocHGlobal(size);
            try
            {
                if (!QueryWorkingSet(h, buf, size))
                {
                    if (Marshal.GetLastWin32Error() != 24) return ranges; // ERROR_BAD_LENGTH = too small: first slot holds the count
                    size = (int)Math.Min(int.MaxValue / 2, ((long)Marshal.ReadIntPtr(buf) + 8192) * 8 + 16); continue;
                }
                long n = (long)Marshal.ReadIntPtr(buf); var vpns = new List<long>((int)Math.Min(n, 4000000));
                for (long i = 0; i < n; i++) { long e = (long)Marshal.ReadIntPtr(buf, (int)(8 + i * 8)); if ((e & 0x100) == 0) vpns.Add(e >> 12); } // bit 8 = shared
                vpns.Sort();
                long start = -1, prev = -2;
                foreach (var v in vpns)
                {
                    if (v != prev + 1) { if (start >= 0) ranges.Add(new[] { start << 12, (prev - start + 1) << 12 }); start = v; }
                    prev = v;
                }
                if (start >= 0) ranges.Add(new[] { start << 12, (prev - start + 1) << 12 });
                bytes = ranges.Sum(r => r[1]);
                return ranges;
            }
            finally { Marshal.FreeHGlobal(buf); }
        }
        return ranges;
    }
    // called by P1 right before EmptyWorkingSet
    static void SnapBeforeTrim(int pid, long ticks, string name)
    {
        if (!PolicyOn("p4")) return;
        IntPtr h = OpenProcess(0x0410, false, pid); if (h == IntPtr.Zero) return; // QUERY_INFORMATION | VM_READ
        try
        {
            long bytes; var r = WsRanges(h, out bytes);
            if (bytes < 32L << 20) return; // too small to matter
            lock (SnapLock) { snaps.RemoveAll(x => x.Pid == pid); snaps.Add(new Snap { Pid = pid, Ticks = ticks, Name = name, Ranges = r, Bytes = bytes, At = DateTime.Now }); }
        }
        finally { CloseHandle(h); }
    }
    // read the recorded ranges back into the process (pages fault in from the compression store / pagefile); returns bytes
    static long RehydrateOne(Snap sn, byte[] buf)
    {
        try { using (var p = Process.GetProcessById(sn.Pid)) if (p.StartTime.Ticks != sn.Ticks) return 0; } catch { return 0; } // gone or PID reused
        IntPtr h = OpenProcess(0x0410, false, sn.Pid); if (h == IntPtr.Zero) return 0;
        long done = 0;
        try
        {
            foreach (var r in sn.Ranges)
                for (long off = 0; off < r[1]; off += buf.Length)
                {
                    long n = Math.Min(buf.Length, r[1] - off); UIntPtr got;
                    ReadProcessMemory(h, (IntPtr)(r[0] + off), buf, (UIntPtr)(ulong)n, out got); done += n;
                    if ((done & ((64L << 20) - 1)) == 0) Thread.Sleep(5); // gentle: never a disk storm if pages went to the pagefile
                }
        }
        finally { CloseHandle(h); Array.Clear(buf, 0, buf.Length); }
        return done;
    }
    static void P4Tick(S s)
    {
        if (s.FrontKind == "jogo" || s.FrontKind == "pesado") { episodeApp = s.Front; return; }
        List<Snap> todo;
        lock (SnapLock)
        {
            snaps.RemoveAll(x => (DateTime.Now - x.At).TotalHours > 3); // stale: the user moved on
            if (snaps.Count == 0 || episodeApp == null || s.Groups.Any(g => g.Name.Equals(episodeApp, StringComparison.OrdinalIgnoreCase))) return; // still running
            // most recently used first: the app you are most likely to alt-tab back to
            todo = snaps.OrderByDescending(x => { AppInfo ai; return Apps.TryGetValue(x.Name, out ai) ? ai.LastFront : DateTime.MinValue; }).ToList();
            snaps.Clear();
        }
        var closed = episodeApp; episodeApp = null;
        if (!PolicyOn("p4")) return;
        double budget = s.Avail - 2e9;
        new Thread(() =>
        {
            var sw = Stopwatch.StartNew(); var buf = new byte[1 << 20]; long total = 0; var names = new List<string>();
            foreach (var sn in todo)
            {
                if (total + sn.Bytes > budget) continue; // only what fits with 2 GB to spare
                long b = RehydrateOne(sn, buf); if (b > 0) { total += b; if (!names.Contains(sn.Name)) names.Add(sn.Name); }
            }
            if (total > 0) Act(new S { At = DateTime.Now }, string.Format(Inv, "P4 reidratou {0:N0} MB de {1} ({2:N1} s) depois que {3} fechou — voltar a eles é instantâneo",
                total >> 20, string.Join(", ", names.Take(5).ToArray()), sw.Elapsed.TotalSeconds, closed));
        }) { IsBackground = true, Priority = ThreadPriority.BelowNormal }.Start();
    }

    static void RehydrateSelfTest(Action<bool, string> ok)
    {
        // the whole cycle on ourselves: 96 MB touched -> snapshot -> trimmed -> read back -> resident again
        var block = new byte[96 << 20]; for (int i = 0; i < block.Length; i += 4096) block[i] = 1;
        var me = Process.GetCurrentProcess(); IntPtr h = OpenProcess(0x0410 | 0x0100, false, me.Id);
        long bytes; var r = WsRanges(h, out bytes);
        bool snap = bytes >= 96L << 20 && r.Count > 0;
        EmptyWorkingSet(h); Thread.Sleep(500); me.Refresh(); long trimmed = me.WorkingSet64;
        long back = RehydrateOne(new Snap { Pid = me.Id, Ticks = me.StartTime.Ticks, Name = "self", Ranges = r, Bytes = bytes }, new byte[1 << 20]);
        me.Refresh(); long after = me.WorkingSet64; CloseHandle(h);
        ok(snap && back >= bytes && after - trimmed >= 80L << 20, string.Format(Inv, "P4: retrato de {0:N0} MB residentes ({1} faixas), comprimido para {2:N0} MB, reidratado para {3:N0} MB", bytes >> 20, r.Count, trimmed >> 20, after >> 20));
        ok(RehydrateOne(new Snap { Pid = me.Id, Ticks = 12345, Ranges = r, Bytes = bytes }, new byte[4096]) == 0, "P4: PID reaproveitado por outro processo não é tocado");
        GC.KeepAlive(block);
        // no inflation: 512 MB committed, only 128 MB ever touched -> the snapshot must cover ~128 MB of that block, not 512
        var va = VirtualAlloc(IntPtr.Zero, (UIntPtr)(512UL << 20), 0x3000, 0x04); long b0 = va.ToInt64(), b1 = b0 + (512L << 20);
        for (long off = 0; off < 128L << 20; off += 4096) Marshal.WriteByte(new IntPtr(b0 + off), 1);
        h = OpenProcess(0x0410, false, me.Id); long all; var r2 = WsRanges(h, out all); CloseHandle(h);
        long inBlock = r2.Sum(x => Math.Max(0, Math.Min(x[0] + x[1], b1) - Math.Max(x[0], b0)));
        VirtualFree(va, UIntPtr.Zero, 0x8000);
        ok(inBlock >= 120L << 20 && inBlock <= 136L << 20, string.Format(Inv, "P4: de 512 MB reservados e 128 MB usados, o retrato cobre {0:N0} MB (sem inflar a RAM)", inBlock >> 20));
    }
}
