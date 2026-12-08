// Omega "perito de travadas" (stutter detective) — part of the RAM engine: it already knows which game is in front, reads
// counters without opening processes and talks to the island.
// While a game is in front, PresentMon streams every frame (ETW; no admin needed for a member of Performance Log Users,
// which this user is) and a sampler records what the system was doing, 10x per second. Each stutter (a frame longer than
// 2.5x the median AND 20 ms above it) is matched against whatever spiked in the same instant: disk reads (memory paged out /
// the game streaming data), driver time (DPC/ISR), another process's CPU or page faults — or, with no outside culprit, the
// frame itself (CPU busy = shader compilation / loading, GPU busy = a heavy scene). Stutters at a regular interval (like the
// 5.02 s one in The Last of Us) are reported as periodic: typical of software polling hardware on a timer.
// Per-process data comes from NtQuerySystemInformation (the kernel's own record): no handle is opened on any process, so the
// game and its anti-cheat are never touched. Reports: stutters.log, stutter-<game>-<time>.txt, one island summary per session.
//   omega-ram.exe --perito <frames.csv>   analyse a recorded PresentMon capture (frames only: no system data there)
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;

static partial class OmegaRam
{
    class Stutter { public double T, Ms, CpuBusy, GpuBusy; public string Kind, Text; }
    class SysSample { public double T, PageReads, DiskMB, Dpc, Isr; }
    class ProcSample { public double T; public Dictionary<string, double> Cpu, Faults; } // % of one core, hard faults/s, per image

    // Rolling median of the last 240 frame times, kept sorted (cheap even at 240 fps).
    class StutterDetector
    {
        readonly Queue<double> win = new Queue<double>(); readonly List<double> sorted = new List<double>();
        public double Median { get { return sorted.Count == 0 ? 0 : sorted[sorted.Count / 2]; } }
        public bool Feed(double ft)
        {
            bool spike = win.Count >= 60 && ft > Math.Max(2.5 * Median, Median + 20);
            win.Enqueue(ft); int i = sorted.BinarySearch(ft); sorted.Insert(i < 0 ? ~i : i, ft);
            if (win.Count > 240) { var old = win.Dequeue(); int j = sorted.BinarySearch(old); if (j >= 0) sorted.RemoveAt(j); }
            return spike;
        }
    }

    static double Med(IEnumerable<double> xs) { var s = xs.OrderBy(x => x).ToList(); return s.Count == 0 ? 0 : s[s.Count / 2]; }
    static double Val(Dictionary<string, double> d, string k) { double v; return d.TryGetValue(k, out v) ? v : 0; }

    // Event times (s) -> period in s, or 0. Each interval is tried as the base period; missed stutters show up as 2x-3x.
    static double Periodicity(IList<double> t)
    {
        if (t.Count < 5) return 0;
        var iv = new List<double>(); for (int i = 1; i < t.Count; i++) iv.Add(t[i] - t[i - 1]);
        double best = 0; int bestHits = 0;
        foreach (var cand in iv)
        {
            if (cand < 0.5 || cand > 120) continue;
            // tolerance on the raw interval (dividing it by k let random gaps "fit" some period: caught by the self-test)
            var fits = iv.Where(x => { double k = Math.Round(x / cand); return k >= 1 && k <= 3 && Math.Abs(x - k * cand) <= 0.06 * cand; }).ToList();
            if (fits.Count > bestHits) { bestHits = fits.Count; best = fits.Average(x => x / Math.Round(x / cand)); }
        }
        return bestHits >= 4 && bestHits >= 0.6 * iv.Count ? best : 0;
    }

