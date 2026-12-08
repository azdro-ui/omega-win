// Omega RAM Engine v0.9 — monitor + P1 (pre-compression, also predictive and per idle browser tab) + P2 (memory priority) + P3 (alerts: commit, pagefile,
// VRAM, memory leaks) + per-policy switches in the dashboard (token + Host check) + crash recovery (P2 changes journaled in
// lowered.txt and undone at the next start). Alerts go to the Omega island through %USERPROFILE%\.omega\ram\events.jsonl.
// Measures physical memory, commit, compression and paging every 2 s through PDH (English counter names: locale-proof),
// classifies processes and computes a memory-pressure index with a 60 s forecast.
// Live dashboard: http://127.0.0.1:47820/  (loopback only).
//   omega-ram.exe --watch     background engine (logon task, below-normal priority)
//   omega-ram.exe --once      print one sample
//   omega-ram.exe --selftest
//   omega-ram.exe --policy p1 on|off     enable/disable a policy (policies.txt)
//   omega-ram.exe --restore   put back normal memory priority on everything P2 lowered (run with the engine stopped)
//   omega-ram.exe --policy p6 off|on  continuous gentle compression experiment (Senpai.cs)
//   omega-ram.exe --thaw      Modo Console emergency exit (Console.cs): resume everything P5 froze, services back on
// State: %USERPROFILE%\.omega\ram\  (state.json, history.jsonl, decisions.log, log.txt, apps.txt)
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

