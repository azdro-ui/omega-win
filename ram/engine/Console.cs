// P5 — Modo Console (approved 2026-12-03). With a game in front for 10 s: freezes the approved background apps (NtSuspendProcess)
// and compresses them (P1's EmptyWorkingSet + P4's page snapshot), and asks an admin task to pause services that showed up in
// the stutter logs. Why freeze: trimming a running Opera put 1.1 GB of its 3.35 GB back in RAM within 60 s (measured here);
// a frozen process cannot fault its pages back, so the compression holds until the game ends.
// Undone when the game leaves the front (thaw only, within milliseconds through a foreground hook: a frozen window would look
// hung) and fully when it closes; back in the game, refrozen after 3 s and only the apps that grew back are recompressed.
// Safety, three independent layers:
//   1. nothing persistent changes — services are stopped, never reconfigured; a reboot restores 100 %;
//   2. "omega-ram.exe --thaw" (Start-menu shortcut, Ctrl+Alt+Shift+End, handled by Explorer, not by this engine) resumes the
//      journal AND any fully-suspended approved app, runs the services-OFF task and keeps P5 off until the game closes;
//   3. frozen.txt (PID + start time) is resumed by the next engine start after a crash, like P2's lowered.txt.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;

static partial class OmegaRam
{
    [DllImport("ntdll.dll")] static extern int NtSuspendProcess(IntPtr h);
    [DllImport("ntdll.dll")] static extern int NtResumeProcess(IntPtr h);
    static readonly string FrozenFile = Path.Combine(Home, "frozen.txt"), SkipFile = Path.Combine(Home, "console-skip.txt");
    static readonly string ServicesJournal = @"C:\ProgramData\Omega-Win\console-services.txt";
    // the only processes ever frozen (user's list: browsers, Claude, Adobe background, OneDrive/Drive, Epic launcher).
    // Not Acrobat/Adobe NotificationClient: Store-packaged, Windows already suspends them itself (the emergency exit's
    // straggler scan found one with all 32 threads suspended by Windows, 2026-12-03)
    static readonly string[] Freezable = { "opera", "chrome", "msedge", "firefox", "brave", "vivaldi", "claude",
        "adobecollabsync", "ccxprocess", "creative cloud", "coresync", "adobe desktop service",
        "onedrive", "onedrive.sync.service", "googledrivefs", "epicgameslauncher", "epicwebhelper" };
    static readonly string[] EpicLauncher = { "epicgameslauncher", "epicwebhelper" };