    // What spiked in the same instant as the stutter ending at T (ms) and lasting `ms`? -> { kind, text }
    static string[] Attribute(double T, double ms, double cpuBusy, double gpuBusy, string game, IList<SysSample> sys, IList<ProcSample> procs)
    {
        double w0 = T - ms - 150, w1 = T + 100, b0 = T - 8000, b1 = T - ms - 400;
        var win = sys.Where(x => x.T >= w0 && x.T <= w1).ToList(); var bas = sys.Where(x => x.T >= b0 && x.T <= b1).ToList();
        var cands = new List<Tuple<double, string, string>>();
        if (win.Count > 0 && bas.Count >= 10)
        {
            double pr = win.Max(x => x.PageReads), prb = Med(bas.Select(x => x.PageReads));
            if (pr >= Math.Max(150, 6 * prb))
                cands.Add(Tuple.Create(pr / Math.Max(prb, 25), "disco", string.Format(Inv, "leitura de disco: {0:N0} páginas/s ({1:N0} MB/s) — memória paginada ou o jogo carregando dados", pr, win.Max(x => x.DiskMB))));
            double d = win.Max(x => Math.Max(x.Dpc, x.Isr)), db = Med(bas.Select(x => Math.Max(x.Dpc, x.Isr)));
            if (d >= Math.Max(3, 3 * db))
                cands.Add(Tuple.Create(d / Math.Max(db, 1), "driver", string.Format(Inv, "driver: {0:N1}% do tempo em DPC/interrupção (rede, áudio ou USB)", d)));
        }
        var pw = procs.Where(x => x.T >= T - ms - 600 && x.T <= T + 350).ToList(); var pb = procs.Where(x => x.T >= b0 && x.T <= T - ms - 700).ToList();
        if (pw.Count > 0 && pb.Count >= 4)
            foreach (var name in pw.SelectMany(x => x.Cpu.Keys).Distinct())
            {
                if (name.Equals(game, StringComparison.OrdinalIgnoreCase) || name == "Idle") continue;
                double c = pw.Max(x => Val(x.Cpu, name)), cb = Med(pb.Select(x => Val(x.Cpu, name)));
                if (c >= 30 && c >= 4 * (cb + 5)) cands.Add(Tuple.Create(c / (cb + 5), "proc:" + name, string.Format(Inv, "{0} usou {1:N0}% de um núcleo", name, c)));
                double f = pw.Max(x => Val(x.Faults, name)), fb = Med(pb.Select(x => Val(x.Faults, name)));
                if (f >= 100 && f >= 6 * (fb + 10)) cands.Add(Tuple.Create(f / (fb + 10), "faltas:" + name, string.Format(Inv, "{0} leu {1:N0} páginas/s do disco", name, f)));
            }
        if (cands.Count > 0) { var top = cands.OrderByDescending(x => x.Item1).First(); return new[] { top.Item2, top.Item3 }; }
        if (cpuBusy >= 0.6 * ms) return new[] { "jogo-cpu", "no próprio jogo (CPU): compilação de shader ou carregamento de área" };
        if (gpuBusy >= 0.6 * ms) return new[] { "jogo-gpu", "no próprio jogo (GPU): cena pesada ou troca de recursos" };
        return new[] { "espera", "espera de sincronização (VSync / fila de frames), sem culpado externo" };
    }
    static string KindLabel(string k)
    {
        if (k.StartsWith("proc:")) return k.Substring(5) + " usando CPU";
        if (k.StartsWith("faltas:")) return k.Substring(7) + " lendo do disco";
        switch (k) { case "disco": return "leitura de disco"; case "driver": return "driver (DPC/interrupção)"; case "jogo-cpu": return "o próprio jogo (CPU)"; case "jogo-gpu": return "o próprio jogo (GPU)"; default: return "sincronização"; }
    }

    // ------------------------------------------------------------------ per-process CPU + hard faults, no handles
    [DllImport("ntdll.dll", EntryPoint = "NtQuerySystemInformation")] static extern int NtQsi(int cls, IntPtr buf, int len, out int ret);
    static IntPtr qsiBuf = IntPtr.Zero; static int qsiLen;
    static Dictionary<string, double[]> ProcTotals() // image -> { cpu time (100 ns), hard faults }, summed over instances
    {
        var r = new Dictionary<string, double[]>(StringComparer.OrdinalIgnoreCase);
        for (int tries = 0; tries < 4; tries++)
        {
            if (qsiBuf == IntPtr.Zero) { qsiLen = 2 << 20; qsiBuf = Marshal.AllocHGlobal(qsiLen); }
            int ret, st = NtQsi(5, qsiBuf, qsiLen, out ret);   // SystemProcessInformation
            if (st == unchecked((int)0xC0000004)) { Marshal.FreeHGlobal(qsiBuf); qsiLen = Math.Max(ret, qsiLen) * 2; qsiBuf = Marshal.AllocHGlobal(qsiLen); continue; }
            if (st != 0) return r;
            long off = 0;
            while (true)
            {
                var p = new IntPtr(qsiBuf.ToInt64() + off);
                int next = Marshal.ReadInt32(p, 0), len = Marshal.ReadInt16(p, 0x38) & 0xFFFF; var nb = Marshal.ReadIntPtr(p, 0x40);
                var name = len > 0 && nb != IntPtr.Zero ? Marshal.PtrToStringUni(nb, len / 2) : "Idle";
                if (name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) name = name.Substring(0, name.Length - 4);
                double cpu = Marshal.ReadInt64(p, 0x28) + Marshal.ReadInt64(p, 0x30), faults = (uint)Marshal.ReadInt32(p, 0x10);
                double[] a; if (!r.TryGetValue(name, out a)) r[name] = a = new double[2];
                a[0] += cpu; a[1] += faults;
                if (next == 0) break; off += next;
            }
            return r;
        }
        return r;
    }

