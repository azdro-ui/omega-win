// Omega "cérebro único" (single brain): memory per game plus closed loops between diagnosis and action.
// The stutter detective (Perito.cs) says WHY a game stuttered; the brain remembers it per game and acts next time:
//  - a program of yours that caused >= 3 stutters in a session is CONTAINED in that game's next sessions (below-normal CPU
//    priority + EcoQoS, Windows' "this is background work" scheduling hint), and released when the game closes;
//  - after 2 contained sessions it checks: stutters/hour from that program must drop >= 30%, otherwise the containment is
//    undone and that program is left alone for that game (it did not help, so it is not worth bothering it);
//  - a game whose stutters are mostly disk reads (paging) is marked memory-sensitive: P1 pre-compresses as it launches.
// Never contained: system/anti-cheat/Defender processes, voice/music (Discord, Spotify: audio must not glitch) — reported only.
// Every change is journaled (contained.txt) and undone at the next start if the engine dies. State: %USERPROFILE%\.omega\brain.json
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;

static partial class OmegaRam
{
    public class GameMind
    {
        public int Sessions { get; set; }
        public bool MemorySensitive { get; set; }
        public List<string> Contain { get; set; }                    // programs to contain in this game's sessions
        public List<string> GaveUp { get; set; }                     // contained, did not help: left alone
        public Dictionary<string, double> Before { get; set; }       // stutters/hour caused by X before containment
        public Dictionary<string, List<double>> Trials { get; set; } // stutters/hour caused by X in contained sessions
        public List<string> Log { get; set; }                        // last notes
        public GameMind() { Contain = new List<string>(); GaveUp = new List<string>(); Before = new Dictionary<string, double>(); Trials = new Dictionary<string, List<double>>(); Log = new List<string>(); }
    }

