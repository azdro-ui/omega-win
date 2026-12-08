// P6 — continuous gentle compression (experiment, 2026-12-03), after Meta's TMO/Senpai (ASPLOS 2022) and Google's software-defined
// far memory (ASPLOS 2019): instead of compressing only when a game arrives (P1/P5), keep compressing the cold memory of idle apps
// all day, a little at a time, and learn per app how much of it comes back.
// Why per process and learned: trimming a running Opera put 1.1 of 3.35 GB back within 60 s (measured here); what stays out is
// that app's truly cold memory. Each trimmed process is re-measured >= 5 min later; an app's rebound (EMA) stretches its cooldown,
// and an app that pulls back > 70 % is left alone for 2 h.
// Controller: acts only while available RAM < 35 % of total, never with a game/heavy app in front (P1/P5 own that), never with
// the CPU > 60 % or paging from disk; at most 1.5 GB per minute, halved while the trimmed apps refault > 50 MB/min (back-off).
// Every 10 min the log gets: available RAM, GB held out of RAM, refault MB/min — the numbers for the A/B (--policy p6 off/on).
using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;

static partial class OmegaRam
{
    class PidInfo { public string Name; public long Create, Cpu, PrivWs; public uint Faults; }
    // one system snapshot, per PID, no handles (SYSTEM_PROCESS_INFORMATION, x64 offsets; the self-test checks them against this process)
    static IntPtr pidBuf = IntPtr.Zero; static int pidLen;
    static Dictionary<int, PidInfo> PidTable()
    {
        var r = new Dictionary<int, PidInfo>();
        for (int tries = 0; tries < 4; tries++)
        {
            if (pidBuf == IntPtr.Zero) { pidLen = 2 << 20; pidBuf = Marshal.AllocHGlobal(pidLen); }
            int ret, st = NtQsi(5, pidBuf, pidLen, out ret);
            if (st == unchecked((int)0xC0000004)) { Marshal.FreeHGlobal(pidBuf); pidLen = Math.Max(ret, pidLen) * 2; pidBuf = Marshal.AllocHGlobal(pidLen); continue; }
            if (st != 0) return r;
            for (long off = 0; ; )
            {
                var p = new IntPtr(pidBuf.ToInt64() + off);
                int next = Marshal.ReadInt32(p, 0), len = Marshal.ReadInt16(p, 0x38) & 0xFFFF; var nb = Marshal.ReadIntPtr(p, 0x40);
                var name = len > 0 && nb != IntPtr.Zero ? Marshal.PtrToStringUni(nb, len / 2) : "Idle";
                if (name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) name = name.Substring(0, name.Length - 4);
                r[(int)Marshal.ReadInt64(p, 0x50)] = new PidInfo { Name = name, PrivWs = Marshal.ReadInt64(p, 0x08), Create = Marshal.ReadInt64(p, 0x20),
                    Cpu = Marshal.ReadInt64(p, 0x28) + Marshal.ReadInt64(p, 0x30), Faults = (uint)Marshal.ReadInt32(p, 0x80) };
                if (next == 0) break; off += next;
            }
            return r;
        }
        return r;
    }

    class Trimmed { public string Name; public long Create, PrivWs, Now; public DateTime At; public bool Judged; public uint Faults; }
    class AppRebound { public double Ema = -1; public DateTime BannedUntil = DateTime.MinValue; }
    static readonly Dictionary<int, Trimmed> p6Trimmed = new Dictionary<int, Trimmed>();
    static readonly Dictionary<string, AppRebound> p6Apps = new Dictionary<string, AppRebound>(StringComparer.OrdinalIgnoreCase);
    static Dictionary<int, PidInfo> p6Last; static DateTime p6At = DateTime.MinValue, p6ReportAt = DateTime.MinValue;
    static double p6K = 1, p6RefaultMB; static long p6Held; static int p6Trims; static readonly List<double> p6Avail = new List<double>();