    // ------------------------------------------------------------------ fast PDH query (own instance, 10 Hz)
    class PdhQ
    {
        [DllImport("pdh.dll", CharSet = CharSet.Unicode)] static extern int PdhOpenQuery(string src, IntPtr user, out IntPtr q);
        [DllImport("pdh.dll", CharSet = CharSet.Unicode)] static extern int PdhAddEnglishCounter(IntPtr q, string path, IntPtr user, out IntPtr c);
        [DllImport("pdh.dll")] static extern int PdhCollectQueryData(IntPtr q);
        [DllImport("pdh.dll")] static extern int PdhCloseQuery(IntPtr q);
        [StructLayout(LayoutKind.Explicit)] struct Fmt { [FieldOffset(0)] public uint Status; [FieldOffset(8)] public double D; }
        [DllImport("pdh.dll")] static extern int PdhGetFormattedCounterValue(IntPtr c, uint fmt, IntPtr type, out Fmt v);
        readonly IntPtr q; readonly IntPtr[] c;
        public PdhQ(string[] paths)
        {
            PdhOpenQuery(null, IntPtr.Zero, out q); var qq = q;
            c = paths.Select(p => { IntPtr h; return PdhAddEnglishCounter(qq, p, IntPtr.Zero, out h) == 0 ? h : IntPtr.Zero; }).ToArray();
            PdhCollectQueryData(q);
        }
        public void Collect() { PdhCollectQueryData(q); }
        public double Get(int i) { Fmt v; return c[i] != IntPtr.Zero && PdhGetFormattedCounterValue(c[i], 0x200 | 0x8000, IntPtr.Zero, out v) == 0 ? v.D : 0; } // DOUBLE | NOCAP100
        public void Close() { PdhCloseQuery(q); }
    }