static partial class OmegaRam   // + Perito.cs (stutter detective)
{
    static readonly string Home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), @".omega\ram");
    static readonly CultureInfo Inv = CultureInfo.InvariantCulture;
    const int Port = 47820;

    static int Main(string[] args)
    {
        Directory.CreateDirectory(Home);
        string cmd = args.Length > 0 ? args[0] : "--once";
        try
        {
            if (cmd == "--watch") return Watch();
            if (cmd == "--selftest") return SelfTest();
            if (cmd == "--perito" && args.Length > 1) return PeritoOffline(args[1]);
            if (cmd == "--perito-live" && args.Length > 2) return PeritoLive(args[1], int.Parse(args[2]));
            if (cmd == "--thaw") return ThawCommand();
            if (cmd == "--restore") { Console.WriteLine("restaurados: " + RestoreLeftovers(LoweredFile)); return 0; }
            if (cmd == "--policy" && args.Length > 2) { SetPolicy(args[1], args[2] == "on"); Console.WriteLine(args[1] + " = " + (PolicyOn(args[1]) ? "on" : "off")); return 0; }
            dryRun = true; Pdh.Open(); Thread.Sleep(1100); var s = Sample(); Console.WriteLine(StateJson(s)); return 0;
        }
        catch (Exception e) { Log("ERRO " + cmd + ": " + e.Message); Console.WriteLine(e.Message); return 1; }
    }

    static readonly object LogLock = new object();
    static void Log(string line)
    {
        lock (LogLock)
        {
            try
            {
                var f = Path.Combine(Home, "log.txt");
                if (File.Exists(f) && new FileInfo(f).Length > 1 << 20) { File.Copy(f, f + ".1", true); File.Delete(f); }
                File.AppendAllText(f, DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss ") + line + Environment.NewLine);
            }
            catch { }
        }
    }

    // ------------------------------------------------------------------ island events (the widgets' agent forwards each line)
    static void Emit(string level, string title, string sub)
    {
        try
        {
            var f = Path.Combine(Home, "events.jsonl");
            if (File.Exists(f) && new FileInfo(f).Length > 65536) File.Delete(f);
            Func<string, string> j = v => (v ?? "").Replace("\\", "\\\\").Replace("\"", "'");
            File.AppendAllText(f, "{\"type\":\"ram\",\"level\":\"" + j(level) + "\",\"title\":\"" + j(title) + "\",\"sub\":\"" + j(sub) + "\"}\n");
        }
        catch { }
    }

    // ------------------------------------------------------------------ policy switches (policies.txt; P1 defaults on, others off)
    static bool PolicyOn(string p)
    {
        var f = Path.Combine(Home, "policies.txt");
        if (File.Exists(f)) foreach (var l in File.ReadAllLines(f)) if (l.StartsWith(p + "=")) return l.EndsWith("=on");
        return p == "p1" || p == "p2" || p == "p3" || p == "p4" || p == "p5" || p == "p6";
    }
    static void SetPolicy(string p, bool on)
    {
        var f = Path.Combine(Home, "policies.txt");
        var lines = File.Exists(f) ? File.ReadAllLines(f).Where(l => !l.StartsWith(p + "=")).ToList() : new List<string>();
        lines.Add(p + "=" + (on ? "on" : "off")); File.WriteAllLines(f, lines.ToArray()); Log("política " + p + " -> " + (on ? "on" : "off"));
    }

    // ------------------------------------------------------------------ PDH (performance counters, English names)
    static class Pdh
    {
        [DllImport("pdh.dll", CharSet = CharSet.Unicode)] static extern int PdhOpenQuery(string src, IntPtr user, out IntPtr q);
        [DllImport("pdh.dll", CharSet = CharSet.Unicode)] static extern int PdhAddEnglishCounter(IntPtr q, string path, IntPtr user, out IntPtr c);
        [DllImport("pdh.dll")] static extern int PdhCollectQueryData(IntPtr q);
        [StructLayout(LayoutKind.Explicit)] struct FmtValue { [FieldOffset(0)] public uint Status; [FieldOffset(8)] public double Double; }
        [DllImport("pdh.dll")] static extern int PdhGetFormattedCounterValue(IntPtr c, uint fmt, IntPtr type, out FmtValue v);
        static IntPtr q; static readonly Dictionary<string, IntPtr> C = new Dictionary<string, IntPtr>();
        public static readonly string[] Paths = {
            @"\Memory\Available Bytes", @"\Memory\Committed Bytes", @"\Memory\Commit Limit", @"\Memory\Modified Page List Bytes",
            @"\Memory\Standby Cache Core Bytes", @"\Memory\Standby Cache Normal Priority Bytes", @"\Memory\Standby Cache Reserve Bytes",
            @"\Memory\Free & Zero Page List Bytes", @"\Memory\Page Faults/sec", @"\Memory\Page Reads/sec", @"\Memory\Pages Input/sec",
            @"\Memory\Pages Output/sec", @"\Memory\Transition Faults/sec", @"\Memory\Cache Bytes", @"\Memory\Pool Nonpaged Bytes",
            @"\Process(Memory Compression)\Working Set", @"\Processor(_Total)\% Processor Time", @"\Paging File(_Total)\% Usage" };
        public static void Open()
        {
            if (q != IntPtr.Zero) return;
            int rc = PdhOpenQuery(null, IntPtr.Zero, out q); if (rc != 0) throw new Exception("PdhOpenQuery " + rc);
            foreach (var p in Paths) { IntPtr c; if (PdhAddEnglishCounter(q, p, IntPtr.Zero, out c) == 0) C[p] = c; }
            PdhCollectQueryData(q);
        }
        public static void Collect() { PdhCollectQueryData(q); }
        public static double Get(string p) { IntPtr c; FmtValue v; return C.TryGetValue(p, out c) && PdhGetFormattedCounterValue(c, 0x200, IntPtr.Zero, out v) == 0 ? v.Double : double.NaN; } // PDH_FMT_DOUBLE
    }

    // ------------------------------------------------------------------ process classification (no handle opened on any process)
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [StructLayout(LayoutKind.Sequential)] struct UNICODE_STRING { public ushort Length, MaximumLength; public IntPtr Buffer; }
    [StructLayout(LayoutKind.Sequential)] struct SYSTEM_PROCESS_ID_INFORMATION { public IntPtr ProcessId; public UNICODE_STRING ImageName; }
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int cls, ref SYSTEM_PROCESS_ID_INFORMATION info, int len, out int ret);
    static readonly Dictionary<int, string> PathCache = new Dictionary<int, string>();
    static string ImagePath(int pid)
    {
        string p; if (PathCache.TryGetValue(pid, out p)) return p;
        var buf = Marshal.AllocHGlobal(2048);
        try
        {
            var info = new SYSTEM_PROCESS_ID_INFORMATION { ProcessId = (IntPtr)pid }; info.ImageName.MaximumLength = 2048; info.ImageName.Buffer = buf; int ret;
            p = NtQuerySystemInformation(0x58, ref info, Marshal.SizeOf(info), out ret) == 0 && info.ImageName.Length > 0 ? Marshal.PtrToStringUni(buf, info.ImageName.Length / 2).ToLowerInvariant() : "";
        }
        finally { Marshal.FreeHGlobal(buf); }
        PathCache[pid] = p; return p;
    }
    static readonly string[] GameDirs = { @"\steamapps\common\", @"\epic games\", @"\riot games\", @"\xboxgames\", @"\gog galaxy\games\", @"\ubisoft game launcher\games\", @"\ea games\", @"\games\" };
    static readonly string[] LauncherDirs = { @"\riot client\", @"\epic games\launcher\", @"\epic online services\", @"\wallpaper_engine\", @"\battle.net\", @"\minecraft launcher\" };
    static readonly string[] Heavy = { "adobe premiere pro", "photoshop", "illustrator", "afterfx", "adobe media encoder", "resolve", "blender", "unity", "unrealeditor", "lightroom" };
    static readonly string[] Browsers = { "opera", "opera_gx", "chrome", "msedge", "firefox", "brave", "vivaldi" };
    static readonly string[] Comms = { "discord", "ms-teams", "teams", "whatsapp", "telegram", "slack", "zoom", "spotify" };
    static readonly string[] Dev = { "code", "devenv", "node", "idea64", "rider64", "python", "java", "docker desktop", "wsl", "vmmem", "vmmemwsl", "claude", "codex" };
    // anti-cheat / protected: never acted on, whatever happens
    static readonly string[] Untouchable = { "vgc", "vgk", "vgtray", "easyanticheat", "beservice", "battleye", "faceit", "csrss", "lsass", "smss", "wininit", "services", "system", "registry", "memory compression", "idle",
        "msmpeng", "nissrv", "mpdefendercoreservice", "securityhealthservice" };   // Defender lives outside system32
    static string Classify(string name, string path)
    {
        var n = name.ToLowerInvariant();
        if (Untouchable.Contains(n) || path == "" || path.Contains(@"\windows\system32\") || path.Contains(@"\windows\syswow64\")) return "sistema";
        if (path != "" && GameDirs.Any(g => path.Contains(g)) && !LauncherDirs.Any(l => path.Contains(l))) return "jogo";
        if (Heavy.Any(h => n == h || n.StartsWith(h + " "))) return "pesado";
        if (Browsers.Contains(n)) return "navegador";
        if (Comms.Contains(n)) return "comunicacao";
        if (Dev.Contains(n)) return "dev";
        return "app";
    }

    // per-app learning: last time it was in front + peak private bytes ever seen (apps.txt, survives restarts)
    class AppInfo { public DateTime LastFront = DateTime.MinValue; public long PeakPrivate; }
    static readonly Dictionary<string, AppInfo> Apps = new Dictionary<string, AppInfo>(StringComparer.OrdinalIgnoreCase);
    static void LoadApps()
    {
        var f = Path.Combine(Home, "apps.txt"); if (!File.Exists(f)) return;
        foreach (var l in File.ReadAllLines(f)) { var a = l.Split('|'); if (a.Length < 3) continue; var i = new AppInfo(); DateTime d; long pk; if (DateTime.TryParse(a[1], Inv, DateTimeStyles.None, out d)) i.LastFront = d; if (long.TryParse(a[2], out pk)) i.PeakPrivate = pk; Apps[a[0]] = i; }
    }
    static void SaveApps() { try { File.WriteAllLines(Path.Combine(Home, "apps.txt"), Apps.Select(kv => kv.Key + "|" + kv.Value.LastFront.ToString("s", Inv) + "|" + kv.Value.PeakPrivate).ToArray()); } catch { } }

    // ------------------------------------------------------------------ a sample
    class Group { public string Name, Kind; public int Count; public long Private, WorkingSet; public bool Front; public double IdleMin; public List<int> Pids = new List<int>(); }
    class S
    {
        public DateTime At; public double Total, Avail, Free, Standby, Modified, Committed, CommitLimit, Compressed, Cache, NonPaged;
        public double StoreLogical, StoreBytes, StoreResident;   // Store.cs: the store's own numbers, not the trimmed working sets
        public double Faults, HardReads, PagesIn, PagesOut, Transition, Cpu, PagefilePct; public int Pressure; public double ForecastAvail;
        public string Front = "", FrontKind = ""; public List<Group> Groups = new List<Group>(); public List<string> Advice = new List<string>();
    }
    [StructLayout(LayoutKind.Sequential)] struct MEMSTAT { public uint len, load; public ulong tot, avail, totPf, availPf, totV, availV, ext; }
    [DllImport("kernel32.dll")] static extern bool GlobalMemoryStatusEx(ref MEMSTAT m);
    static List<Group> lastGroups = new List<Group>(); static DateTime groupsAt = DateTime.MinValue;
    static readonly Queue<KeyValuePair<DateTime, double>> availHist = new Queue<KeyValuePair<DateTime, double>>();

    static S Sample()
    {
        Pdh.Collect();
        var m = new MEMSTAT { len = 64 }; GlobalMemoryStatusEx(ref m);
        var s = new S { At = DateTime.Now, Total = m.tot };
        s.Avail = Pdh.Get(@"\Memory\Available Bytes"); s.Committed = Pdh.Get(@"\Memory\Committed Bytes"); s.CommitLimit = Pdh.Get(@"\Memory\Commit Limit");
        s.Modified = Pdh.Get(@"\Memory\Modified Page List Bytes"); s.Free = Pdh.Get(@"\Memory\Free & Zero Page List Bytes");
        s.Standby = Pdh.Get(@"\Memory\Standby Cache Core Bytes") + Pdh.Get(@"\Memory\Standby Cache Normal Priority Bytes") + Pdh.Get(@"\Memory\Standby Cache Reserve Bytes");
        s.Faults = Pdh.Get(@"\Memory\Page Faults/sec"); s.HardReads = Pdh.Get(@"\Memory\Page Reads/sec"); s.PagesIn = Pdh.Get(@"\Memory\Pages Input/sec");
        s.PagesOut = Pdh.Get(@"\Memory\Pages Output/sec"); s.Transition = Pdh.Get(@"\Memory\Transition Faults/sec"); s.Cache = Pdh.Get(@"\Memory\Cache Bytes");
        s.NonPaged = Pdh.Get(@"\Memory\Pool Nonpaged Bytes"); s.Compressed = Pdh.Get(@"\Process(Memory Compression)\Working Set");
        s.Cpu = Pdh.Get(@"\Processor(_Total)\% Processor Time"); s.PagefilePct = Pdh.Get(@"\Paging File(_Total)\% Usage");

        // foreground app
        uint fpid; GetWindowThreadProcessId(GetForegroundWindow(), out fpid);
        // process groups every 10 s — every 30 s while a game is in front (one system snapshot: names + memory, no handles)
        bool inGame = lastGroups.Any(x => x.Front && x.Kind == "jogo");
        if ((s.At - groupsAt).TotalSeconds >= (inGame ? 30 : 10))
        {
            groupsAt = s.At;
            var procs = Process.GetProcesses(); var g = new Dictionary<string, Group>(StringComparer.OrdinalIgnoreCase); var alive = new HashSet<int>();
            foreach (var p in procs)
            {
                try
                {
                    alive.Add(p.Id); var name = p.ProcessName; Group gr;
                    if (!g.TryGetValue(name, out gr)) { gr = new Group { Name = name, Kind = Classify(name, ImagePath(p.Id)) }; g[name] = gr; }
                    gr.Count++; gr.Pids.Add(p.Id); gr.Private += p.PrivateMemorySize64; gr.WorkingSet += p.WorkingSet64; if (p.Id == fpid) gr.Front = true;
                }
                catch { }
                finally { p.Dispose(); }
            }
            foreach (var k in PathCache.Keys.Where(k => !alive.Contains(k)).ToList()) PathCache.Remove(k);
            foreach (var gr in g.Values)
            {
                AppInfo ai; if (!Apps.TryGetValue(gr.Name, out ai)) { ai = new AppInfo(); Apps[gr.Name] = ai; }
                if (gr.Front) ai.LastFront = s.At; if (gr.Private > ai.PeakPrivate) ai.PeakPrivate = gr.Private;
                gr.IdleMin = ai.LastFront == DateTime.MinValue ? 9999 : (s.At - ai.LastFront).TotalMinutes;
            }
            lastGroups = g.Values.OrderByDescending(x => x.Private).ToList();
        }
        s.Groups = lastGroups;
        var front = lastGroups.FirstOrDefault(x => x.Front); if (front != null) { s.Front = front.Name; s.FrontKind = front.Kind; }

        s.Pressure = PressureIndex(s.Avail, s.Total, s.Committed / s.CommitLimit, s.HardReads);
        // 60 s forecast of available memory: least-squares slope over the last 60 s
        availHist.Enqueue(new KeyValuePair<DateTime, double>(s.At, s.Avail)); while (availHist.Count > 30) availHist.Dequeue();
        s.ForecastAvail = Forecast(availHist, 60);
        Advise(s);
        try { ReadStore(s); } catch { }
        // --selftest and --once only look: before 2026-12-04 a build could trim, freeze or pause services through this path
        if (dryRun) return s;
        policyRuns++;
        try { EffectTick(s); } catch (Exception e) { Log("efeito: " + e.Message); }
        try { PolicyP1(s); } catch (Exception e) { Log("P1: " + e.Message); }
        if (s.At == groupsAt) try { PolicyP2(s); } catch (Exception e) { Log("P2: " + e.Message); }   // with each 10 s process snapshot
        try { Guards(s); } catch (Exception e) { Log("guardas: " + e.Message); }
        try { PeritoTick(s); } catch (Exception e) { Log("perito: " + e.Message); }
        try { ConsoleTick(s); } catch (Exception e) { Log("P5: " + e.Message); }   // before P4: thaw first, then rehydrate
        if (s.At == groupsAt) try { SenpaiTick(s); } catch (Exception e) { Log("P6: " + e.Message); }   // self-limited to once a minute
        if (s.At == groupsAt) try { P4Tick(s); } catch (Exception e) { Log("P4: " + e.Message); }
        if (s.At == groupsAt) try { LeakWatch(s); } catch (Exception e) { Log("vazamentos: " + e.Message); }
        if (s.At == groupsAt && s.FrontKind != "jogo") try { TrackTabs(s); } catch (Exception e) { Log("abas: " + e.Message); } // opens a handle per browser process: never mid-game
        if ((s.At - lastPfCheck).TotalMinutes >= 60) try { CheckPagefile(s); } catch (Exception e) { lastPfCheck = s.At; Log("pagefile: " + e.Message); }
        return s;
    }
    static double Clamp(double v) { return v < 0 ? 0 : v > 1 ? 1 : v; }
    static double Forecast(IEnumerable<KeyValuePair<DateTime, double>> h, double ahead)
    {
        var pts = h.ToList(); if (pts.Count < 5) return pts.Count > 0 ? pts[pts.Count - 1].Value : 0;
        var t0 = pts[0].Key; double n = pts.Count, sx = 0, sy = 0, sxx = 0, sxy = 0;
        foreach (var p in pts) { double x = (p.Key - t0).TotalSeconds; sx += x; sy += p.Value; sxx += x * x; sxy += x * p.Value; }
        double slope = (n * sxy - sx * sy) / Math.Max(1e-9, n * sxx - sx * sx), lastX = (pts[pts.Count - 1].Key - t0).TotalSeconds;
        return Math.Max(0, pts[pts.Count - 1].Value + slope * ahead);
    }

    // ------------------------------------------------------------------ advisory policies (v0.1 records, does not act)
    // P1 pre-compress: idle background apps (browser / comms / generic app, not in front for 10+ min) hold memory that the
    //    Windows compression store could hold at ~1/3 of the size; worth doing BEFORE a game/heavy app needs it.
    // P2 memory priority: with a game or heavy app in front, background apps' cached pages should be repurposed first.
    // P3 commit guard: commit close to the limit = risk of "out of memory" (pagefile is system-managed; only warn).
    static readonly string[] Trimmable = { "navegador", "comunicacao", "app" };
    static void Advise(S s)
    {
        bool heavyFront = s.FrontKind == "jogo" || s.FrontKind == "pesado";
        var idle = s.Groups.Where(g => Trimmable.Contains(g.Kind) && !g.Front && g.IdleMin >= 10 && g.WorkingSet > 200L << 20).ToList();
        long idleWs = idle.Sum(g => g.WorkingSet);
        if ((s.Pressure >= 55 || s.ForecastAvail < 1.5e9 || heavyFront) && idleWs > 300L << 20)
            s.Advice.Add(string.Format(Inv, "P1 comprimiria {0:N0} MB ociosos de {1}{2}", idleWs >> 20, string.Join(", ", idle.Take(4).Select(g => g.Name + " (" + (g.WorkingSet >> 20) + " MB, " + (g.IdleMin > 9000 ? "nunca em foco" : (int)g.IdleMin + " min sem foco") + ")").ToArray()), heavyFront ? " — " + s.Front + " em foco" : ""));
        if (heavyFront)
        {
            var bg = s.Groups.Where(g => Trimmable.Contains(g.Kind) && !g.Front && g.Private > 100L << 20).Select(g => g.Name).Take(6).ToArray();
            if (bg.Length > 0) s.Advice.Add("P2 baixaria a prioridade de memória de " + string.Join(", ", bg) + " enquanto " + s.Front + " roda");
        }
        if (s.Committed / s.CommitLimit > 0.90) s.Advice.Add(string.Format(Inv, "P3 commit em {0:N0}% do limite: salvar trabalhos (o Windows vai crescer o pagefile)", 100 * s.Committed / s.CommitLimit));
    }

    // ------------------------------------------------------------------ P1 active: pre-compress long-idle background apps
    // Lab (ram\lab\run-p1-ab.ps1, 2 rounds): loading 4 GB with a 3 GB idle app present -> max stall 1440/300 ms and 12 stalls
    // > 50 ms reactive, vs 31/4.8 ms and 0 with the idle app pre-compressed; cost: that app takes 2-3 s to wake up.
    // So: only apps idle 15+ min, only when a game/heavy app takes the foreground or a shortage is forecast, never voice/music
    // (Discord, Spotify), dev tools, Omega's own widgets (WebView2), system or anti-cheat; once per app per 30 min.
    [DllImport("psapi.dll")] static extern bool EmptyWorkingSet(IntPtr h);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    static readonly string[] NeverTrim = { "discord", "spotify", "msedgewebview2", "zebar", "omega-dock", "omega-battery", "omega-gpu", "omega-ram", "explorer", "audiodg", "windhawk",
        "riot client", "riotclientservices", "riotclientcrashhandler", "riotclientux", "riotclientuxrender" };   // Vanguard's ecosystem: hands off
    static readonly Dictionary<string, DateTime> lastTrim = new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);
    static string lastFrontKind = ""; static DateTime lastPressureTrim = DateTime.MinValue;
    static readonly List<string> actions = new List<string>();
    // Predictive trigger: a game/heavy app that JUST appeared and, by what the engine learned (its peak private memory), will
    // need more than is available now. Fires while it is still loading, before it reaches the foreground.
    static readonly HashSet<string> seenNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase); static bool seenInit;
    static string PredictLaunch(IEnumerable<Group> groups, HashSet<string> seen, double avail)
    {
        foreach (var g in groups)
        {
            if (seen.Contains(g.Name) || (g.Kind != "jogo" && g.Kind != "pesado")) continue;
            AppInfo ai; if (Apps.TryGetValue(g.Name, out ai) && ai.PeakPrivate > avail - 1e9 && ai.PeakPrivate > 1.5e9)
                return string.Format(Inv, "{0} abrindo; costuma usar {1:N1} GB e há {2:N1} GB livres", g.Name, ai.PeakPrivate / 1073741824.0, avail / 1073741824.0);
        }
        return null;
    }
    // P1 per tab: Chromium keeps idle tabs fully resident (measured: an Opera tab with 16 ms of CPU in 30 s held 2.7 GB in RAM)
    // and P1 skipped the browser while it was in front. Trimming that one tab: 2.58 GB out of RAM, compressed store +0.73 GB
    // (~3.5:1), available 4.96 -> 6.3-7.0 GB, tab untouched and still open. So browser processes are tracked one by one
    // (CPU every 60 s, PID + start time) and the idle ones (< 300 ms CPU per minute for 10+ min) join P1's targets.
    // But that same tab pulled its 2.7 GB back within ~3 min (the page's JS garbage collector walks the whole heap while the
    // CPU still looks idle), so each trimmed tab is watched: if over half comes back within 10 min it is a "rebounder" and
    // is never trimmed again while it lives — compressing it would only burn CPU, possibly mid-game.
    class TabCpu { public string Name; public long Start, Ws, TrimmedWs; public double Cpu; public DateTime LastAt, ActiveAt, TrimmedAt; public bool Rebound; }
    static bool Rebounded(long trimmedWs, long wsNow, double minSince) { return minSince <= 10 && wsNow > trimmedWs / 2; }
    static readonly Dictionary<int, TabCpu> tabs = new Dictionary<int, TabCpu>();
    static readonly Dictionary<int, DateTime> lastTabTrim = new Dictionary<int, DateTime>();
    static DateTime tabsAt = DateTime.MinValue;
    // minutes without real CPU activity; a new or reused PID starts as active
    static double TabIdleMin(Dictionary<int, TabCpu> d, int pid, long start, double cpuMs, DateTime now)
    {
        TabCpu t;
        if (!d.TryGetValue(pid, out t) || t.Start != start) { d[pid] = new TabCpu { Start = start, Cpu = cpuMs, LastAt = now, ActiveAt = now }; return 0; }
        double min = Math.Max((now - t.LastAt).TotalMinutes, 1e-3);
        if ((cpuMs - t.Cpu) / min > 300) t.ActiveAt = now;
        t.Cpu = cpuMs; t.LastAt = now;
        return (now - t.ActiveAt).TotalMinutes;
    }
    static void TrackTabs(S s)
    {
        if ((s.At - tabsAt).TotalSeconds < 60) return; tabsAt = s.At;
        var alive = new HashSet<int>();
        foreach (var g in s.Groups.Where(g => g.Kind == "navegador" && !NeverTrim.Contains(g.Name.ToLowerInvariant())))
            foreach (var pr in Process.GetProcessesByName(g.Name))
                try
                {
                    TabIdleMin(tabs, pr.Id, pr.StartTime.Ticks, pr.TotalProcessorTime.TotalMilliseconds, s.At);
                    var t = tabs[pr.Id]; t.Name = g.Name; t.Ws = pr.WorkingSet64; alive.Add(pr.Id);
                    if (t.TrimmedWs > 0)
                    {
                        double since = (s.At - t.TrimmedAt).TotalMinutes;
                        if (Rebounded(t.TrimmedWs, t.Ws, since))
                        {
                            t.Rebound = true; t.TrimmedWs = 0;
                            Act(s, string.Format(Inv, "P1 aprendeu: um processo de {0} recarregou {1:N0} MB em {2:N0} min após ser comprimido — não será mais comprimido", g.Name, t.Ws >> 20, Math.Ceiling(since)));
                        }
                        else if (since > 10) t.TrimmedWs = 0;   // stayed compressed: a good target
                    }
                }
                catch { }
                finally { pr.Dispose(); }
        foreach (var pid in tabs.Keys.Where(p => !alive.Contains(p)).ToList()) { tabs.Remove(pid); lastTabTrim.Remove(pid); }
    }
    // pressure index 0-100: physical use beyond 70 %, commit beyond 60 % of limit, hard faults (disk reads) per second.
    // Never below the physical term alone: the weighted mix capped full RAM at ~55 (0.96 GB free showed as "moderada" and
    // P1's shortage trigger, pressure >= 55, fired only at the very edge in the end-to-end test).
    static int PressureIndex(double avail, double total, double commit, double hardReads)
    {
        double pUse = Clamp((1 - avail / total - 0.70) / 0.25), pCommit = Clamp((commit - 0.60) / 0.35), pHard = Clamp(hardReads / 300.0);
        return (int)Math.Round(100 * Clamp(Math.Max(pUse, 0.55 * pUse + 0.20 * pCommit + 0.25 * pHard)));
    }
    static void PolicyP1(S s)
    {
        if (!PolicyOn("p1")) return;
        string predicted = null;
        if (s.At == groupsAt)
        {
            if (seenInit) predicted = PredictLaunch(s.Groups, seenNames, s.Avail);
            seenNames.Clear(); foreach (var g in s.Groups) seenNames.Add(g.Name); seenInit = true;
        }
        bool heavyNow = s.FrontKind == "jogo" || s.FrontKind == "pesado";
        if (brainForce) { brainForce = false; predicted = predicted ?? "cérebro: jogo sensível a paginação abrindo"; }
        bool heavyArrived = (heavyNow && lastFrontKind != s.FrontKind) || predicted != null; lastFrontKind = s.FrontKind;
        bool shortage = s.ForecastAvail < 1.2e9 && s.Pressure >= 55 && (s.At - lastPressureTrim).TotalMinutes >= 10;
        if (!heavyArrived && !shortage) return;
        if (shortage) lastPressureTrim = s.At;
        var targets = s.Groups.Where(g => Trimmable.Contains(g.Kind) && !g.Front && g.IdleMin >= 15 && g.WorkingSet > 200L << 20
            && !NeverTrim.Contains(g.Name.ToLowerInvariant()) && !(lastTrim.ContainsKey(g.Name) && (s.At - lastTrim[g.Name]).TotalMinutes < 30)).ToList();
        foreach (var g in targets)
        {
            long before = g.WorkingSet; int ok = 0, n = 0;
            foreach (var pr in Process.GetProcessesByName(g.Name))
            {
                try { n++; try { SnapBeforeTrim(pr.Id, pr.StartTime.Ticks, g.Name); } catch { } // P4: what was resident, to bring back after the game
                      var h = OpenProcess(0x1000 | 0x0100, false, pr.Id); if (h != IntPtr.Zero) { if (EmptyWorkingSet(h)) ok++; CloseHandle(h); } }   // QUERY_LIMITED_INFORMATION | SET_QUOTA
                catch { }
                finally { pr.Dispose(); }
            }
            lastTrim[g.Name] = s.At;
            var msg = string.Format(Inv, "P1 comprimiu {0} ({1:N0} MB em RAM, {2} min sem foco, {3}/{4} processos) — gatilho: {5}", g.Name, before >> 20, (int)Math.Min(g.IdleMin, 9999), ok, n, predicted ?? (heavyArrived ? s.Front + " em foco" : "falta de memória prevista"));
            Log(msg); File.AppendAllText(Path.Combine(Home, "decisions.log"), s.At.ToString("yyyy-MM-dd HH:mm:ss ") + "[ação] " + msg + Environment.NewLine);
            lock (actions) { actions.Insert(0, s.At.ToString("HH:mm ") + msg); while (actions.Count > 8) actions.RemoveAt(actions.Count - 1); }
        }
        var whole = new HashSet<string>(targets.Select(g => g.Name), StringComparer.OrdinalIgnoreCase);
        var tabT = tabs.Where(kv => kv.Value.Name != null && !kv.Value.Rebound && !whole.Contains(kv.Value.Name) && kv.Value.Ws > 150L << 20 && (s.At - kv.Value.ActiveAt).TotalMinutes >= 10
            && !(lastTabTrim.ContainsKey(kv.Key) && (s.At - lastTabTrim[kv.Key]).TotalMinutes < 30)).ToList();
        int tabOk = 0; long tabWs = 0;
        foreach (var kv in tabT)
        {
            lastTabTrim[kv.Key] = s.At;
            try { SnapBeforeTrim(kv.Key, kv.Value.Start, kv.Value.Name); } catch { }
            var h = OpenProcess(0x1000 | 0x0100, false, kv.Key);
            if (h != IntPtr.Zero) { if (EmptyWorkingSet(h)) { tabOk++; tabWs += kv.Value.Ws; kv.Value.TrimmedWs = kv.Value.Ws; kv.Value.TrimmedAt = s.At; } CloseHandle(h); }
        }
        if (tabOk > 0) Act(s, string.Format(Inv, "P1 comprimiu {0} abas/processos ociosos de {1} ({2:N0} MB em RAM, sem CPU há 10+ min; continuam abertos) — gatilho: {3}",
            tabOk, string.Join(", ", tabT.Select(kv => kv.Value.Name).Distinct().ToArray()), tabWs >> 20, predicted ?? (heavyArrived ? s.Front + " em foco" : "falta de memória prevista")));
        if (targets.Count > 0 || tabOk > 0) { groupsAt = DateTime.MinValue; NoteEffect("P1", s); }   // refresh the snapshot next sample to show the effect
    }

    // ------------------------------------------------------------------ P2 active: background apps at LOW memory priority while a
    // game/heavy app is in front. Cached pages carry the priority of the process that brought them in, and Windows repurposes
    // low-priority pages first. Lab (ram\lab\run-p2-ab.ps1, 2 rounds, background reading 9 GB): the "game" re-reading its
    // 1.5 GB took 3.15 s with 384k pages from disk at normal priority vs 0.19 s and 0-13 pages at low. Restored to normal
    // as soon as the heavy app leaves the foreground. Same exclusions as P1.
    [StructLayout(LayoutKind.Sequential)] struct MEMORY_PRIORITY_INFORMATION { public uint MemoryPriority; }
    [DllImport("kernel32.dll")] static extern bool SetProcessInformation(IntPtr h, int cls, ref MEMORY_PRIORITY_INFORMATION info, int size);
    static readonly Dictionary<int, long> lowered = new Dictionary<int, long>();
    static readonly string LoweredFile = Path.Combine(Home, "lowered.txt");
    static void SaveLowered()
    {
        try { if (lowered.Count == 0) File.Delete(LoweredFile); else File.WriteAllLines(LoweredFile, lowered.Select(kv => kv.Key + "|" + kv.Value).ToArray()); }
        catch (Exception e) { Log("lowered.txt: " + e.Message); }
    }
    // After a crash/kill/update the engine forgets what it lowered; the journal lets the next start put it back.
    static int RestoreLeftovers(string file)
    {
        if (!File.Exists(file)) return 0;
        int n = 0;
        foreach (var l in File.ReadAllLines(file))
        {
            var a = l.Split('|'); int pid; long ticks;
            if (a.Length != 2 || !int.TryParse(a[0], out pid) || !long.TryParse(a[1], out ticks)) continue;
            try { using (var p = Process.GetProcessById(pid)) if (p.StartTime.Ticks == ticks && SetMemPriority(pid, 5)) n++; }
            catch { }   // exited: nothing to restore
        }
        File.Delete(file);
        return n;
    }
    [DllImport("kernel32.dll")] static extern bool GetProcessInformation(IntPtr h, int cls, out MEMORY_PRIORITY_INFORMATION info, int size);
    static uint GetMemPriority(int pid)
    {
        var h = OpenProcess(0x1000, false, pid); if (h == IntPtr.Zero) return 0;   // PROCESS_QUERY_LIMITED_INFORMATION
        try { MEMORY_PRIORITY_INFORMATION mp; return GetProcessInformation(h, 0, out mp, 4) ? mp.MemoryPriority : 0; }
        finally { CloseHandle(h); }
    }
    [DllImport("kernel32.dll")] static extern bool GetProcessTimes(IntPtr h, out long creation, out long exit, out long kernel, out long user);
    // = Process.StartTime.Ticks (local), without building a Process object
    static long StartTicks(int pid)
    {
        IntPtr h = OpenProcess(0x1000, false, pid); if (h == IntPtr.Zero) return 0; // QUERY_LIMITED_INFORMATION
        try { long c, e, k, u; return GetProcessTimes(h, out c, out e, out k, out u) ? DateTime.FromFileTime(c).Ticks : 0; } finally { CloseHandle(h); }
    }
    static bool SetMemPriority(int pid, uint prio)
    {
        var h = OpenProcess(0x0200, false, pid); if (h == IntPtr.Zero) return false;   // PROCESS_SET_INFORMATION
        try { var mp = new MEMORY_PRIORITY_INFORMATION { MemoryPriority = prio }; return SetProcessInformation(h, 0, ref mp, 4); }   // ProcessMemoryPriority
        finally { CloseHandle(h); }
    }
    static void Act(S s, string msg)
    {
        Log(msg); File.AppendAllText(Path.Combine(Home, "decisions.log"), s.At.ToString("yyyy-MM-dd HH:mm:ss ") + "[ação] " + msg + Environment.NewLine);
        lock (actions) { actions.Insert(0, s.At.ToString("HH:mm ") + msg); while (actions.Count > 8) actions.RemoveAt(actions.Count - 1); }
    }
    // First Valorant match: alt-tab / match loading made P2 restore ~63 processes and lower them again 10 s later, 3 times in
    // 35 min. Now it waits 60 s out of focus before restoring, unless the game closed or P2 was switched off.
    static string heavyName = ""; static DateTime heavyLeftAt = DateTime.MinValue;
    static bool P2ShouldRestore(bool p2On, bool heavyFront, bool heavyAlive, double secsSinceLeft)
    {
        return !p2On || (!heavyFront && (!heavyAlive || secsSinceLeft >= 60));
    }
    static void PolicyP2(S s)
    {
        bool p2On = PolicyOn("p2"), heavyFront = s.FrontKind == "jogo" || s.FrontKind == "pesado";
        bool heavyNow = p2On && heavyFront;
        if (heavyFront) { heavyName = s.Front; heavyLeftAt = DateTime.MinValue; }
        if (!heavyNow)
        {
            if (lowered.Count == 0) return;
            if (heavyLeftAt == DateTime.MinValue) heavyLeftAt = s.At;
            if (!P2ShouldRestore(p2On, heavyFront, s.Groups.Any(g => g.Name == heavyName), (s.At - heavyLeftAt).TotalSeconds)) return;
            int back = 0; foreach (var pid in lowered.Keys) if (SetMemPriority(pid, 5)) back++;   // MEMORY_PRIORITY_NORMAL
            lowered.Clear(); SaveLowered(); Act(s, "P2 restaurou a prioridade normal de memória de " + back + " processos");
            return;
        }
        var names = new List<string>(); int n = 0; bool first = lowered.Count == 0;
        foreach (var g in s.Groups.Where(g => Trimmable.Contains(g.Kind) && !g.Front && !NeverTrim.Contains(g.Name.ToLowerInvariant())))
            // PIDs from the snapshot: one enumeration for everyone (a GetProcessesByName per app = ~30 full enumerations every
            // snapshot, the 33-53 %-of-a-core spikes the stutter detective pinned on this engine in Valorant, 2026-12-01)
            foreach (var pid in g.Pids)
            {
                if (lowered.ContainsKey(pid)) continue; // already low: no system call at all
                long ticks = StartTicks(pid);
                if (ticks != 0 && SetMemPriority(pid, 2)) { lowered[pid] = ticks; n++; if (!names.Contains(g.Name)) names.Add(g.Name); } // MEMORY_PRIORITY_LOW
            }
        if (n > 0) SaveLowered();
        if (n > 0 && first) Act(s, "P2 baixou a prioridade de memória de " + n + " processos (" + string.Join(", ", names.Take(5).ToArray()) + ") — " + s.Front + " em foco");
    }

    // ------------------------------------------------------------------ P3 commit guard + VRAM spill (alerts only, never act)
    static DateTime lastCommitAlert = DateTime.MinValue, lastSpillAlert = DateTime.MinValue;
    static void Guards(S s)
    {
        double c = s.Committed / s.CommitLimit;
        if (PolicyOn("p3") && c >= 0.90 && (s.At - lastCommitAlert).TotalMinutes >= 15)
        {
            lastCommitAlert = s.At;
            Emit(c >= 0.97 ? "error" : "warn", "Memória comprometida em " + (int)(100 * c) + "%", string.Format(Inv, "{0:N1} de {1:N1} GB · salve seu trabalho (risco de 'memória insuficiente')", s.Committed / 1073741824.0, s.CommitLimit / 1073741824.0));
            Act(s, "P3 alertou: commit em " + (int)(100 * c) + "% do limite");
        }
        // VRAM spill: with a game in front, GPU allocations living in system RAM ("shared") mean the 8 GB card overflowed
        if (PolicyOn("p3") && s.FrontKind == "jogo" && s.At == groupsAt && (s.At - lastSpillAlert).TotalMinutes >= 20)
        {
            double shared = GameSharedGpuBytes(s.Front);
            if (shared > 600e6)
            {
                lastSpillAlert = s.At;
                Emit("warn", "VRAM transbordou em " + s.Front, string.Format(Inv, "{0:N0} MB de texturas na RAM do sistema · baixe texturas/resolução", shared / 1048576));
                Act(s, string.Format(Inv, "alerta: {0} usando {1:N0} MB de memória compartilhada da GPU", s.Front, shared / 1048576));
            }
        }
    }
    // Pagefile guard (hourly, alert only — never changes the pagefile). Measured here: system-managed on NVMe, 25 GB allocated,
    // 3.8 GB peak, commit limit 41 GB: already the right setup, so the engine only watches for the cases that break it.
    static string pfInfo = "", pfWarn = ""; static DateTime lastPfCheck = DateTime.MinValue, lastPfAlert = DateTime.MinValue;
    static string PagefileVerdict(bool exists, bool auto, long allocMB, long peakMB, double volFreeGB)
    {
        if (!exists) return "pagefile desligado: o limite de commit fica igual à RAM e apps pesados fecham com 'memória insuficiente' · reative em Memória virtual > gerenciado pelo sistema";
        if (auto && volFreeGB < 10) return string.Format(Inv, "só {0:N0} GB livres no disco do pagefile: o Windows não consegue aumentá-lo sob pressão · libere espaço", volFreeGB);
        if (!auto && allocMB > 0 && peakMB > 0.8 * allocMB) return string.Format(Inv, "pagefile de tamanho fixo ({0:N0} MB) já chegou a {1:N0} MB de uso · prefira 'gerenciado pelo sistema'", allocMB, peakMB);
        return null;
    }
    static void CheckPagefile(S s)
    {
        lastPfCheck = s.At;
        bool auto = true, exists = false; long alloc = 0, peak = 0; double free = 999; string name = "";
        using (var q = new System.Management.ManagementObjectSearcher("SELECT AutomaticManagedPagefile FROM Win32_ComputerSystem"))
            foreach (System.Management.ManagementObject o in q.Get()) using (o) auto = (bool)o["AutomaticManagedPagefile"];
        using (var q = new System.Management.ManagementObjectSearcher("SELECT Name, AllocatedBaseSize, PeakUsage FROM Win32_PageFileUsage"))
            foreach (System.Management.ManagementObject o in q.Get())
                using (o) { exists = true; name = (string)o["Name"]; alloc += Convert.ToInt64(o["AllocatedBaseSize"]); peak += Convert.ToInt64(o["PeakUsage"]); }
        // shortcut: with several pagefiles only the last one's volume is checked; fine for one pagefile, revisit if you split it
        if (exists) try { free = new DriveInfo(name.Substring(0, 1)).AvailableFreeSpace / 1073741824.0; } catch { }
        pfInfo = exists ? string.Format(Inv, "{0} · {1} · {2:N1} GB alocados · pico de uso {3:N1} GB · {4:N0} GB livres no disco", name, auto ? "gerenciado pelo sistema" : "tamanho fixo", alloc / 1024.0, peak / 1024.0, free) : "desligado";
        pfWarn = PagefileVerdict(exists, auto, alloc, peak, free) ?? "";
        if (pfWarn != "" && PolicyOn("p3") && (s.At - lastPfAlert).TotalHours >= 6)
        {
            lastPfAlert = s.At; Emit("warn", "Pagefile precisa de atenção", pfWarn); Act(s, "P3 pagefile: " + pfWarn);
        }
    }
    // Leak watch (P3, alert only — never closes anything). Every 5 min, each app's private memory (commit: unaffected by P1's
    // trimming) goes into a 3 h series. A leak = grew >= 800 MB and >= 40% over >= 2 h, steadily (linear fit R² >= 0.8, so one
    // jump from opening a file doesn't count), with about the same number of processes (more than ±2 = new windows/tabs, the series restarts).
    // Games and heavy apps are skipped: loading levels or editing a project legitimately grows them.
    class Trend { public List<long> Priv = new List<long>(); public int Count; public DateTime LastAlert = DateTime.MinValue; }
    static readonly Dictionary<string, Trend> trends = new Dictionary<string, Trend>(StringComparer.OrdinalIgnoreCase);
    static DateTime lastTrendAt = DateTime.MinValue;
    static string LeakVerdict(IList<long> priv)
    {
        int n = priv.Count; if (n < 25) return null;   // >= 2 h of 5-min points
        double growth = priv[n - 1] - priv[0];
        if (growth < 800e6 || growth < 0.4 * priv[0]) return null;
        double mx = (n - 1) / 2.0, my = priv.Average(), sxy = 0, sxx = 0, syy = 0;
        for (int i = 0; i < n; i++) { double dx = i - mx, dy = priv[i] - my; sxy += dx * dy; sxx += dx * dx; syy += dy * dy; }
        if (syy == 0 || sxy * sxy / (sxx * syy) < 0.8) return null;
        return string.Format(Inv, "+{0:N1} GB em {1:N1} h sem abrir janelas novas", growth / 1073741824.0, (n - 1) * 5 / 60.0);
    }
    static void LeakWatch(S s)
    {
        if ((s.At - lastTrendAt).TotalMinutes < 5) return; lastTrendAt = s.At;
        var present = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var g in s.Groups)
        {
            if (g.Kind == "sistema" || g.Kind == "jogo" || g.Kind == "pesado") continue;
            present.Add(g.Name);
            Trend t;
            if (!trends.TryGetValue(g.Name, out t) || Math.Abs(t.Count - g.Count) > 2)   // ±2: browsers' helper processes come and go (Opera 33→35 in 15 s)
                trends[g.Name] = t = new Trend { Count = g.Count, LastAlert = t != null ? t.LastAlert : DateTime.MinValue };
            t.Priv.Add(g.Private); if (t.Priv.Count > 37) t.Priv.RemoveAt(0);   // 3 h
            var v = LeakVerdict(t.Priv);
            if (v != null && PolicyOn("p3") && (s.At - t.LastAlert).TotalHours >= 6)
            {
                t.LastAlert = s.At;
                Emit("warn", g.Name + " parece estar vazando memória", v + " · fechar e reabrir devolve essa memória");
                Act(s, "P3 vazamento: " + g.Name + " " + v + string.Format(Inv, " (agora {0:N1} GB)", g.Private / 1073741824.0));
            }
        }
        foreach (var k in trends.Keys.Where(k => !present.Contains(k)).ToList()) trends.Remove(k);
    }
    static double GameSharedGpuBytes(string game)
    {
        double total = 0;
        try
        {
            var pids = new HashSet<string>(Process.GetProcessesByName(game).Select(p => { var id = p.Id; p.Dispose(); return "pid_" + id + "_"; }));
            using (var q = new System.Management.ManagementObjectSearcher(@"root\cimv2", "SELECT Name, SharedUsage FROM Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory"))
                foreach (System.Management.ManagementObject o in q.Get())
                    using (o) { var n = (string)o["Name"]; if (pids.Any(n.StartsWith)) total = Math.Max(total, Convert.ToDouble(o["SharedUsage"])); }
        }
        catch { }
        return total;
    }

    // ------------------------------------------------------------------ JSON
    static string J(string v) { return (v ?? "").Replace("\\", "\\\\").Replace("\"", "\\\""); }
    static string StateJson(S s)
    {
        var sb = new StringBuilder();
        sb.AppendFormat(Inv, "{{\"at\":\"{0:s}\",\"total\":{1:F0},\"avail\":{2:F0},\"free\":{3:F0},\"standby\":{4:F0},\"modified\":{5:F0},\"committed\":{6:F0},\"commitLimit\":{7:F0},\"compressed\":{8:F0},\"cache\":{9:F0},\"nonpaged\":{10:F0},",
            s.At, s.Total, s.Avail, s.Free, s.Standby, s.Modified, s.Committed, s.CommitLimit, s.Compressed, s.Cache, s.NonPaged);
        sb.AppendFormat(Inv, "\"faults\":{0:F0},\"hardReads\":{1:F0},\"pagesIn\":{2:F0},\"pagesOut\":{3:F0},\"transition\":{4:F0},\"cpu\":{5:F1},\"pagefilePct\":{6:F1},\"pressure\":{7},\"forecastAvail\":{8:F0},\"front\":\"{9}\",\"frontKind\":\"{10}\",",
            s.Faults, s.HardReads, s.PagesIn, s.PagesOut, s.Transition, s.Cpu, s.PagefilePct, s.Pressure, s.ForecastAvail, J(s.Front), J(s.FrontKind));
        sb.Append("\"groups\":[");
        sb.Append(string.Join(",", s.Groups.Take(18).Select(g => string.Format(Inv, "{{\"name\":\"{0}\",\"kind\":\"{1}\",\"count\":{2},\"private\":{3},\"ws\":{4},\"front\":{5},\"idleMin\":{6}}}", J(g.Name), g.Kind, g.Count, g.Private, g.WorkingSet, g.Front ? "true" : "false", (int)Math.Min(g.IdleMin, 9999))).ToArray()));
        sb.Append("],\"advice\":[" + string.Join(",", s.Advice.Select(a => "\"" + J(a) + "\"").ToArray()) + "]");
        string[] acts; lock (actions) acts = actions.ToArray();
        sb.Append(",\"actions\":[" + string.Join(",", acts.Select(a => "\"" + J(a) + "\"").ToArray()) + "],\"p1\":" + (PolicyOn("p1") ? "true" : "false") + ",\"p2\":" + (PolicyOn("p2") ? "true" : "false") + ",\"p3\":" + (PolicyOn("p3") ? "true" : "false") + ",\"p4\":" + (PolicyOn("p4") ? "true" : "false") + ",\"p5\":" + (PolicyOn("p5") ? "true" : "false") + ",\"frozen\":" + frozen.Count + string.Format(Inv, ",\"storeLogical\":{0:F0},\"storeBytes\":{1:F0},\"storeResident\":{2:F0}", s.StoreLogical, s.StoreBytes, s.StoreResident) +",\"p6\":" + (PolicyOn("p6") ? "true" : "false") + string.Format(Inv, ",\"p6Held\":{0},\"p6RefaultMB\":{1:F1},\"p6Pace\":{2:F2}", p6Held, p6RefaultMB, p6K) + ",\"lowered\":" + lowered.Count + ",\"pf\":\"" + J(pfInfo) + "\",\"pfWarn\":\"" + J(pfWarn) + "\"}");
        return sb.ToString();
    }
    static string HistLine(S s) { return string.Format(Inv, "{{\"t\":\"{0:HH:mm:ss}\",\"avail\":{1:F0},\"committed\":{2:F0},\"compressed\":{3:F0},\"standby\":{4:F0},\"hard\":{5:F0},\"pressure\":{6},\"forecast\":{7}}}", s.At, s.Avail, s.Committed, s.Compressed, s.Standby, s.HardReads, s.Pressure, (long)s.ForecastAvail); }

    // ------------------------------------------------------------------ loopback dashboard (+ policy switches)
    // Writes need the per-run token (only served inside the dashboard page, which other sites cannot read) in a custom header
    // (a cross-site request with one needs a CORS preflight, which this server never grants) and a loopback Host
    // (blocks DNS rebinding, where a hostile domain re-points to 127.0.0.1 and becomes "same origin").
    static readonly string Token = Guid.NewGuid().ToString("N");
    static readonly string[] Switchable = { "p1", "p2", "p3", "p4", "p5", "p6" };
    static bool HostOk(string host) { return host == "127.0.0.1:" + Port || host == "localhost:" + Port; }
    static bool WriteAllowed(string host, string token) { return HostOk(host) && token == Token; }
    static volatile string stateJson = "{}"; static readonly Queue<string> hist = new Queue<string>(); static readonly object histLock = new object();
    static void Serve()
    {
        var l = new TcpListener(IPAddress.Loopback, Port); l.Start();
        while (true)
        {
            TcpClient c = null;
            try
            {
                c = l.AcceptTcpClient(); c.ReceiveTimeout = 2000;
                var ns = c.GetStream(); var buf = new byte[2048]; int n = ns.Read(buf, 0, buf.Length);
                var req = Encoding.ASCII.GetString(buf, 0, n); var lines = req.Split(new[] { "\r\n" }, StringSplitOptions.None);
                var first = lines[0].Split(' '); var method = first[0]; var path = first.Length > 1 ? first[1] : "/";
                Func<string, string> header = h => lines.Skip(1).Where(x => x.StartsWith(h + ":", StringComparison.OrdinalIgnoreCase)).Select(x => x.Substring(h.Length + 1).Trim()).FirstOrDefault() ?? "";
                string body, type = "application/json", status = "200 OK";
                if (!HostOk(header("Host"))) { status = "403 Forbidden"; body = "{}"; }
                else if (method == "POST" && path.StartsWith("/api/policy?"))
                {
                    var qs = path.Substring(12).Split('&').Select(x => x.Split('=')).Where(x => x.Length == 2).ToDictionary(x => x[0], x => x[1]);
                    string p, on;
                    if (!WriteAllowed(header("Host"), header("X-Omega-Token")) || !qs.TryGetValue("p", out p) || !Switchable.Contains(p) || !qs.TryGetValue("on", out on)) { status = "403 Forbidden"; body = "{}"; }
                    else { SetPolicy(p, on == "1"); body = "{\"ok\":true}"; }
                }
                else if (method != "GET") { status = "405 Method Not Allowed"; body = "{}"; }
                else if (path.StartsWith("/api/state")) body = stateJson;
                else if (path.StartsWith("/api/sessions")) body = SessionsJson();
                else if (path.StartsWith("/api/history")) { lock (histLock) body = "[" + string.Join(",", hist.ToArray()) + "]"; }
                else { var f = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "dashboard.html"); body = File.Exists(f) ? File.ReadAllText(f).Replace("__OMEGA_TOKEN__", Token) : "dashboard.html ausente"; type = "text/html; charset=utf-8"; }
                var bytes = Encoding.UTF8.GetBytes(body);
                var hdr = Encoding.ASCII.GetBytes("HTTP/1.1 " + status + "\r\nContent-Type: " + type + "\r\nCache-Control: no-store\r\nContent-Length: " + bytes.Length + "\r\nConnection: close\r\n\r\n");
                ns.Write(hdr, 0, hdr.Length); ns.Write(bytes, 0, bytes.Length);
            }
            catch { }
            finally { if (c != null) c.Close(); }
        }
    }

    static int Watch()
    {
        bool created; var mutex = new Mutex(true, @"Local\OmegaRamEngine", out created);
        if (!created) return 0;
        try { Process.GetCurrentProcess().PriorityClass = ProcessPriorityClass.BelowNormal; } catch { }
        Log("engine v1.0 iniciado (P1 " + (PolicyOn("p1") ? "ativa" : "desligada") + ", P2 " + (PolicyOn("p2") ? "ativa" : "desligada") + ", P3 " + (PolicyOn("p3") ? "ativa" : "desligada") + ") — painel em http://127.0.0.1:" + Port + "/");
        int left = RestoreLeftovers(LoweredFile);
        int freed = ReleaseContained(ContainedFile);
        ConsoleRecover(); StartForegroundWatch();
        if (freed > 0) Log("recuperação: " + freed + " processos contidos pelo cérebro antes de uma parada voltaram ao normal");
        if (left > 0) Log("recuperação: " + left + " processos rebaixados pela P2 antes de uma parada voltaram à prioridade normal");
        AppDomain.CurrentDomain.UnhandledException += (o, e) => Log("ERRO fatal: " + e.ExceptionObject);
        LoadApps(); Pdh.Open();
        var t = new Thread(Serve) { IsBackground = true }; t.Start();
        string lastAdvice = ""; int tick = 0;
        while (true)
        {
            Thread.Sleep(2000);
            try
            {
                var s = Sample(); stateJson = StateJson(s);
                lock (histLock) { hist.Enqueue(HistLine(s)); while (hist.Count > 900) hist.Dequeue(); }   // 30 min in memory
                if (tick % 15 == 0) File.AppendAllText(Path.Combine(Home, "history.jsonl"), HistLine(s) + "\n");   // every 30 s on disk
                var adv = string.Join(" | ", s.Advice.ToArray());
                if (adv != "" && adv != lastAdvice) File.AppendAllText(Path.Combine(Home, "decisions.log"), s.At.ToString("yyyy-MM-dd HH:mm:ss ") + "[monitor] " + adv + Environment.NewLine);
                lastAdvice = adv;
                if (tick % 150 == 0) { SaveApps(); File.WriteAllText(Path.Combine(Home, "state.json"), stateJson); }   // every 5 min
                if (tick % 1800 == 0) RotateHistory();
            }
            catch (Exception e) { Log("laço: " + e.Message); }
            tick++;
        }
    }
    static void RotateHistory() { try { var f = Path.Combine(Home, "history.jsonl"); if (File.Exists(f) && new FileInfo(f).Length > 8 << 20) { File.Copy(f, f + ".1", true); File.Delete(f); } } catch { } }

    static int SelfTest()
    {
        int fail = 0; Action<bool, string> ok = (c, msg) => { Console.WriteLine((c ? "ok   " : "FALHA ") + msg); if (!c) fail++; };
        dryRun = true; Pdh.Open(); Thread.Sleep(1100); var s = Sample();
        ok(policyRuns == 0, "autoteste só observa: nenhuma política agiu no sistema");
        ok(s.StoreLogical >= s.StoreBytes && s.StoreBytes >= s.StoreResident && s.StoreResident >= 0 && (s.StoreLogical == 0 || s.StoreLogical / Math.Max(1, s.StoreBytes) > 1),
           string.Format(Inv, "depósito comprimido real: {0:N0} MB lógicos em {1:N0} MB ({2:N0} MB na RAM, o resto no pagefile)", s.StoreLogical / 1048576, s.StoreBytes / 1048576, s.StoreResident / 1048576));
        ok(s.Avail > 0 && s.Avail < s.Total, string.Format(Inv, "PDH: disponível {0:N1} GB de {1:N1}", s.Avail / 1e9, s.Total / 1e9));
        ok(s.CommitLimit > s.Total, string.Format(Inv, "commit {0:N1} / limite {1:N1} GB", s.Committed / 1e9, s.CommitLimit / 1e9));
        ok(!double.IsNaN(s.Compressed), string.Format(Inv, "depósito comprimido lido: {0:N0} MB", s.Compressed / 1e6));
        ok(s.Groups.Count > 10, "processos agrupados: " + s.Groups.Count + " (sem abrir nenhum)");
        ok(Classify("vgc", @"c:\program files\riot vanguard\vgc.exe") == "sistema", "anti-cheat nunca é alvo");
        ok(NeverTrim.Contains("riot client") && NeverTrim.Contains("riotclientservices"), "P1/P2 nunca mexem no Riot Client (vizinho do Vanguard)");
        ok(!P2ShouldRestore(true, false, true, 10) && P2ShouldRestore(true, false, true, 61) && P2ShouldRestore(true, false, false, 1) && P2ShouldRestore(false, true, true, 0) && !P2ShouldRestore(true, true, true, 999),
           "P2: alt-tab de 10 s não restaura; 60 s fora, jogo fechado ou P2 desligada restauram");
        ok(StartTicks(Process.GetCurrentProcess().Id) == Process.GetCurrentProcess().StartTime.Ticks, "P2: horário de início lido sem objeto Process bate com Process.StartTime");
        ok(Classify("MsMpEng", @"c:\programdata\microsoft\windows defender\platform\4.18\msmpeng.exe") == "sistema", "Defender nunca é alvo");
        ok(NeverTrim.Contains("discord") && NeverTrim.Contains("msedgewebview2") && NeverTrim.Contains("omega-dock") && !Trimmable.Contains(Classify("claude", "c:\\x\\claude.exe")), "P1 nunca comprime voz/música, widgets do Omega ou ferramentas de dev");
        ok(Classify("tlou-i", @"\device\harddiskvolume2\games\the last of us part i\tlou-i.exe") == "jogo", "jogo reconhecido");
        ok(Classify("opera", @"c:\users\x\appdata\local\programs\opera gx\opera.exe") == "navegador", "navegador reconhecido");
        var h = new List<KeyValuePair<DateTime, double>>(); var t0 = DateTime.Now; for (int i = 0; i < 10; i++) h.Add(new KeyValuePair<DateTime, double>(t0.AddSeconds(2 * i), 6e9 - i * 1e8));
        ok(Math.Abs(Forecast(h, 60) - (6e9 - 9e8 - 3e9)) < 1e8, "previsão linear (perde 50 MB/s → -3 GB em 60 s)");
        ok(s.Pressure >= 0 && s.Pressure <= 100, "índice de pressão: " + s.Pressure);
        ok(PressureIndex(0.96e9, 15.93e9, 0.5, 5) >= 70 && PressureIndex(5e9, 15.93e9, 0.5, 5) < 30, "pressão: 0,96 GB livres = alta (era 46); 5 GB livres = baixa");
        Apps["Adobe Premiere Pro"] = new AppInfo { PeakPrivate = (long)16e9 };
        var gs = new List<Group> { new Group { Name = "Adobe Premiere Pro", Kind = "pesado" }, new Group { Name = "opera", Kind = "navegador" } };
        ok(PredictLaunch(gs, new HashSet<string> { "opera" }, 3e9) != null, "previsão: Premiere abrindo (pico 16 GB, 3 GB livres) dispara a P1");
        ok(PredictLaunch(gs, new HashSet<string> { "opera", "Adobe Premiere Pro" }, 3e9) == null, "previsão: app que já estava aberto não dispara de novo");
        Apps["Adobe Premiere Pro"].PeakPrivate = (long)1e9;
        ok(PredictLaunch(gs, new HashSet<string> { "opera" }, 3e9) == null, "previsão: app leve não dispara");
        ok(PagefileVerdict(true, true, 25600, 3835, 79) == null, "pagefile: gerenciado, 79 GB livres = nada a fazer");
        ok(PagefileVerdict(false, false, 0, 0, 79) != null, "pagefile: desligado = aviso");
        ok(PagefileVerdict(true, true, 25600, 3835, 6) != null, "pagefile: sem espaço para crescer = aviso");
        ok(PagefileVerdict(true, false, 4096, 3900, 79) != null, "pagefile: fixo e quase cheio = aviso");
        ok(!WriteAllowed("127.0.0.1:" + Port, "x") && !WriteAllowed("evil.example:" + Port, Token) && WriteAllowed("127.0.0.1:" + Port, Token), "painel: só aceita alteração com token e Host local");
        Func<Func<int, double>, List<long>> series = f => Enumerable.Range(0, 30).Select(i => (long)f(i)).ToList();
        ok(LeakVerdict(series(i => 400e6 + i * 40e6)) != null, "vazamento: +40 MB a cada 5 min por 2,5 h é detectado");
        ok(LeakVerdict(series(i => 900e6 + (i % 6) * 120e6)) == null, "vazamento: serra de coleta de lixo sem crescimento líquido não conta");
        ok(LeakVerdict(series(i => i < 15 ? 1e9 : 2.2e9)) == null, "vazamento: um salto único (abriu um arquivo) não conta");
        ok(LeakVerdict(series(i => 3e9 + i * 10e6)) == null, "vazamento: crescimento pequeno perto do tamanho do app não conta");
        ok(LeakVerdict(series(i => 400e6 + i * 40e6).Take(20).ToList()) == null, "vazamento: menos de 2 h de dados não decide");
        int me = Process.GetCurrentProcess().Id; var jf = Path.Combine(Path.GetTempPath(), "omega-ram-selftest-lowered.txt");
        SetMemPriority(me, 2); File.WriteAllLines(jf, new[] { me + "|" + Process.GetCurrentProcess().StartTime.Ticks, "99999999|1", "lixo" });
        bool wasLow = GetMemPriority(me) == 2; int rest = RestoreLeftovers(jf);
        ok(wasLow && rest == 1 && GetMemPriority(me) == 5 && !File.Exists(jf), "recuperação: processo rebaixado antes de uma parada volta ao normal (PID morto e linha inválida ignorados)");
        File.WriteAllLines(jf, new[] { me + "|12345" }); SetMemPriority(me, 2); RestoreLeftovers(jf);
        ok(GetMemPriority(me) == 2, "recuperação: PID reaproveitado por outro processo não é tocado"); SetMemPriority(me, 5);
        var td = new Dictionary<int, TabCpu>(); var tt0 = new DateTime(2026, 1, 1);
        double i0 = TabIdleMin(td, 7, 100, 0, tt0), i1 = 0; for (int m = 1; m <= 12; m++) i1 = TabIdleMin(td, 7, 100, m * 100, tt0.AddMinutes(m));
        double i2 = TabIdleMin(td, 7, 100, 1200 + 2000, tt0.AddMinutes(13)), i3 = TabIdleMin(td, 7, 999, 0, tt0.AddMinutes(14));
        ok(Rebounded(2700L << 20, 2690L << 20, 3) && !Rebounded(2700L << 20, 160L << 20, 3) && !Rebounded(2700L << 20, 2690L << 20, 25), "abas: recarregou >50% em 10 min = não comprimir mais; ficou comprimida ou voltou depois = ok");
        ok(i0 == 0 && Math.Abs(i1 - 12) < 0.01 && i2 == 0 && i3 == 0, "abas: 12 min com 100 ms/min = ociosa; 2 s de CPU = ativa de novo; PID reaproveitado recomeça");
        var js = StateJson(s) + HistLine(s);   // the dashboard dies on any invalid token
        ok(!js.Contains("NaN") && !js.Contains("Infinity") && !System.Text.RegularExpressions.Regex.IsMatch(js, @":[A-Za-z]\d"), "JSON do painel válido");
        PeritoSelfTest(ok);
        BrainSelfTest(ok);
        RehydrateSelfTest(ok);
        ConsoleSelfTest(ok);
        StoreSelfTest(ok);
        SenpaiSelfTest(ok);
        Console.WriteLine(fail == 0 ? "selftest ok" : fail + " falha(s)");
        return fail == 0 ? 0 : 1;
    }
}