    // available RAM below this is "not enough free": 35 % of total (5.6 GB on 16 GB)
    static double P6Need(double avail, double total) { return Math.Max(0, 0.35 * total - avail); }
    // learned rebound -> minutes before the same process may be trimmed again; > 70 % = not worth it
    static double P6Cooldown(double rebound) { return rebound < 0 ? 10 : rebound > 0.7 ? double.PositiveInfinity : 10 * (1 + 8 * rebound); }
    // back-off: refaults of the trimmed set above 50 MB/min halve the pace, calm minutes give it back slowly
    static double P6Pace(double k, double refaultMBmin) { return refaultMBmin > 50 ? Math.Max(0.25, k / 2) : Math.Min(1, k + 0.1); }
    static double Ema(double prev, double x) { return prev < 0 ? x : 0.6 * prev + 0.4 * x; }

    static void SenpaiTick(S s)
    {
        if ((s.At - p6At).TotalSeconds < 60) return;
        double mins = p6At == DateTime.MinValue ? 1 : (s.At - p6At).TotalMinutes; p6At = s.At;
        var now = PidTable(); var prev = p6Last; p6Last = now;
        p6Avail.Add(s.Avail);

        // 1. re-measure what was trimmed: how much stayed out, how fast it faults back, and learn each app's rebound
        long held = 0; double refault = 0;
        foreach (var kv in p6Trimmed.ToList())
        {
            PidInfo pi; var t = kv.Value;
            if (!now.TryGetValue(kv.Key, out pi) || pi.Create != t.Create) { p6Trimmed.Remove(kv.Key); continue; }   // exited / PID reused
            // what came back = private working set regrowth since last tick. Page-fault counts also include brand-new (demand-zero)
            // memory: 9.8 GB/min of noise that pinned the pace at 25 % (lab, 2026-12-04)
            held += Math.Max(0, t.PrivWs - pi.PrivWs); refault += Math.Max(0, pi.PrivWs - t.Now) / 1048576.0 / mins; t.Now = pi.PrivWs;
            if (!t.Judged && (s.At - t.At).TotalMinutes >= 5)
            {
                t.Judged = true; AppRebound a; if (!p6Apps.TryGetValue(t.Name, out a)) p6Apps[t.Name] = a = new AppRebound();
                a.Ema = Ema(a.Ema, Math.Min(1, (double)pi.PrivWs / Math.Max(1, t.PrivWs)));
                if (a.Ema > 0.7) { a.BannedUntil = s.At.AddHours(2); Act(s, string.Format(Inv, "P6 aprendeu: {0} puxa de volta {1:P0} do que é comprimido — fica de fora por 2 h", t.Name, a.Ema)); }
            }
        }
        p6Held = held; p6RefaultMB = refault; p6K = P6Pace(p6K, refault);
        if ((s.At - p6ReportAt).TotalMinutes >= 10 && p6Avail.Count > 0)
        {
            Log(string.Format(Inv, "P6 resumo: disponível médio {0:N1} GB · {1:N2} GB mantidos fora da RAM · volta {2:N0} MB/min · {3} compressões · ritmo {4:P0}",
                p6Avail.Average() / 1073741824.0, held / 1073741824.0, refault, p6Trims, p6K));
            p6Avail.Clear(); p6Trims = 0; p6ReportAt = s.At;
        }

        // 2. act only when free RAM is short, the user is not gaming/editing and the machine is calm
        double need = P6Need(s.Avail, s.Total);
        if (!PolicyOn("p6") || need <= 0 || prev == null || s.FrontKind == "jogo" || s.FrontKind == "pesado" || s.Cpu > 60 || s.HardReads > 150) return;
        double budget = Math.Min(need, 1.5e9 * p6K);
        var idleGroups = new HashSet<string>(s.Groups.Where(g => !g.Front && g.IdleMin >= 10 && (Trimmable.Contains(g.Kind) || g.Kind == "dev")
            && !NeverTrim.Contains(g.Name.ToLowerInvariant())).Select(g => g.Name), StringComparer.OrdinalIgnoreCase);
        var cands = now.Where(kv =>
            {
                PidInfo pv; AppRebound a; Trimmed t;
                if (!idleGroups.Contains(kv.Value.Name) || kv.Value.PrivWs < 64L << 20) return false;
                if (!prev.TryGetValue(kv.Key, out pv) || pv.Create != kv.Value.Create) return false;          // new process: wait a minute
                if ((kv.Value.Cpu - pv.Cpu) / 1e4 / mins > 600) return false;                                   // > 1 % of a core: busy (e.g. a transcription)
                p6Apps.TryGetValue(kv.Value.Name, out a);
                if (a != null && a.BannedUntil > s.At) return false;
                return !(p6Trimmed.TryGetValue(kv.Key, out t) && (s.At - t.At).TotalMinutes < P6Cooldown(a == null ? -1 : a.Ema));
            })
            .OrderByDescending(kv => kv.Value.PrivWs).ToList();
        double done = 0; var names = new List<string>();
        foreach (var kv in cands)
        {
            if (done >= budget) break;
            var h = OpenProcess(0x1000 | 0x0100, false, kv.Key); if (h == IntPtr.Zero) continue;   // QUERY_LIMITED_INFORMATION | SET_QUOTA
            try
            {
                if (!EmptyWorkingSet(h)) continue;
                p6Trimmed[kv.Key] = new Trimmed { Name = kv.Value.Name, Create = kv.Value.Create, PrivWs = kv.Value.PrivWs, At = s.At, Now = 0 };   // ~0 right after the trim
                done += kv.Value.PrivWs; p6Trims++; if (!names.Contains(kv.Value.Name)) names.Add(kv.Value.Name);
            }
            finally { CloseHandle(h); }
        }
        if (done > 0) NoteEffect("P6", s);
        if (done > 0) Act(s, string.Format(Inv, "P6 tirou {0:N0} MB frios da memória ativa de {1} (disponível {2:N1} GB, alvo {3:N1} GB, ritmo {4:P0})",
            done / 1048576, string.Join(", ", names.Take(5).ToArray()), s.Avail / 1073741824.0, 0.35 * s.Total / 1073741824.0, p6K));
    }