    static bool ShouldFreeze(string name, bool epicGame, bool front)
    {
        var n = name.ToLowerInvariant();
        if (front || !Freezable.Contains(n) || NeverTrim.Contains(n) || Untouchable.Contains(n)) return false;
        return !(EpicLauncher.Contains(n) && epicGame);   // an Epic game may talk to its launcher
    }
    // Epic games can live anywhere (Rocket League here: D:\Games\rocketleague, first live run froze its launcher, 2026-12-03),
    // so the launcher's own install manifests decide; gamePath is an NT path (\device\harddiskvolumeN\...): compare without the drive
    static bool IsEpicGame(string gamePath, IEnumerable<string> installDirs)
    {
        return gamePath.Contains(@"\epic games\") || installDirs.Any(d => d.Length > 3 && gamePath.Contains(d));
    }
    static string[] EpicInstallDirs()
    {
        try
        {
            return Directory.GetFiles(@"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests", "*.item")
                .Select(f => System.Text.RegularExpressions.Regex.Match(File.ReadAllText(f), "\"InstallLocation\"\\s*:\\s*\"([^\"]+)\""))
                .Where(m => m.Success).Select(m => m.Groups[1].Value.Replace(@"\\", @"\").ToLowerInvariant())
                .Select(d => (d.Length > 2 && d[1] == ':' ? d.Substring(2) : d).TrimEnd('\\') + @"\").ToArray();
        }
        catch { return new string[0]; }
    }

    // suspend one process, journal it first-thing, then optionally snapshot + compress it
    static bool FreezeOne(int pid, bool trim, string journal)
    {
        long ticks = StartTicks(pid); if (ticks == 0) return false;
        var h = OpenProcess(0x0800 | 0x1000 | 0x0100, false, pid);   // SUSPEND_RESUME | QUERY_LIMITED_INFORMATION | SET_QUOTA
        if (h == IntPtr.Zero) return false;
        try
        {
            if (NtSuspendProcess(h) != 0) return false;
            try { File.AppendAllText(journal, pid + "|" + ticks + Environment.NewLine); }
            catch { NtResumeProcess(h); return false; }   // never leave a process frozen without a journal line
            if (trim) EmptyWorkingSet(h);
            return true;
        }
        finally { CloseHandle(h); }
    }

    // resume every journal line whose PID still belongs to the same process; deletes the journal
    static int ThawJournal(string journal)
    {
        if (!File.Exists(journal)) return 0;
        int n = 0;
        foreach (var l in File.ReadAllLines(journal))
        {
            var a = l.Split('|'); int pid; long ticks;
            if (a.Length != 2 || !int.TryParse(a[0], out pid) || !long.TryParse(a[1], out ticks) || StartTicks(pid) != ticks) continue;
            var h = OpenProcess(0x0800, false, pid); if (h == IntPtr.Zero) continue;
            try { if (NtResumeProcess(h) == 0) n++; } finally { CloseHandle(h); }
        }
        File.Delete(journal);
        return n;
    }

    static bool AllSuspended(Process p)
    {
        var ts = p.Threads; if (ts.Count == 0) return false;
        foreach (ProcessThread t in ts) if (t.ThreadState != System.Diagnostics.ThreadState.Wait || t.WaitReason != ThreadWaitReason.Suspended) return false;
        return true;
    }
    // emergency fallback when the journal is lost: any approved app with every thread suspended gets resumed
    static int ThawStragglers()
    {
        int n = 0;
        foreach (var p in Process.GetProcesses())
            try
            {
                if (!Freezable.Contains(p.ProcessName.ToLowerInvariant())) continue;
                var h = OpenProcess(0x0800, false, p.Id); if (h == IntPtr.Zero) continue;
                try { for (int i = 0; i < 5 && AllSuspended(p); i++) { NtResumeProcess(h); p.Refresh(); n += i == 0 ? 1 : 0; } }
                finally { CloseHandle(h); }
            }
            catch { }
            finally { p.Dispose(); }
        return n;
    }

    static void RunTask(string name)
    {
        try { using (Process.Start(new ProcessStartInfo("schtasks.exe", "/run /tn \"" + name + "\"") { CreateNoWindow = true, UseShellExecute = false })) { } }
        catch (Exception e) { Log("P5 tarefa " + name + ": " + e.Message); }
    }

    // --thaw: the emergency exit; works with the engine dead, hung or alive
    static int ThawCommand()
    {
        File.WriteAllText(SkipFile, DateTime.Now.ToString("s"));   // an alive engine stops freezing until this game closes
        int a = ThawJournal(FrozenFile), b = ThawStragglers();
        RunTask("Omega-Win Console OFF");
        var msg = "saída de emergência: " + a + " processos do diário + " + b + " encontrados congelados foram retomados; serviços religados";
        Log("P5 " + msg); Emit("warn", "Modo Console desligado", a + b + " apps descongelados · serviços religados");
        Console.WriteLine(msg);
        return 0;
    }

    static readonly Dictionary<int, long> frozen = new Dictionary<int, long>();
    // working set of each process right after its last compression in this game: a re-freeze after alt-tab only recompresses
    // what grew back (Regrew), so the return to the game costs no compression burst for apps that stayed idle while unfrozen
    static readonly Dictionary<int, long> trimmedWs = new Dictionary<int, long>();
    static string consoleGame = ""; static DateTime gameFrontSince = DateTime.MinValue;
    static bool servicesPaused;
    static volatile int gamePid;   // the game's foreground PID, read by the alt-tab watcher thread
    static readonly object ConsoleLock = new object();
    static bool Regrew(long wsNow, long wsAfterTrim) { return wsNow - wsAfterTrim > 64L << 20; }
    static int FgPid() { uint p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return (int)p; }

    static void Thaw(S s, string why)
    {
        int n = ThawJournal(FrozenFile); frozen.Clear();
        Act(s, "P5 descongelou " + n + " processos — " + why);
    }
    static void ResumeServices() { RunTask("Omega-Win Console OFF"); servicesPaused = false; }

    // Alt-tab watcher: an out-of-context WinEvent hook on EVENT_SYSTEM_FOREGROUND (no DLL injected anywhere: the anti-cheat sees
    // nothing). The 2 s tick reads the foreground from process groups refreshed only every 30 s in game, so an alt-tab used to
    // leave the browser frozen for up to half a minute; this thaws within milliseconds, before the target window even paints.
    delegate void WinEventProc(IntPtr hook, uint ev, IntPtr hwnd, int obj, int child, uint thread, uint time);
    [DllImport("user32.dll")] static extern IntPtr SetWinEventHook(uint min, uint max, IntPtr mod, WinEventProc proc, uint pid, uint thread, uint flags);
    [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr hwnd; public uint msg; public IntPtr w, l; public uint time; public int x, y; }
    [DllImport("user32.dll")] static extern int GetMessage(out MSG m, IntPtr h, uint min, uint max);
    static WinEventProc fgProc;   // kept in a field: the hook calls it for the life of the engine
    static void StartForegroundWatch()
    {
        new System.Threading.Thread(() =>
        {
            fgProc = (hk, ev, hwnd, o, c, t, tm) =>
            {
                uint pid; GetWindowThreadProcessId(hwnd, out pid);
                if (gamePid == 0 || pid == gamePid) return;
                try { lock (ConsoleLock) if (frozen.Count > 0 && FgPid() != gamePid) Thaw(new S { At = DateTime.Now }, "saiu do jogo (alt-tab, na hora)"); }
                catch (Exception e) { Log("P5 alt-tab: " + e.Message); }
            };
            if (SetWinEventHook(3, 3, IntPtr.Zero, fgProc, 0, 0, 0x0002) == IntPtr.Zero) { Log("P5: gancho de foco falhou; alt-tab volta a depender do tique de 2 s"); return; } // EVENT_SYSTEM_FOREGROUND, OUTOFCONTEXT|SKIPOWNPROCESS
            MSG m; while (GetMessage(out m, IntPtr.Zero, 0, 0) > 0) { }   // out-of-context hooks are delivered inside GetMessage
        }) { IsBackground = true, Name = "P5 alt-tab" }.Start();
    }

    static void ConsoleTick(S s) { lock (ConsoleLock) ConsoleTickLocked(s); }
    static void ConsoleTickLocked(S s)
    {
        // the live foreground, not s.FrontKind (stale up to 30 s in game)
        int fpid = FgPid(); string fpath = ImagePath(fpid), fname = Path.GetFileNameWithoutExtension(fpath);
        bool on = PolicyOn("p5"), gameFront = fpath != "" && Classify(fname, fpath) == "jogo", skip = File.Exists(SkipFile);
        if (gameFront)
        {
            if (!fname.Equals(consoleGame, StringComparison.OrdinalIgnoreCase)) { consoleGame = fname; trimmedWs.Clear(); gameFrontSince = s.At; }
            else if (gameFrontSince == DateTime.MinValue) gameFrontSince = s.At;
            gamePid = fpid;
        }
        else gameFrontSince = DateTime.MinValue;
        if (consoleGame == "" && skip) { File.Delete(SkipFile); skip = false; }   // emergency exit pressed with no game: nothing to hold off

        bool alive = consoleGame != "" && s.Groups.Any(g => g.Name.Equals(consoleGame, StringComparison.OrdinalIgnoreCase));
        if (consoleGame != "" && !alive && !gameFront)
        {
            if (frozen.Count > 0) Thaw(s, consoleGame + " fechou");
            if (servicesPaused) { ResumeServices(); Act(s, "P5 religou os serviços pausados — " + consoleGame + " fechou"); }
            consoleGame = ""; gamePid = 0; trimmedWs.Clear(); if (skip) File.Delete(SkipFile);
            return;
        }
        if (!on || skip || !gameFront)
        {
            if (frozen.Count > 0) Thaw(s, !on ? "P5 desligada" : skip ? "saída de emergência" : "saiu do jogo (alt-tab)");
            if ((!on || skip) && servicesPaused) ResumeServices();   // alt-tab keeps services paused: the game is still running
            return;
        }
        // first entry: 10 s for loading; back from alt-tab: 3 s, the game is already loaded and a quick re-check alt-tab stays smooth
        if ((s.At - gameFrontSince).TotalSeconds < (trimmedWs.Count > 0 ? 3 : 10)) return;
        if (!servicesPaused) { RunTask("Omega-Win Console ON"); servicesPaused = true; }
        if (frozen.Count > 0) return;

        bool epicGame = IsEpicGame(fpath, EpicInstallDirs());
        var names = new List<string>(); long freed = 0; int squeezed = 0;
        foreach (var p in Process.GetProcesses())
            try
            {
                if (FgPid() != fpid) break;   // alt-tab mid-freeze: stop; the watcher thaws what was done as soon as the lock is free
                if (!ShouldFreeze(p.ProcessName, epicGame, p.Id == fpid)) continue;
                long w = p.WorkingSet64, after; bool trim = !trimmedWs.TryGetValue(p.Id, out after) || Regrew(w, after);
                if (trim) try { SnapBeforeTrim(p.Id, StartTicks(p.Id), p.ProcessName); } catch { }   // P4 brings it back after the game
                if (!FreezeOne(p.Id, trim, FrozenFile)) continue;
                frozen[p.Id] = 1; if (!names.Contains(p.ProcessName)) names.Add(p.ProcessName);
                if (trim) { p.Refresh(); trimmedWs[p.Id] = p.WorkingSet64; freed += Math.Max(0, w - p.WorkingSet64); squeezed++; }
            }
            catch { }
            finally { p.Dispose(); }
        if (frozen.Count > 0) Act(s, string.Format(Inv, "P5 Modo Console: {0} processos congelados ({1}), {2} tirados da memória ativa ({3:N0} MB; o ganho real vem no 'efeito real' 30 s depois) — {4} em foco",
            frozen.Count, string.Join(", ", names.Take(6).ToArray()), squeezed, freed >> 20, consoleGame));
        if (squeezed > 0) NoteEffect("P5", s);
        groupsAt = DateTime.MinValue;   // refresh the snapshot to show the effect
    }

    // engine start: anything a crashed engine left frozen is resumed; paused services come back
    static void ConsoleRecover()
    {
        int n = ThawJournal(FrozenFile);
        if (n > 0) Log("recuperação: " + n + " processos congelados pela P5 antes de uma parada foram retomados");
        if (File.Exists(ServicesJournal)) { RunTask("Omega-Win Console OFF"); Log("recuperação: serviços pausados pela P5 religados"); }
    }

    static void ConsoleSelfTest(Action<bool, string> ok)
    {
        ok(ShouldFreeze("opera", false, false) && ShouldFreeze("claude", false, false) && ShouldFreeze("OneDrive", false, false), "P5: congela Opera, Claude e OneDrive");
        ok(!ShouldFreeze("AcrobatNotificationClient", false, false), "P5: app da Store que o Windows já suspende sozinho fica de fora");
        ok(!ShouldFreeze("Discord", false, false) && !ShouldFreeze("Spotify", false, false) && !ShouldFreeze("vgc", false, false) && !ShouldFreeze("explorer", false, false) && !ShouldFreeze("msedgewebview2", false, false),
           "P5: nunca congela voz/música, anti-cheat, Explorer ou widgets");
        ok(ShouldFreeze("EpicGamesLauncher", false, false) && !ShouldFreeze("EpicGamesLauncher", true, false) && !ShouldFreeze("opera", false, true),
           "P5: launcher da Epic só congela se o jogo não for da Epic; app em foco nunca");
        var dirs = new[] { @"\games\rocketleague\", @"\games\deadbydaylight\" };
        ok(IsEpicGame(@"\device\harddiskvolume5\games\rocketleague\binaries\win64\rocketleague.exe", dirs) && IsEpicGame(@"\device\harddiskvolume2\program files\epic games\fortnite\x.exe", new string[0])
           && !IsEpicGame(@"\device\harddiskvolume5\games\riot games\valorant\live\valorant.exe", dirs), "P5: Rocket League em D:\\Games\\rocketleague é jogo da Epic (pelos manifestos); Valorant não");
        var real = EpicInstallDirs();
        ok(real.Length == 0 || real.All(d => d.StartsWith(@"\") && d.EndsWith(@"\")), "P5: manifestos da Epic lidos: " + (real.Length == 0 ? "nenhum" : string.Join(" ", real)));
        ok(!Regrew(300L << 20, 260L << 20) && Regrew(400L << 20, 260L << 20), "P5: após alt-tab só recomprime quem cresceu mais de 64 MB");
        var jf = Path.Combine(Path.GetTempPath(), "omega-ram-selftest-frozen.txt"); if (File.Exists(jf)) File.Delete(jf);
        var victim = Process.Start(new ProcessStartInfo("ping.exe", "-n 120 127.0.0.1") { CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true });
        try
        {
            System.Threading.Thread.Sleep(300);
            bool froze = FreezeOne(victim.Id, true, jf); victim.Refresh(); bool sus = AllSuspended(victim);
            File.AppendAllText(jf, victim.Id + "|12345" + Environment.NewLine + "lixo" + Environment.NewLine);   // reused PID + junk: ignored
            int back = ThawJournal(jf); victim.Refresh();
            ok(froze && sus && back == 1 && !AllSuspended(victim) && !File.Exists(jf), "P5: congela, anota no diário e o diário descongela (PID reaproveitado e linha inválida ignorados)");
        }
        finally { try { victim.Kill(); } catch { } victim.Dispose(); }
    }
}