    // ------------------------------------------------------------------ PresentMon child, killed with us (job object)
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateJobObject(IntPtr sa, string name);
    [DllImport("kernel32.dll")] static extern bool SetInformationJobObject(IntPtr job, int cls, IntPtr info, int len);
    [DllImport("kernel32.dll")] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr proc);
    static IntPtr pmJob = IntPtr.Zero;
    static void KillWithUs(Process p)
    {
        if (pmJob == IntPtr.Zero)
        {
            pmJob = CreateJobObject(IntPtr.Zero, null);
            var info = Marshal.AllocHGlobal(144); for (int i = 0; i < 144; i += 4) Marshal.WriteInt32(info, i, 0);
            Marshal.WriteInt32(info, 16, 0x2000);   // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE (BasicLimitInformation.LimitFlags)
            SetInformationJobObject(pmJob, 9, info, 144); Marshal.FreeHGlobal(info); // JobObjectExtendedLimitInformation
        }
        AssignProcessToJobObject(pmJob, p.Handle);
    }

    // ------------------------------------------------------------------ live session
    static readonly object PerLock = new object();
    static readonly Stopwatch perClock = Stopwatch.StartNew();
    static readonly List<SysSample> sysRing = new List<SysSample>();
    static readonly List<ProcSample> procRing = new List<ProcSample>();
    static readonly List<Stutter> pending = new List<Stutter>(), session = new List<Stutter>();
    static Process pmProc; static string pmGame; static StutterDetector det; static int[] cols; static double clockOffset; static int frames;
    static readonly List<double> diskHits = new List<double>(); static DateTime lastDiskForce = DateTime.MinValue;
    static Stutter lastSt; static volatile bool samplerOn; static DateTime sessStart, lastInFront; static bool pmMissingLogged;

    static void PeritoTick(S s)
    {
        bool inGame = s.FrontKind == "jogo";
        if (inGame) lastInFront = DateTime.Now;
        if (pmProc != null && (pmProc.HasExited || (DateTime.Now - lastInFront).TotalSeconds > 30 || (inGame && !s.Front.Equals(pmGame, StringComparison.OrdinalIgnoreCase)))) EndSession();
        if (inGame && pmProc == null && PolicyOn("p3")) StartSession(s.Front);
        lock (PerLock) ProcessPending(false);
    }
    static void StartSession(string game)
    {
        var exe = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "PresentMon.exe");
        if (!File.Exists(exe)) { if (!pmMissingLogged) { pmMissingLogged = true; Log("perito: PresentMon.exe ausente em " + exe); } return; }
        var psi = new ProcessStartInfo(exe, "--process_name \"" + game + ".exe\" --output_stdout --v2_metrics --no_console_stats --stop_existing_session --session_name OmegaPerito --terminate_on_proc_exit")
        { UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true, CreateNoWindow = true };
        lock (PerLock) { det = new StutterDetector(); cols = null; clockOffset = double.MaxValue; frames = 0; session.Clear(); pending.Clear(); lastSt = null; sysRing.Clear(); procRing.Clear(); }
        pmProc = Process.Start(psi); pmGame = game; sessStart = DateTime.Now;
        try { KillWithUs(pmProc); } catch { }
        pmProc.OutputDataReceived += (o, e) => { if (e.Data != null) OnFrameLine(e.Data, false); };
        pmProc.ErrorDataReceived += (o, e) => { };
        pmProc.BeginOutputReadLine(); pmProc.BeginErrorReadLine();
        samplerOn = true; new Thread(SamplerLoop) { IsBackground = true, Priority = ThreadPriority.BelowNormal }.Start();
        Log("perito: sessão iniciada em " + game);
        try { BrainPrepare(game); } catch (Exception e) { Log("cérebro: " + e.Message); }
    }
    static bool Num(string s, out double v) { return double.TryParse(s, NumberStyles.Float, Inv, out v); }
    // one PresentMon CSV line; `offline` = a recorded capture (times as recorded, shorter warm-up)
    static void OnFrameLine(string line, bool offline)
    {
        double now = perClock.Elapsed.TotalMilliseconds; var f = line.Split(',');
        lock (PerLock)
        {
            if (cols == null) { if (f[0] == "Application") cols = new[] { Array.IndexOf(f, "CPUStartTime"), Array.IndexOf(f, "FrameTime"), Array.IndexOf(f, "CPUBusy"), Array.IndexOf(f, "GPUBusy") }; return; }
            double cs, ft, cb, gb;
            if (cols.Min() < 0 || f.Length <= cols.Max() || !Num(f[cols[0]], out cs) || !Num(f[cols[1]], out ft)) return;
            Num(f[cols[2]], out cb); Num(f[cols[3]], out gb);
            if (ft >= 1000) return; // a gap with no frames (alt-tab, minimized, loading screen) is not a stutter (live test: 2.8 s "stutter" in an idle app)
            if (!offline) clockOffset = Math.Min(clockOffset, now - (cs + ft)); // lowest latency seen = best alignment to our clock
            frames++;
            if (det.Feed(ft) && frames > (offline ? 120 : 600)) // skip the loading seconds
            {
                double T = cs + ft + (offline ? 0 : clockOffset);
                if (lastSt != null && T - lastSt.T < 250) { if (ft > lastSt.Ms) { lastSt.Ms = ft; lastSt.CpuBusy = cb; lastSt.GpuBusy = gb; lastSt.T = T; } }
                else { lastSt = new Stutter { T = T, Ms = ft, CpuBusy = cb, GpuBusy = gb }; pending.Add(lastSt); }
            }
        }
    }
    static void SamplerLoop()
    {
        var q = new PdhQ(new[] { @"\Memory\Page Reads/sec", @"\PhysicalDisk(_Total)\Disk Read Bytes/sec", @"\Processor(_Total)\% DPC Time", @"\Processor(_Total)\% Interrupt Time" });
        Dictionary<string, double[]> prev = null; double prevT = 0; int n = 0;
        try
        {
            while (samplerOn)
            {
                Thread.Sleep(100); q.Collect(); double t = perClock.Elapsed.TotalMilliseconds;
                var smp = new SysSample { T = t, PageReads = q.Get(0), DiskMB = q.Get(1) / 1048576, Dpc = q.Get(2), Isr = q.Get(3) };
                ProcSample ps = null;
                if (++n % 3 == 0)
                {
                    var cur = ProcTotals();
                    if (prev != null)
                    {
                        double dt = (t - prevT) / 1000; ps = new ProcSample { T = t, Cpu = new Dictionary<string, double>(StringComparer.OrdinalIgnoreCase), Faults = new Dictionary<string, double>(StringComparer.OrdinalIgnoreCase) };
                        foreach (var kv in cur)
                        {
                            double[] pv; if (!prev.TryGetValue(kv.Key, out pv)) continue;
                            double c = Math.Max(0, kv.Value[0] - pv[0]) / (dt * 1e7) * 100, fl = Math.Max(0, kv.Value[1] - pv[1]) / dt;
                            if (c >= 1) ps.Cpu[kv.Key] = c; if (fl >= 1) ps.Faults[kv.Key] = fl;
                        }
                    }
                    prev = cur; prevT = t;
                }
                lock (PerLock)
                {
                    sysRing.Add(smp); sysRing.RemoveAll(x => x.T < t - 15000);
                    if (ps != null) { procRing.Add(ps); procRing.RemoveAll(x => x.T < t - 15000); }
                }
            }
        }
        finally { q.Close(); }
    }
    // stutters whose window is fully sampled (1 s later) get their verdict; `all` at session end
    static void ProcessPending(bool all)
    {
        double now = perClock.Elapsed.TotalMilliseconds;
        foreach (var st in pending.Where(p => all || p.T + 1000 < now).ToList())
        {
            var a = Attribute(st.T, st.Ms, st.CpuBusy, st.GpuBusy, pmGame, sysRing, procRing);
            st.Kind = a[0]; st.Text = a[1]; session.Add(st); pending.Remove(st);
            // memory running short mid-game: 3 disk-read stutters in 5 min -> P1 compresses idle apps NOW (not next session)
            if (st.Kind == "disco" || st.Kind.StartsWith("faltas:"))
            {
                diskHits.Add(now); diskHits.RemoveAll(t => t < now - 300000);
                if (diskHits.Count >= 3 && (DateTime.Now - lastDiskForce).TotalMinutes >= 10) { lastDiskForce = DateTime.Now; brainForce = true; Log("perito: " + diskHits.Count + " travadas de leitura de disco em 5 min → P1 agora"); }
            }
            try { File.AppendAllText(Path.Combine(Home, "stutters.log"), string.Format(Inv, "{0:yyyy-MM-dd HH:mm:ss} {1} {2:N0} ms · {3}\r\n", DateTime.Now, pmGame, st.Ms, st.Text)); } catch { }
        }
    }
    static void EndSession()
    {
        try { if (!pmProc.HasExited) pmProc.Kill(); } catch { }
        try { pmProc.Dispose(); } catch { }
        pmProc = null; samplerOn = false;
        List<Stutter> all; lock (PerLock) { ProcessPending(true); all = session.ToList(); }
        double mins = (lastInFront - sessStart).TotalMinutes;
        try { BrainFinish(pmGame, all, mins); } catch (Exception e) { Log("cérebro: " + e.Message); } // always releases what it contained
        if (mins < 3 && all.Count == 0) return; // a quick look at the game: nothing to say
        var title = all.Count == 0 ? pmGame + ": sessão lisa" : string.Format(Inv, "{0}: {1} travada{2} em {3:N0} min", pmGame, all.Count, all.Count == 1 ? "" : "s", mins);
        var sub = Summary(all, mins);
        Emit(all.Count == 0 ? "info" : "warn", title, sub);
        Act(new S { At = DateTime.Now }, "perito: " + title + " · " + sub);
        try
        {
            var lines = new List<string> { title, sub, "" };
            lines.AddRange(all.Select(x => string.Format(Inv, "{0,8:N1} s  {1,6:N0} ms  {2}", (x.T - all[0].T) / 1000, x.Ms, x.Text)));
            File.WriteAllLines(Path.Combine(Home, string.Format(Inv, "stutter-{0}-{1:yyyyMMdd-HHmm}.txt", pmGame, sessStart)), lines.ToArray());
        }
        catch { }
    }
    static string Summary(List<Stutter> all, double mins)
    {
        if (all.Count == 0) return string.Format(Inv, "nenhuma travada em {0:N0} min de jogo", mins);
        var top = all.GroupBy(x => x.Kind).OrderByDescending(g => g.Count()).First();
        double p = Periodicity(all.Select(x => x.T / 1000).ToList());
        return string.Format(Inv, "mais comum: {0} ({1}x)", KindLabel(top.Key), top.Count()) +
               (p > 0 ? string.Format(Inv, " · periódica a cada {0:N1} s (software consultando hardware?)", p) : "") +
               string.Format(Inv, " · pior {0:N0} ms", all.Max(x => x.Ms));
    }

    // dashboard: the last game sessions (summary lines of the reports) + what the brain knows per game
    static string SessionsJson()
    {
        var files = new DirectoryInfo(Home).GetFiles("stutter-*.txt").OrderByDescending(f => f.LastWriteTime).Take(8);
        var rows = files.Select(f => { var l = File.ReadLines(f.FullName).Take(2).ToArray(); return "{\"at\":\"" + f.LastWriteTime.ToString("dd/MM HH:mm") + "\",\"title\":\"" + J(l.Length > 0 ? l[0] : "") + "\",\"sub\":\"" + J(l.Length > 1 ? l[1] : "") + "\"}"; });
        string minds = "{}";
        try { if (File.Exists(BrainFile)) minds = File.ReadAllText(BrainFile); } catch { }
        return "{\"sessions\":[" + string.Join(",", rows.ToArray()) + "],\"brain\":" + (minds.Trim().StartsWith("{") ? minds : "{}") + "}";
    }

    // offline: a recorded PresentMon capture (no system data: only the frame itself and the rhythm can be judged)
    static int PeritoOffline(string csv)
    {
        lock (PerLock) { det = new StutterDetector(); cols = null; frames = 0; session.Clear(); pending.Clear(); lastSt = null; sysRing.Clear(); procRing.Clear(); pmGame = Path.GetFileName(Path.GetDirectoryName(Path.GetFullPath(csv))); }
        foreach (var l in File.ReadLines(csv)) OnFrameLine(l, true);
        List<Stutter> all; lock (PerLock) { ProcessPending(true); all = session.ToList(); }
        Console.WriteLine(string.Format(Inv, "{0}: {1} quadros · mediana {2:N1} ms · {3} travadas", pmGame, frames, det.Median, all.Count));
        if (all.Count > 0) Console.WriteLine("  " + Summary(all, 0));
        foreach (var g in all.GroupBy(x => x.Kind)) Console.WriteLine(string.Format(Inv, "  {0}: {1}", KindLabel(g.Key), g.Count()));
        return 0;
    }

    // live smoke test against any app (omega-ram.exe --perito-live opera 20): the whole path, printed instead of sent to the island
    static int PeritoLive(string app, int secs)
    {
        StartSession(app); if (pmProc == null) { Console.WriteLine("PresentMon não iniciou"); return 1; }
        for (int i = 0; i < secs; i++) { Thread.Sleep(1000); lock (PerLock) ProcessPending(false); }
        try { if (!pmProc.HasExited) pmProc.Kill(); } catch { }
        samplerOn = false; Thread.Sleep(300);
        List<Stutter> all; int sysN, procN, apps; lock (PerLock) { ProcessPending(true); all = session.ToList(); sysN = sysRing.Count; procN = procRing.Count; apps = procRing.Count > 0 ? procRing[procRing.Count - 1].Cpu.Count : 0; }
        Console.WriteLine(string.Format(Inv, "{0}: {1} quadros em {2} s · mediana {3:N1} ms · alinhamento {4:N0} ms · amostras do sistema {5} (15 s) · retratos de processos {6} ({7} apps com CPU) · {8} travadas",
            app, frames, secs, det.Median, clockOffset == double.MaxValue ? 0 : clockOffset, sysN, procN, apps, all.Count));
        foreach (var s in all.Take(5)) Console.WriteLine(string.Format(Inv, "  {0:N0} ms · {1}", s.Ms, s.Text));
        return 0;
    }

    static void PeritoSelfTest(Action<bool, string> ok)
    {
        // detector + periodicity: steady 7 ms frames, a 60 ms hitch every 5.02 s, one stutter "missed"
        var d = new StutterDetector(); var hits = new List<double>(); double t = 0; int fr = 0;
        for (int i = 0; i < 60 * 144; i++) { double ft = (i % 723 == 722 && i / 723 != 4) ? 60 : 7 + (i % 5) * 0.2; t += ft; if (d.Feed(ft) && ++fr > 0) hits.Add(t / 1000); }
        double per = Periodicity(hits), expected = (722 * 7.4 + 60) / 1000; // 722 normal frames (avg 7.4 ms) + the 60 ms hitch
        ok(hits.Count >= 9 && Math.Abs(per - expected) < 0.1, string.Format(Inv, "perito: {0} travadas detectadas, período {1:N2} s (uma faltando não engana)", hits.Count, per));
        ok(Periodicity(new List<double> { 1, 2.7, 6.1, 6.9, 11.8, 13.0, 19.4 }) == 0, "perito: travadas aleatórias não viram 'periódicas'");
        // attribution: baseline 8 s, then one signal spikes inside the stutter's window
        Func<Func<double, SysSample>, List<SysSample>> sysOf = f => Enumerable.Range(0, 100).Select(i => f(i * 100.0)).ToList();
        var calm = sysOf(x => new SysSample { T = x, PageReads = 20, DiskMB = 1, Dpc = 0.5, Isr = 0.3 });
        var disk = sysOf(x => new SysSample { T = x, PageReads = x >= 9300 && x <= 9500 ? 2400 : 20, DiskMB = x >= 9300 ? 90 : 1, Dpc = 0.5, Isr = 0.3 });
        var dpc = sysOf(x => new SysSample { T = x, PageReads = 20, DiskMB = 1, Dpc = x >= 9300 && x <= 9500 ? 9 : 0.5, Isr = 0.3 });
        Func<double, ProcSample> pcalm = x => new ProcSample { T = x, Cpu = new Dictionary<string, double> { { "OneDrive", 2 }, { "game", 80 } }, Faults = new Dictionary<string, double>() };
        var procs = Enumerable.Range(0, 30).Select(i => pcalm(i * 333.0)).ToList();
        var busy = Enumerable.Range(0, 30).Select(i => i * 333.0 >= 9000 && i * 333.0 <= 9700 ? new ProcSample { T = i * 333.0, Cpu = new Dictionary<string, double> { { "OneDrive", 95 }, { "game", 80 } }, Faults = new Dictionary<string, double>() } : pcalm(i * 333.0)).ToList();
        ok(Attribute(9500, 60, 10, 10, "game", disk, procs)[0] == "disco", "perito: pico de leitura de disco no instante = disco");
        ok(Attribute(9500, 60, 10, 10, "game", dpc, procs)[0] == "driver", "perito: pico de DPC no instante = driver");
        ok(Attribute(9500, 60, 10, 10, "game", calm, busy)[0] == "proc:OneDrive", "perito: OneDrive a 95% no instante = OneDrive (o próprio jogo nunca é culpado externo)");
        ok(Attribute(9500, 60, 55, 10, "game", calm, procs)[0] == "jogo-cpu", "perito: sem culpado de fora e CPU do quadro ocupada = o próprio jogo (CPU)");
        ok(Attribute(9500, 60, 10, 10, "game", new List<SysSample>(), new List<ProcSample>())[0] == "espera", "perito: sem dados nem quadro ocupado = sincronização");
        var tot = ProcTotals();
        ok(tot.Count > 30 && tot.ContainsKey("explorer"), "perito: retrato de CPU por processo sem abrir processos (" + tot.Count + " apps)");
    }
}