    static readonly HashSet<string> ContainNever = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
        "System", "Registry", "Idle", "svchost", "csrss", "dwm", "audiodg", "WmiPrvSE", "explorer", "SearchIndexer", "MsMpEng", "NisSrv",
        "lsass", "services", "smss", "wininit", "winlogon", "Memory Compression", "PresentMon", "ctfmon", "sihost", "fontdrvhost" };
    static string WhyNotContain(string name, string game)
    {
        var n = name.ToLowerInvariant();
        if (name.Equals(game, StringComparison.OrdinalIgnoreCase)) return "é o próprio jogo";
        if (ContainNever.Contains(name) || Untouchable.Contains(n)) return "é do sistema";
        if (NeverTrim.Contains(n)) return "voz/música ou parte do Omega";
        return null;
    }

    // One finished session -> update what the brain knows about this game. Returns notes for the log / island.
    static List<string> BrainLearn(GameMind m, string game, Dictionary<string, int> byProc, int diskish, int total, double mins, ICollection<string> containedNow)
    {
        var notes = new List<string>(); m.Sessions++;
        double h = Math.Max(mins, 1) / 60;
        foreach (var x in containedNow.ToList())
        {
            int c; byProc.TryGetValue(x, out c);
            List<double> tr; if (!m.Trials.TryGetValue(x, out tr)) m.Trials[x] = tr = new List<double>();
            tr.Add(c / h);
            double before; m.Before.TryGetValue(x, out before);
            if (tr.Count == 2)
            {
                if (tr.Average() > 0.7 * before) { m.Contain.Remove(x); m.GaveUp.Add(x); notes.Add(string.Format(Inv, "conter {0} não reduziu as travadas ({1:N0} → {2:N0}/h): desfeito", x, before, tr.Average())); }
                else notes.Add(string.Format(Inv, "conter {0} funcionou: {1:N0} → {2:N0} travadas/h", x, before, tr.Average()));
            }
        }
        foreach (var kv in byProc.Where(kv => kv.Value >= 3 && !containedNow.Contains(kv.Key)))
        {
            var why = WhyNotContain(kv.Key, game);
            if (why != null) notes.Add(string.Format(Inv, "{0} causou {1} travadas (não é contido: {2})", kv.Key, kv.Value, why));
            else if (!m.Contain.Contains(kv.Key) && !m.GaveUp.Contains(kv.Key))
            {
                m.Contain.Add(kv.Key); m.Before[kv.Key] = kv.Value / h; m.Trials[kv.Key] = new List<double>();
                notes.Add(string.Format(Inv, "{0} causou {1} travadas: será contido nas próximas sessões", kv.Key, kv.Value));
            }
        }
        if (total >= 5)
        {
            bool was = m.MemorySensitive; m.MemorySensitive = diskish >= 0.4 * total;
            if (m.MemorySensitive && !was) notes.Add(string.Format(Inv, "{0} de {1} travadas foram leitura de disco: memória será pré-comprimida ao abrir", diskish, total));
        }
        foreach (var n in notes) m.Log.Add(DateTime.Now.ToString("dd/MM HH:mm ") + n);
        while (m.Log.Count > 20) m.Log.RemoveAt(0);
        return notes;
    }

    // ------------------------------------------------------------------ persistence
    static readonly string BrainFile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), @".omega\brain.json");
    static Dictionary<string, GameMind> brain;
    static GameMind MindOf(string game)
    {
        if (brain == null)
        {
            try { brain = File.Exists(BrainFile) ? new System.Web.Script.Serialization.JavaScriptSerializer().Deserialize<Dictionary<string, GameMind>>(File.ReadAllText(BrainFile)) : null; }
            catch (Exception e) { Log("cérebro: brain.json ilegível (" + e.Message + "), começando do zero"); }
            brain = brain != null ? new Dictionary<string, GameMind>(brain, StringComparer.OrdinalIgnoreCase) : new Dictionary<string, GameMind>(StringComparer.OrdinalIgnoreCase);
        }
        GameMind m; if (!brain.TryGetValue(game, out m)) brain[game] = m = new GameMind();
        return m;
    }
    static void SaveBrain()
    {
        try { File.WriteAllText(BrainFile, new System.Web.Script.Serialization.JavaScriptSerializer().Serialize(brain)); } catch (Exception e) { Log("cérebro: " + e.Message); }
    }

    // ------------------------------------------------------------------ containment: below-normal priority + EcoQoS, journaled
    [StructLayout(LayoutKind.Sequential)] struct PowerThrottling { public uint Version, ControlMask, StateMask; }
    [DllImport("kernel32.dll", EntryPoint = "SetProcessInformation")] static extern bool SetThrottle(IntPtr h, int cls, ref PowerThrottling s, int size);
    [DllImport("kernel32.dll")] static extern uint GetPriorityClass(IntPtr h);
    [DllImport("kernel32.dll")] static extern bool SetPriorityClass(IntPtr h, uint cls);
    static readonly string ContainedFile = Path.Combine(Home, "contained.txt");
    static readonly HashSet<string> containedNow = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    static bool brainForce; // P1 pre-compresses now (memory-sensitive game launching)
    static bool EcoQoS(IntPtr h, bool on) { var s = new PowerThrottling { Version = 1, ControlMask = on ? 1u : 0u, StateMask = on ? 1u : 0u }; return SetThrottle(h, 4, ref s, 12); } // ProcessPowerThrottling, EXECUTION_SPEED
    static int ContainProcess(string name)
    {
        int n = 0; var lines = new List<string>();
        foreach (var p in Process.GetProcessesByName(name))
            using (p)
            {
                IntPtr h = OpenProcess(0x0200 | 0x1000, false, p.Id); if (h == IntPtr.Zero) continue; // SET_INFORMATION | QUERY_LIMITED
                try
                {
                    uint prev = GetPriorityClass(h); long ticks; try { ticks = p.StartTime.Ticks; } catch { continue; }
                    bool lowered = (prev == 0x20 || prev == 0x8000 || prev == 0x80 || prev == 0x100) && SetPriorityClass(h, 0x4000); // from normal-or-above to BELOW_NORMAL
                    if (EcoQoS(h, true) || lowered) { lines.Add(p.Id + "|" + ticks + "|" + (lowered ? prev : 0)); n++; }
                }
                finally { CloseHandle(h); }
            }
        if (lines.Count > 0) try { File.AppendAllLines(ContainedFile, lines); } catch { }
        return n;
    }
    // undo every journaled containment whose process is still the same one (PID + start time); returns how many
    static int ReleaseContained(string file)
    {
        if (!File.Exists(file)) return 0;
        int n = 0;
        foreach (var l in File.ReadAllLines(file))
        {
            var a = l.Split('|'); int pid; long ticks; uint prev;
            if (a.Length != 3 || !int.TryParse(a[0], out pid) || !long.TryParse(a[1], out ticks) || !uint.TryParse(a[2], out prev)) continue;
            try
            {
                using (var p = Process.GetProcessById(pid))
                {
                    if (p.StartTime.Ticks != ticks) continue;
                    IntPtr h = OpenProcess(0x0200 | 0x1000, false, pid); if (h == IntPtr.Zero) continue;
                    try { EcoQoS(h, false); if (prev != 0) SetPriorityClass(h, prev); n++; } finally { CloseHandle(h); }
                }
            }
            catch { } // exited: nothing to undo
        }
        try { File.Delete(file); } catch { }
        return n;
    }

    // game session starts (Perito.StartSession): apply what the brain learned about this game
    static void BrainPrepare(string game)
    {
        var m = MindOf(game); var acts = new List<string>(); containedNow.Clear();
        foreach (var x in m.Contain.ToList()) { int k = ContainProcess(x); if (k > 0) { containedNow.Add(x); acts.Add(x + " contido"); } }
        if (m.MemorySensitive) { brainForce = true; acts.Add("memória pré-comprimida (jogo sensível a paginação)"); }
        if (acts.Count == 0) return;
        Emit("info", game + " · preparado pelo cérebro", string.Join(" · ", acts));
        Act(new S { At = DateTime.Now }, "cérebro: " + game + " · " + string.Join(" · ", acts));
    }
    // game session ends (Perito.EndSession): release, then learn from the session's verdicts
    static void BrainFinish(string game, List<Stutter> all, double mins)
    {
        int released = ReleaseContained(ContainedFile);
        if (released > 0) Log("cérebro: " + released + " processos liberados ao fim de " + game);
        if (mins >= 3)
        {
            var byProc = all.Where(x => x.Kind != null && (x.Kind.StartsWith("proc:") || x.Kind.StartsWith("faltas:")))
                            .GroupBy(x => x.Kind.Substring(x.Kind.IndexOf(':') + 1), StringComparer.OrdinalIgnoreCase).ToDictionary(g => g.Key, g => g.Count(), StringComparer.OrdinalIgnoreCase);
            int diskish = all.Count(x => x.Kind == "disco" || (x.Kind != null && x.Kind.StartsWith("faltas:")));
            var notes = BrainLearn(MindOf(game), game, byProc, diskish, all.Count, mins, containedNow);
            SaveBrain();
            foreach (var n in notes) Act(new S { At = DateTime.Now }, "cérebro: " + game + " · " + n);
            if (notes.Count > 0) Emit("info", game + " · o cérebro aprendeu", string.Join(" · ", notes.Take(2).ToArray()));
        }
        containedNow.Clear();
    }

    static void BrainSelfTest(Action<bool, string> ok)
    {
        var m = new GameMind(); var none = new string[0];
        var n1 = BrainLearn(m, "tlou-i", new Dictionary<string, int> { { "OneDrive", 6 }, { "Discord", 4 }, { "System", 9 }, { "tlou-i", 7 } }, 2, 30, 60, none);
        ok(m.Contain.SequenceEqual(new[] { "OneDrive" }) && n1.Any(x => x.StartsWith("Discord") && x.Contains("voz/música")) && n1.Any(x => x.StartsWith("System") && x.Contains("sistema")),
           "cérebro: OneDrive (6 travadas) contido; Discord e System só relatados; o jogo nunca");
        BrainLearn(m, "tlou-i", new Dictionary<string, int> { { "OneDrive", 1 } }, 0, 4, 60, new[] { "OneDrive" });
        var n3 = BrainLearn(m, "tlou-i", new Dictionary<string, int>(), 0, 3, 60, new[] { "OneDrive" });
        ok(m.Contain.Contains("OneDrive") && n3.Any(x => x.Contains("funcionou")), "cérebro: 6 → 0,5 travadas/h contido = funcionou, continua");
        var m2 = new GameMind();
        BrainLearn(m2, "g", new Dictionary<string, int> { { "Steam", 5 } }, 0, 9, 60, none);
        BrainLearn(m2, "g", new Dictionary<string, int> { { "Steam", 5 } }, 0, 9, 60, new[] { "Steam" });
        var n4 = BrainLearn(m2, "g", new Dictionary<string, int> { { "Steam", 4 } }, 0, 9, 60, new[] { "Steam" });
        BrainLearn(m2, "g", new Dictionary<string, int> { { "Steam", 6 } }, 0, 9, 60, none);
        ok(!m2.Contain.Contains("Steam") && m2.GaveUp.Contains("Steam") && n4.Any(x => x.Contains("desfeito")), "cérebro: conter não ajudou (5 → 4,5/h) = desfeito e não tenta de novo");
        BrainLearn(m2, "g", new Dictionary<string, int>(), 7, 10, 30, none);
        ok(m2.MemorySensitive, "cérebro: 7 de 10 travadas por disco = jogo sensível a paginação");
        var json = new System.Web.Script.Serialization.JavaScriptSerializer().Serialize(new Dictionary<string, GameMind> { { "g", m2 } });
        var back = new System.Web.Script.Serialization.JavaScriptSerializer().Deserialize<Dictionary<string, GameMind>>(json)["g"];
        ok(back.MemorySensitive && back.GaveUp.Contains("Steam") && back.Sessions == m2.Sessions, "cérebro: memória salva e lida de volta");
        // containment really applies and is really undone (on ourselves, journal in a temp file)
        var me = Process.GetCurrentProcess(); var jf = Path.Combine(Path.GetTempPath(), "omega-contained-selftest.txt");
        IntPtr h = OpenProcess(0x0200 | 0x1000, false, me.Id); uint before = GetPriorityClass(h); SetPriorityClass(h, 0x4000); EcoQoS(h, true);
        File.WriteAllLines(jf, new[] { me.Id + "|" + me.StartTime.Ticks + "|" + before, "99999999|1|32", "lixo" });
        int rel = ReleaseContained(jf); uint after = GetPriorityClass(h); CloseHandle(h);
        ok(rel == 1 && after == before && !File.Exists(jf), "cérebro: contenção desfeita pelo journal (PID morto e linha inválida ignorados)");
    }
}