    static void SenpaiSelfTest(Action<bool, string> ok)
    {
        var me = System.Diagnostics.Process.GetCurrentProcess(); var t = PidTable(); PidInfo pi;
        bool found = t.TryGetValue(me.Id, out pi);
        ok(found && pi.Name.Equals(me.ProcessName, StringComparison.OrdinalIgnoreCase) && pi.PrivWs > 1 << 20 && pi.PrivWs <= me.WorkingSet64 + (8 << 20)
           && Math.Abs(DateTime.FromFileTime(pi.Create).Ticks - me.StartTime.Ticks) < TimeSpan.TicksPerSecond && pi.Faults > 0,
           string.Format(Inv, "P6: retrato por PID sem abrir processos bate com este processo ({0} processos, nome, memória privada, início, faltas)", t.Count));
        ok(P6Need(7e9, 16e9) == 0 && Math.Abs(P6Need(4e9, 16e9) - 1.6e9) < 1e6, "P6: só age com menos de 35% de RAM disponível (4 GB de 16 = falta 1,6 GB)");
        ok(P6Cooldown(-1) == 10 && P6Cooldown(0.1) < 20 && P6Cooldown(0.5) == 50 && double.IsInfinity(P6Cooldown(0.8)), "P6: quem volta pouco é recomprimido em 10–20 min; 50% = 50 min; > 70% = deixado em paz");
        ok(P6Pace(1, 120) == 0.5 && P6Pace(0.25, 300) == 0.25 && Math.Abs(P6Pace(0.5, 10) - 0.6) < 1e-9, "P6: volta acima de 50 MB/min reduz o ritmo pela metade (mínimo 25%); calma devolve aos poucos");
        ok(Math.Abs(Ema(-1, 0.3) - 0.3) < 1e-9 && Math.Abs(Ema(0.3, 0.8) - 0.5) < 1e-9, "P6: média móvel do rebote por app");
    }
}
