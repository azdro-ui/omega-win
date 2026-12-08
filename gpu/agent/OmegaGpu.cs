// Omega GPU layer — runs next to the official NVIDIA driver, never inside it.
// Interfaces: NVML (nvml.dll) for telemetry, NVAPI Driver Settings (nvapi64.dll, ids from github.com/NVIDIA/nvapi, MIT)
// for the driver's profile database. No driver file is touched, nothing is patched, no clock/voltage is ever written.
//
//   omega-gpu.exe --watch          background layer (logon task): driver watcher, game sessions, rules, telemetry, guardian
//   omega-gpu.exe --status         driver, capabilities, rules, last sessions
//   omega-gpu.exe --backup         full driver-settings backup (official NvAPI_DRS_SaveSettingsToFile)
//   omega-gpu.exe --restore [file] load a backup back into the driver (default: newest) — needs admin
//   omega-gpu.exe --rule <name> on|off
//   omega-gpu.exe --vrr | --vrr-apply | --vrr-revert   VRR state / sync preset by hand
//   omega-gpu.exe --exp <name> <game.exe> on|off       per-game experiment (journaled, guardian-protected); --exp list
//   omega-gpu.exe --selftest
// State: %USERPROFILE%\.omega\gpu\  (log.txt, state.txt, sessions\, backups\, rules.txt)
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Diagnostics.Eventing.Reader;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

static class OmegaGpu
{
    // %USERPROFILE%\.omega\gpu, not AppData: packaged apps (MSIX) get a virtualized AppData, so a tool started from one
    // would read/write a private copy while the logon task uses the real folder (2026-11-27: log lines "vanished").
    static readonly string Home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), @".omega\gpu");
    static readonly CultureInfo Inv = CultureInfo.InvariantCulture;

    static int Main(string[] args)
    {
        Directory.CreateDirectory(Home); Directory.CreateDirectory(Path.Combine(Home, "sessions")); Directory.CreateDirectory(Path.Combine(Home, "backups"));
        string cmd = args.Length > 0 ? args[0] : "--status";
        try
        {
            if (cmd == "--watch") return Watch();
            if (cmd == "--status") return Status();
            if (cmd == "--backup") { string f = Backup("manual"); Console.WriteLine(f ?? "falhou (veja log.txt)"); return f == null ? 1 : 0; }
            if (cmd == "--restore") return Restore(args.Length > 1 ? args[1] : null) ? 0 : 1;
            if (cmd == "--rule" && args.Length > 2) { SetRule(args[1], args[2] == "on"); Console.WriteLine(args[1] + " = " + (RuleOn(args[1]) ? "on" : "off")); return 0; }
            if (cmd == "--selftest") return SelfTest();
            if (cmd == "--vrr") { int b = Drs.VrrBits(); Console.WriteLine(string.Format("VRR: possível={0} ligado={1} pedido={2} emModoVRR={3} | monitor {4} Hz | preset aplicado: {5}", (b >> 1) & 1, b & 1, (b >> 2) & 1, (b >> 4) & 1, RefreshHz(), File.Exists(VrrLedger) ? "sim" : "não")); return 0; }
            if (cmd == "--exp" && args.Length > 1 && args[1] == "list") { foreach (var l in ExpLines()) Console.WriteLine(l); return 0; }
            if (cmd == "--exp" && args.Length > 3) { return (args[3] == "on" ? ExpApply(args[1], args[2]) : ExpRevert(args[1], args[2], "manual")) ? 0 : 1; }
            if (cmd == "--vrr-apply") { VrrApply("manual"); return File.Exists(VrrLedger) ? 0 : 1; }
            if (cmd == "--vrr-revert") { VrrRevert("manual"); return File.Exists(VrrLedger) ? 1 : 0; }
            Console.WriteLine("uso: --watch | --status | --backup | --restore [arquivo] | --rule <nome> on|off | --selftest");
            return 2;
        }
        catch (Exception e) { Log("ERRO " + cmd + ": " + e.Message); Console.WriteLine(e.Message); return 1; }
    }

    // ------------------------------------------------------------------ log / state
    static readonly object LogLock = new object();
    static void Log(string line)
    {
        lock (LogLock)
        {
            var f = Path.Combine(Home, "log.txt");
            try
            {
                if (File.Exists(f) && new FileInfo(f).Length > 1 << 20) { File.Copy(f, f + ".1", true); File.Delete(f); }
                File.AppendAllText(f, DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss ") + line + Environment.NewLine);
            }
            catch (Exception e) { try { File.AppendAllText(Path.Combine(Home, "log-error.txt"), DateTime.Now.ToString("s") + " " + e.GetType().Name + ": " + e.Message + " | " + line + Environment.NewLine); } catch { } }
        }
    }
    static Dictionary<string, string> ReadKv(string name)
    {
        var d = new Dictionary<string, string>();
        var f = Path.Combine(Home, name);
        if (File.Exists(f)) foreach (var l in File.ReadAllLines(f)) { int i = l.IndexOf('='); if (i > 0) d[l.Substring(0, i)] = l.Substring(i + 1); }
        return d;
    }
    static void WriteKv(string name, Dictionary<string, string> d)
    {
        var f = Path.Combine(Home, name);
        File.WriteAllLines(f + ".tmp", d.Select(kv => kv.Key + "=" + kv.Value).ToArray());
        if (File.Exists(f)) File.Delete(f);
        File.Move(f + ".tmp", f);
    }
    // rules default ON; rules.txt holds explicit choices
    static bool RuleOn(string rule) { string v; return !ReadKv("rules.txt").TryGetValue(rule, out v) || v != "off"; }
    static void SetRule(string rule, bool on) { var d = ReadKv("rules.txt"); d[rule] = on ? "on" : "off"; WriteKv("rules.txt", d); Log("regra " + rule + " -> " + (on ? "on" : "off")); }

    // ------------------------------------------------------------------ NVML
    static class Nvml
    {
        const string L = "nvml.dll";
        [DllImport(L)] public static extern int nvmlInit_v2();
        [DllImport(L)] public static extern int nvmlShutdown();
        [DllImport(L)] public static extern int nvmlSystemGetDriverVersion(StringBuilder v, uint len);
        [DllImport(L)] public static extern int nvmlDeviceGetHandleByIndex_v2(uint i, out IntPtr d);
        [DllImport(L)] public static extern int nvmlDeviceGetName(IntPtr d, StringBuilder n, uint len);
        [DllImport(L)] public static extern int nvmlDeviceGetTemperature(IntPtr d, int s, out uint t);
        [DllImport(L)] public static extern int nvmlDeviceGetPowerUsage(IntPtr d, out uint mw);
        [DllImport(L)] public static extern int nvmlDeviceGetEnforcedPowerLimit(IntPtr d, out uint mw);
        [DllImport(L)] public static extern int nvmlDeviceGetClockInfo(IntPtr d, int type, out uint mhz);
        [DllImport(L)] public static extern int nvmlDeviceGetCurrentClocksEventReasons(IntPtr d, out ulong r);
        [DllImport(L)] public static extern int nvmlDeviceGetCurrPcieLinkGeneration(IntPtr d, out uint g);
        [StructLayout(LayoutKind.Sequential)] public struct Util { public uint gpu, mem; }
        [DllImport(L)] public static extern int nvmlDeviceGetUtilizationRates(IntPtr d, out Util u);
        [StructLayout(LayoutKind.Sequential)] public struct Mem { public ulong total, free, used; }
        [DllImport(L)] public static extern int nvmlDeviceGetMemoryInfo(IntPtr d, out Mem m);
    }
    static IntPtr gpu = IntPtr.Zero;
    static bool NvmlUp()
    {
        if (gpu != IntPtr.Zero) return true;
        try { if (Nvml.nvmlInit_v2() != 0) return false; return Nvml.nvmlDeviceGetHandleByIndex_v2(0, out gpu) == 0; } catch { return false; }
    }
    static string DriverVersion()
    {
        try { if (!NvmlUp()) return null; var sb = new StringBuilder(96); return Nvml.nvmlSystemGetDriverVersion(sb, 96) == 0 ? sb.ToString() : null; } catch { return null; }
    }

    // ------------------------------------------------------------------ NVAPI DRS (official interface ids)
    static class Drs
    {
        [DllImport("nvapi64.dll", EntryPoint = "nvapi_QueryInterface")] static extern IntPtr Q(uint id);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int D0();
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DOutPtr(out IntPtr s);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DS(IntPtr s);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DSStr(IntPtr s, [MarshalAs(UnmanagedType.LPWStr)] string path);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DSOutPtr(IntPtr s, out IntPtr p);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DGet(IntPtr s, IntPtr prof, uint id, byte[] setting);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DNum(IntPtr s, out uint n);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DSet(IntPtr s, IntPtr prof, byte[] setting);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DRestoreOne(IntPtr s, IntPtr prof, uint id);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DEnumGpus([Out] IntPtr[] h, out uint n);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DIds(IntPtr gpu, byte[] ids, ref uint n, uint flags);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DVrr(uint displayId, byte[] info);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DFindApp(IntPtr s, [MarshalAs(UnmanagedType.LPWStr)] string app, out IntPtr prof, byte[] application);
        public static IntPtr FindApp(IntPtr s, string exe) { var a = new byte[16392]; BitConverter.GetBytes((uint)(16392 | (2 << 16))).CopyTo(a, 0); IntPtr p; return F<DFindApp>(0xeee566b2)(s, exe, out p, a) == 0 ? p : IntPtr.Zero; }
        static T F<T>(uint id) where T : class { var p = Q(id); if (p == IntPtr.Zero) throw new Exception("NVAPI 0x" + id.ToString("X8") + " indisponível"); return (T)(object)Marshal.GetDelegateForFunctionPointer(p, typeof(T)); }
        public const int SettingSize = 12320; public const uint SettingVer = SettingSize | (1u << 16);
        public static IntPtr Open()
        {
            int rc = F<D0>(0x0150e828)(); if (rc != 0) throw new Exception("NvAPI_Initialize " + rc);
            IntPtr s; rc = F<DOutPtr>(0x0694d52e)(out s); if (rc != 0) throw new Exception("DRS_CreateSession " + rc);
            rc = F<DS>(0x375dbd6b)(s); if (rc != 0) { Close(s); throw new Exception("DRS_LoadSettings " + rc); }
            return s;
        }
        public static void Close(IntPtr s) { try { F<DS>(0xdad9cff8)(s); } catch { } }
        public static int SaveToFile(IntPtr s, string path) { return F<DSStr>(0x2be25df8)(s, path); }
        public static int LoadFromFileAndCommit(IntPtr s, string path) { int rc = F<DSStr>(0xd3ede889)(s, path); return rc != 0 ? rc : F<DS>(0xfcbc7e14)(s); }
        public static uint NumProfiles(IntPtr s) { uint n; int rc = F<DNum>(0x1dae4fbc)(s, out n); if (rc != 0) throw new Exception("DRS_GetNumProfiles " + rc); return n; }
        public static IntPtr Base(IntPtr s) { IntPtr p; int rc = F<DSOutPtr>(0xda8466a0)(s, out p); if (rc != 0) throw new Exception("DRS_GetBaseProfile " + rc); return p; }
        public static IntPtr Global(IntPtr s) { IntPtr p; int rc = F<DSOutPtr>(0x617bff9f)(s, out p); if (rc != 0) throw new Exception("DRS_GetCurrentGlobalProfile " + rc); return p; }
        // DWORD stored on this very profile, or null when the value is inherited / the driver default
        public static uint? Own(IntPtr s, IntPtr prof, uint id)
        {
            var b = new byte[SettingSize]; BitConverter.GetBytes(SettingVer).CopyTo(b, 0);
            if (F<DGet>(0x73bf8338)(s, prof, id, b) != 0) return null;
            return BitConverter.ToUInt32(b, 4108) == 0 ? BitConverter.ToUInt32(b, 8220) : (uint?)null;   // settingLocation 0 = this profile
        }
        public static int SetDword(IntPtr s, IntPtr prof, uint id, uint v)
        {
            var b = new byte[SettingSize]; BitConverter.GetBytes(SettingVer).CopyTo(b, 0);
            BitConverter.GetBytes(id).CopyTo(b, 4100); BitConverter.GetBytes(v).CopyTo(b, 8220);    // type 0 = DWORD
            return F<DSet>(0x577dd202)(s, prof, b);
        }
        public static int RestoreDefault(IntPtr s, IntPtr prof, uint id) { return F<DRestoreOne>(0x53f0381e)(s, prof, id); }
        public static int Commit(IntPtr s) { return F<DS>(0xfcbc7e14)(s); }
        // VRR of the first active display (NvAPI_Disp_GetVRRInfo): bit0 enabled, bit1 possible, bit2 requested, bit4 in VRR mode; -1 on error
        public static int VrrBits()
        {
            try
            {
                if (F<D0>(0x0150e828)() != 0) return -1;
                var h = new IntPtr[64]; uint ng; if (F<DEnumGpus>(0xe5ac921f)(h, out ng) != 0 || ng == 0) return -1;
                const int Sz = 16; uint n = 8; var ids = new byte[Sz * 8];
                for (int i = 0; i < 8; i++) BitConverter.GetBytes((uint)(Sz | (3 << 16))).CopyTo(ids, i * Sz);   // NV_GPU_DISPLAYIDS_VER2
                if (F<DIds>(0x0078dba2)(h[0], ids, ref n, 0) != 0) return -1;
                for (int i = 0; i < n; i++)
                {
                    if (((BitConverter.ToUInt32(ids, i * Sz + 12) >> 2) & 1) == 0) continue;            // isActive
                    var v = new byte[24]; BitConverter.GetBytes((uint)(24 | (1 << 16))).CopyTo(v, 0); // NV_GET_VRR_INFO_VER1
                    return F<DVrr>(0xdf8fda57)(BitConverter.ToUInt32(ids, i * Sz + 8), v) == 0 ? (int)(BitConverter.ToUInt32(v, 4) & 0x1F) : -1;
                }
                return -1;
            }
            catch { return -1; }
        }
        // 0 = readable (set), -160 = not set (driver default); anything else = incompatible
        public static int Probe(IntPtr s, IntPtr prof, uint id) { var b = new byte[SettingSize]; BitConverter.GetBytes(SettingVer).CopyTo(b, 0); return F<DGet>(0x73bf8338)(s, prof, id, b); }
    }
    // settings the layer may manage; validated against every new driver before any use
    static readonly KeyValuePair<string, uint>[] Managed = {
        new KeyValuePair<string, uint>("PowerMode", 0x1057EB71), new KeyValuePair<string, uint>("VSync", 0x00A879CF),
        new KeyValuePair<string, uint>("MaxPreRendered", 0x007BA09E), new KeyValuePair<string, uint>("FpsLimiter", 0x10835002),
        new KeyValuePair<string, uint>("ShaderCache", 0x00198FFF), new KeyValuePair<string, uint>("ShaderCacheMaxSize", 0x00AC8497),
        new KeyValuePair<string, uint>("GSyncGlobal", 0x1194F158) };

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettings(string dev, int mode, byte[] devmode);
    static int RefreshHz() { var dm = new byte[220]; BitConverter.GetBytes((ushort)220).CopyTo(dm, 68); return EnumDisplaySettings(null, -1, dm) ? BitConverter.ToInt32(dm, 184) : 0; } // DEVMODEW.dmDisplayFrequency

    // ---- events for the Omega island (the widgets' agent tails this file and forwards each line)
    static void Emit(string level, string title, string sub)
    {
        try
        {
            var f = Path.Combine(Home, "events.jsonl");
            if (File.Exists(f) && new FileInfo(f).Length > 65536) File.Delete(f);
            File.AppendAllText(f, "{\"type\":\"gpu\",\"level\":\"" + J(level) + "\",\"title\":\"" + J(title) + "\",\"sub\":\"" + J(sub) + "\"}\n");
        }
        catch { }
    }
    static string J(string v) { return (v ?? "").Replace("\\", "\\\\").Replace("\"", "'").Replace("\r", " ").Replace("\n", " "); }

    // ---- rule "vrr-sync": with VRR confirmed by the driver, VSync forced in the driver + FPS cap at refresh-3, so frames
    // never leave the VRR window (tear-free, no VSync queue latency). Only applied when NvAPI reports VRR possible during a
    // game; previous values journaled in vrr-ledger.txt; reverted if VRR stays absent for 2 sessions or the guardian fires.
    const uint VSyncId = 0x00A879CF, VSyncForceOn = 0x47814940, FrlId = 0x10835002;
    static string VrrLedger { get { return Path.Combine(Home, "vrr-ledger.txt"); } }
    static void VrrApply(string why)
    {
        if (File.Exists(VrrLedger)) return;
        int hz = RefreshHz(); if (hz < 100) { Log("vrr-sync: monitor a " + hz + " Hz, preset não se aplica"); return; }
        uint cap = (uint)(hz - 3);
        Backup("pre-vrr");
        IntPtr s = IntPtr.Zero;
        try
        {
            s = Drs.Open(); var g = Drs.Global(s);
            uint? v0 = Drs.Own(s, g, VSyncId), f0 = Drs.Own(s, g, FrlId);
            int a = Drs.SetDword(s, g, VSyncId, VSyncForceOn), b = Drs.SetDword(s, g, FrlId, cap);
            if (a != 0 || b != 0) { Log("vrr-sync: escrita recusada (VSync rc=" + a + ", FPS rc=" + b + "); nada foi gravado"); return; } // closing without commit discards
            int c = Drs.Commit(s); if (c != 0) { Log("vrr-sync: commit rc=" + c + "; nada foi gravado"); return; }
            File.WriteAllLines(VrrLedger, new[] { "at=" + DateTime.Now.ToString("s", Inv), "VSync=" + (v0.HasValue ? v0.Value.ToString("X8") : "default"), "FpsLimiter=" + (f0.HasValue ? f0.Value.ToString("X8") : "default"), "cap=" + cap });
            Log("regra vrr-sync aplicada (" + why + "): VSync forçado no driver + limite de " + cap + " FPS");
            Emit("info", "G-SYNC ativo", "VSync no driver + limite de " + cap + " FPS: imagem lisa, sem rasgo");
        }
        catch (Exception e) { Log("vrr-sync: " + e.Message); }
        finally { if (s != IntPtr.Zero) Drs.Close(s); }
    }
    static void VrrRevert(string why)
    {
        if (!File.Exists(VrrLedger)) return;
        var kv = ReadKv("vrr-ledger.txt"); IntPtr s = IntPtr.Zero;
        try
        {
            s = Drs.Open(); var g = Drs.Global(s);
            foreach (var pr in new[] { new KeyValuePair<string, uint>("VSync", VSyncId), new KeyValuePair<string, uint>("FpsLimiter", FrlId) })
            {
                string old; kv.TryGetValue(pr.Key, out old);
                int rc = old == null || old == "default" ? Drs.RestoreDefault(s, g, pr.Value) : Drs.SetDword(s, g, pr.Value, uint.Parse(old, NumberStyles.HexNumber));
                if (rc != 0 && rc != -160) Log("vrr-sync: reverter " + pr.Key + " rc=" + rc);
            }
            int c = Drs.Commit(s); if (c != 0) { Log("vrr-sync: commit da reversão rc=" + c); return; }
            File.Delete(VrrLedger);
            Log("regra vrr-sync revertida (" + why + ")");
            Emit("warn", "Ajuste de G-SYNC desfeito", why);
        }
        catch (Exception e) { Log("vrr-sync revert: " + e.Message); }
        finally { if (s != IntPtr.Zero) Drs.Close(s); }
    }


    // ---- per-game experiments: one DRS value on one game's profile, journaled in experiments.txt (name|exe|id|old|at)
    // "rbar": Resizable BAR on (0x000F00BA = 1), the value NVIDIA's own profiles use for whitelisted games (Cyberpunk 2077,
    // Forza Horizon 5/6, Horizon Zero Dawn). Takes effect the next time the game starts. Kept only if measured better.
    static readonly Dictionary<string, KeyValuePair<uint, uint>> Experiments = new Dictionary<string, KeyValuePair<uint, uint>> {
        { "rbar", new KeyValuePair<uint, uint>(0x000F00BA, 1) } };
    static string ExpFile { get { return Path.Combine(Home, "experiments.txt"); } }
    static string[] ExpLines() { return File.Exists(ExpFile) ? File.ReadAllLines(ExpFile).Where(l => l.Trim() != "").ToArray() : new string[0]; }
    static bool ExpApply(string name, string exe)
    {
        KeyValuePair<uint, uint> e;
        if (!Experiments.TryGetValue(name, out e)) { Console.WriteLine("experimento desconhecido: " + name); return false; }
        exe = exe.ToLowerInvariant();
        if (ExpLines().Any(l => l.StartsWith(name + "|" + exe + "|"))) { Console.WriteLine("já ativo"); return true; }
        Backup("pre-exp-" + name);
        IntPtr s = IntPtr.Zero;
        try
        {
            s = Drs.Open(); var prof = Drs.FindApp(s, exe);
            if (prof == IntPtr.Zero) { Console.WriteLine("o driver não tem perfil para " + exe); return false; }
            uint? old = Drs.Own(s, prof, e.Key);
            int a = Drs.SetDword(s, prof, e.Key, e.Value);
            if (a == -137) { Console.WriteLine("perfis de jogos exigem administrador: rode este comando elevado (UAC)"); Log("exp " + name + ": sem privilégio de admin"); return false; }
            if (a != 0) { Log("exp " + name + ": escrita rc=" + a); Console.WriteLine("escrita recusada rc=" + a); return false; }
            int c = Drs.Commit(s); if (c != 0) { Log("exp " + name + ": commit rc=" + c); return false; }
            File.AppendAllText(ExpFile, string.Join("|", new[] { name, exe, e.Key.ToString("X8"), old.HasValue ? old.Value.ToString("X8") : "default", DateTime.Now.ToString("s", Inv) }) + Environment.NewLine);
            Log("experimento " + name + " ligado em " + exe + " (vale na próxima abertura do jogo)");
            Emit("info", "Experimento " + name + " ligado", Path.GetFileNameWithoutExtension(exe) + " · vale na próxima vez que o jogo abrir");
            Console.WriteLine("ok"); return true;
        }
        catch (Exception x) { Log("exp " + name + ": " + x.Message); Console.WriteLine(x.Message); return false; }
        finally { if (s != IntPtr.Zero) Drs.Close(s); }
    }
    static bool ExpRevert(string name, string exe, string why)
    {
        exe = exe.ToLowerInvariant();
        var lines = ExpLines().ToList(); var line = lines.FirstOrDefault(l => l.StartsWith(name + "|" + exe + "|"));
        if (line == null) { Console.WriteLine("não está ativo"); return true; }
        var f = line.Split('|'); uint id = uint.Parse(f[2], NumberStyles.HexNumber);
        IntPtr s = IntPtr.Zero;
        try
        {
            s = Drs.Open(); var prof = Drs.FindApp(s, exe);
            if (prof != IntPtr.Zero)
            {
                int rc = f[3] == "default" ? Drs.RestoreDefault(s, prof, id) : Drs.SetDword(s, prof, id, uint.Parse(f[3], NumberStyles.HexNumber));
                if (rc == -137)
                {   // the layer runs without admin: it can't undo a per-game change by itself, so it asks the user (island)
                    Log("exp " + name + ": reverter exige admin (" + why + ")");
                    Emit("error", "Experimento " + name + " suspeito", Path.GetFileNameWithoutExtension(exe) + " · " + why + " · peça para desfazer (precisa de UAC)");
                    Console.WriteLine("desfazer exige administrador: rode elevado"); return false;
                }
                if (rc != 0 && rc != -160) { Log("exp " + name + ": reverter rc=" + rc); return false; }
                int c = Drs.Commit(s); if (c != 0) { Log("exp " + name + ": commit rc=" + c); return false; }
            }
            lines.Remove(line); File.WriteAllLines(ExpFile, lines.ToArray());
            Log("experimento " + name + " desligado em " + exe + " (" + why + ")");
            Emit(why == "manual" ? "info" : "warn", "Experimento " + name + " desligado", Path.GetFileNameWithoutExtension(exe) + " · " + why);
            Console.WriteLine("ok"); return true;
        }
        catch (Exception x) { Log("exp " + name + ": " + x.Message); return false; }
        finally { if (s != IntPtr.Zero) Drs.Close(s); }
    }

    static string Backup(string why)
    {
        IntPtr s = IntPtr.Zero;
        try
        {
            s = Drs.Open();
            var f = Path.Combine(Home, "backups", string.Format("drs-{0}-{1:yyyyMMdd-HHmmss}-{2}.nvx", DriverVersion() ?? "x", DateTime.Now, why));
            int rc = Drs.SaveToFile(s, f);
            if (rc != 0 || !File.Exists(f)) { Log("backup falhou rc=" + rc); return null; }
            // keep the 12 newest backups; "-original"/"-inicial" (the state before the layer ever acted) are never pruned
            foreach (var old in new DirectoryInfo(Path.Combine(Home, "backups")).GetFiles("drs-*.nvx").Where(x => !x.Name.Contains("-original") && !x.Name.Contains("-inicial")).OrderByDescending(x => x.LastWriteTime).Skip(12)) try { old.Delete(); } catch { }
            Log("backup " + why + " -> " + Path.GetFileName(f) + " (" + new FileInfo(f).Length / 1024 + " KB)");
            return f;
        }
        catch (Exception e) { Log("backup falhou: " + e.Message); return null; }
        finally { if (s != IntPtr.Zero) Drs.Close(s); }
    }
    static bool Restore(string file)
    {
        if (file == null) { var n = new DirectoryInfo(Path.Combine(Home, "backups")).GetFiles("drs-*.nvx").OrderByDescending(x => x.LastWriteTime).FirstOrDefault(); file = n == null ? null : n.FullName; }
        if (file == null || !File.Exists(file)) { Console.WriteLine("nenhum backup"); return false; }
        IntPtr s = IntPtr.Zero;
        try
        {
            s = Drs.Open();
            int rc = Drs.LoadFromFileAndCommit(s, file);
            Log("restore " + Path.GetFileName(file) + " rc=" + rc); Console.WriteLine("restore rc=" + rc + (rc == 0 ? " (ok)" : " (precisa de admin?)"));
            return rc == 0;
        }
        catch (Exception e) { Log("restore falhou: " + e.Message); Console.WriteLine(e.Message); return false; }
        finally { if (s != IntPtr.Zero) Drs.Close(s); }
    }

    // ------------------------------------------------------------------ capability validation (per driver version)
    static string Capabilities()
    {
        var parts = new List<string>();
        parts.Add("nvml=" + (NvmlUp() ? "ok" : "falhou"));
        IntPtr s = IntPtr.Zero;
        try
        {
            s = Drs.Open(); var b = Drs.Base(s);
            parts.Add("drs=ok(" + Drs.NumProfiles(s) + " perfis)");
            foreach (var m in Managed) { int rc = Drs.Probe(s, b, m.Value); parts.Add(m.Key + "=" + (rc == 0 || rc == -160 ? "ok" : "incompat(" + rc + ")")); }
        }
        catch (Exception e) { parts.Add("drs=falhou(" + e.Message + ")"); }
        finally { if (s != IntPtr.Zero) Drs.Close(s); }
        return string.Join(" ", parts.ToArray());
    }
    static void CheckDriver()
    {
        var st = ReadKv("state.txt");
        var ver = DriverVersion() ?? "desconhecido";
        string known; st.TryGetValue("driver", out known);
        if (known == ver && st.ContainsKey("caps")) return;
        Log(known == null ? "driver detectado: " + ver : "DRIVER ATUALIZADO: " + known + " -> " + ver + " (cache de shaders foi zerado; jogos vão recompilar na 1ª vez)");
        if (known != null) Emit("info", "Driver NVIDIA atualizado", known + " → " + ver + " · a 1ª partida de cada jogo pode travar (cache de shaders zerado)");
        var caps = Capabilities();
        Log("revalidação: " + caps);
        Backup(known == null ? "inicial" : "pos-driver-" + ver);
        st["driver"] = ver; st["caps"] = caps; st["capsAt"] = DateTime.Now.ToString("s", Inv);
        st["drsUsable"] = caps.Contains("drs=ok") && !caps.Contains("incompat") ? "yes" : "no";   // DRS rules stay suspended when "no"
        WriteKv("state.txt", st);
    }

    // ------------------------------------------------------------------ game detection (no handle ever opened on the game)
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [StructLayout(LayoutKind.Sequential)] struct UNICODE_STRING { public ushort Length, MaximumLength; public IntPtr Buffer; }
    [StructLayout(LayoutKind.Sequential)] struct SYSTEM_PROCESS_ID_INFORMATION { public IntPtr ProcessId; public UNICODE_STRING ImageName; }
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int cls, ref SYSTEM_PROCESS_ID_INFORMATION info, int len, out int ret);
    static string ImagePath(uint pid)
    {
        var buf = Marshal.AllocHGlobal(2048);
        try
        {
            var info = new SYSTEM_PROCESS_ID_INFORMATION { ProcessId = (IntPtr)pid }; info.ImageName.MaximumLength = 2048; info.ImageName.Buffer = buf; int ret;
            return NtQuerySystemInformation(0x58, ref info, Marshal.SizeOf(info), out ret) == 0 && info.ImageName.Length > 0 ? Marshal.PtrToStringUni(buf, info.ImageName.Length / 2).ToLowerInvariant() : "";
        }
        finally { Marshal.FreeHGlobal(buf); }
    }
    static readonly string[] GameDirs = { @"\steamapps\common\", @"\epic games\", @"\riot games\", @"\xboxgames\", @"\gog galaxy\games\", @"\ubisoft game launcher\games\", @"\ea games\", @"\games\" };
    static readonly string[] LauncherDirs = { @"\riot client\", @"\epic games\launcher\", @"\epic online services\", @"\wallpaper_engine\", @"\battle.net\", @"\minecraft launcher\" };
    public static bool IsGamePath(string p) { return p != "" && GameDirs.Any(g => p.Contains(g)) && !LauncherDirs.Any(l => p.Contains(l)); }
    static string ForegroundGame(out uint pid)
    {
        GetWindowThreadProcessId(GetForegroundWindow(), out pid);
        if (pid == 0) return null;
        var p = ImagePath(pid);
        return IsGamePath(p) ? Path.GetFileName(p) : null;
    }

    // ------------------------------------------------------------------ rule: Game Bar presence writer
    // Measured 2026-11-27 (The Last of Us Part I, 5 runs): without GameBarPresenceWriter avg FPS +8 %, 0.1 % low +16 %,
    // stutters -35 %. Windows starts it when a game launches; it only publishes "playing X" to the Xbox profile.
    static int KillPresenceWriter()
    {
        int n = 0;
        foreach (var p in Process.GetProcessesByName("GameBarPresenceWriter")) { try { p.Kill(); n++; } catch { } finally { p.Dispose(); } }
        return n;
    }

    // ------------------------------------------------------------------ telemetry of a game session (1 sample / 2 s)
    class Session
    {
        public string Game; public DateTime Start; public int Samples, PowerCap, Thermal, VramHigh, PresenceKills;
        public double ClockSum, PowerSum, PowerMax, TempMax, UtilSum; public ulong VramMax, VramTotal; public uint PcieMin = 99;
        public bool VrrSeen; public int VrrChecks;
    }
    static void Sample(Session s)
    {
        if (!NvmlUp()) return;
        uint v, t, p, g; ulong r; Nvml.Util u; Nvml.Mem m;
        Nvml.nvmlDeviceGetClockInfo(gpu, 0, out v); Nvml.nvmlDeviceGetTemperature(gpu, 0, out t); Nvml.nvmlDeviceGetPowerUsage(gpu, out p);
        Nvml.nvmlDeviceGetUtilizationRates(gpu, out u); Nvml.nvmlDeviceGetCurrentClocksEventReasons(gpu, out r); Nvml.nvmlDeviceGetMemoryInfo(gpu, out m);
        Nvml.nvmlDeviceGetCurrPcieLinkGeneration(gpu, out g);
        s.Samples++; s.ClockSum += v; s.PowerSum += p / 1000.0; s.PowerMax = Math.Max(s.PowerMax, p / 1000.0); s.TempMax = Math.Max(s.TempMax, t); s.UtilSum += u.gpu;
        if ((r & 0x4) != 0) s.PowerCap++; if ((r & 0x60) != 0) s.Thermal++;
        s.VramMax = Math.Max(s.VramMax, m.used); s.VramTotal = m.total; if (m.total > 0 && m.used * 100 / m.total >= 95) s.VramHigh++;
        if (u.gpu > 50) s.PcieMin = Math.Min(s.PcieMin, g);
    }
    static void EndSession(Session s)
    {
        if (s.Samples < 5) return;
        double n = s.Samples; var warn = new List<string>();
        if (s.VramHigh / n > 0.10) warn.Add("VRAM >= 95% em " + (int)(100 * s.VramHigh / n) + "% do tempo: texturas/resolução acima dos 8 GB (risco de travadas)");
        if (s.PowerCap / n > 0.25) warn.Add("limite de energia em " + (int)(100 * s.PowerCap / n) + "% do tempo");
        if (s.Thermal / n > 0.05) warn.Add("limite térmico em " + (int)(100 * s.Thermal / n) + "% do tempo");
        if (s.PcieMin < 4 && s.PcieMin != 99) warn.Add("PCIe caiu para Gen" + s.PcieMin + " sob carga");
        if (s.VramHigh / n > 0.10) Emit("warn", "VRAM no limite em " + Path.GetFileNameWithoutExtension(s.Game), (int)(100 * s.VramHigh / n) + "% do tempo acima de 95% dos 8 GB · baixe as texturas");
        // VRR absent for 2 sessions in a row (monitor swapped, G-SYNC turned off): undo the sync preset
        if (s.VrrChecks >= 3)
        {
            var st = ReadKv("state.txt"); string m; int miss = st.TryGetValue("vrrMiss", out m) ? int.Parse(m) : 0;
            miss = s.VrrSeen ? 0 : miss + 1; st["vrrMiss"] = miss.ToString(); WriteKv("state.txt", st);
            if (miss >= 2) VrrRevert("o VRR não apareceu em 2 sessões seguidas");
        }
        var line = string.Format(Inv, "{{\"game\":\"{0}\",\"start\":\"{1:s}\",\"minutes\":{2:F1},\"clockMHz\":{3:F0},\"powerW\":{4:F1},\"powerMaxW\":{5:F1},\"tempMaxC\":{6:F0},\"gpuUtil\":{7:F0},\"vramMaxMB\":{8},\"vramTotalMB\":{9},\"presenceKills\":{10},\"warnings\":[{11}]}}",
            s.Game, s.Start, (DateTime.Now - s.Start).TotalMinutes, s.ClockSum / n, s.PowerSum / n, s.PowerMax, s.TempMax, s.UtilSum / n, s.VramMax >> 20, s.VramTotal >> 20, s.PresenceKills,
            string.Join(",", warn.Select(w => "\"" + w.Replace("\"", "'") + "\"").ToArray()));
        File.WriteAllText(Path.Combine(Home, "sessions", string.Format("{0:yyyyMMdd-HHmmss}-{1}.json", s.Start, s.Game)), line);
        Log("sessão " + s.Game + " " + ((int)(DateTime.Now - s.Start).TotalMinutes) + " min: " + (warn.Count == 0 ? "sem alertas" : string.Join(" | ", warn.ToArray())));
        foreach (var old in new DirectoryInfo(Path.Combine(Home, "sessions")).GetFiles("*.json").OrderByDescending(x => x.LastWriteTime).Skip(60)) try { old.Delete(); } catch { }
    }

    // ------------------------------------------------------------------ stability guardian
    // Watches for driver resets (Display 4101, nvlddmkm) and game crashes (Application Error 1000). The only driver
    // change the layer makes (rule vrr-sync) is journaled with its previous values and undone here when something breaks.
    static DateTime guardSince = DateTime.Now;
    static void Guard()
    {
        var since = guardSince; guardSince = DateTime.Now;
        var hits = new List<string>();
        string t = since.ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ", Inv);
        hits.AddRange(Query("System", "*[System[((Provider[@Name='Display'] and EventID=4101) or (Provider[@Name='nvlddmkm'] and (Level=1 or Level=2))) and TimeCreated[@SystemTime>='" + t + "']]]", "driver"));
        hits.AddRange(Query("Application", "*[System[Provider[@Name='Application Error'] and EventID=1000 and TimeCreated[@SystemTime>='" + t + "']]]", "crash"));
        foreach (var h in hits) Log("GUARDIÃO: " + h);
        if (hits.Count == 0) return;
        foreach (var l in ExpLines())
        {
            var f = l.Split('|');
            if (hits.Any(h => h.StartsWith("driver")) || hits.Any(h => h.StartsWith("crash") && h.ToLowerInvariant().Contains(f[1])))
                ExpRevert(f[0], f[1], "falha detectada depois do experimento");
        }
        if (!File.Exists(VrrLedger)) return;
        // a driver reset, or a crash of a game played since the preset was applied, undoes it and switches the rule off
        bool driverReset = hits.Any(h => h.StartsWith("driver"));
        bool gameCrash = hits.Any(h => h.StartsWith("crash") && recentGames.Any(g => h.ToLowerInvariant().Contains(g)));
        if (driverReset || gameCrash)
        {
            VrrRevert(driverReset ? "o driver reiniciou depois do ajuste" : "um jogo travou depois do ajuste");
            SetRule("vrr-sync", false);
            Emit("error", "Ajuste de G-SYNC desligado", "falha detectada; configurações originais restauradas");
        }
    }
    static readonly HashSet<string> recentGames = new HashSet<string>();
    static List<string> Query(string log, string xpath, string tag)
    {
        var r = new List<string>();
        try
        {
            using (var rd = new EventLogReader(new EventLogQuery(log, PathType.LogName, xpath)))
                for (EventRecord e = rd.ReadEvent(); e != null; e = rd.ReadEvent())
                    using (e) { string msg = ""; try { msg = (e.FormatDescription() ?? "").Replace("\r", " ").Replace("\n", " "); } catch { } r.Add(tag + " " + e.Id + " " + (msg.Length > 160 ? msg.Substring(0, 160) : msg)); }
        }
        catch { }
        return r;
    }

    // ------------------------------------------------------------------ main loop
    static int Watch()
    {
        bool created; var mutex = new Mutex(true, @"Local\OmegaGpuLayer", out created);
        if (!created) { Console.WriteLine("já está rodando"); return 0; }
        Log("camada iniciada (pid " + Process.GetCurrentProcess().Id + ")");
        try { Process.GetCurrentProcess().PriorityClass = ProcessPriorityClass.BelowNormal; } catch { }
        CheckDriver();
        Session s = null; int tick = 0;
        while (true)
        {
            try
            {
                uint pid; var game = ForegroundGame(out pid);
                if (game != null && (s == null || s.Game != game))
                {
                    if (s != null) EndSession(s);
                    s = new Session { Game = game, Start = DateTime.Now };
                    Log("jogo em foco: " + game);
                }
                else if (game == null && s != null && (DateTime.Now - s.Start).TotalSeconds > 10)
                {
                    // the game left the foreground: end only if it really closed (alt-tab keeps the session)
                    var name = Path.GetFileNameWithoutExtension(s.Game);
                    var alive = Process.GetProcessesByName(name); bool running = alive.Length > 0; foreach (var a in alive) a.Dispose();
                    if (!running) { EndSession(s); s = null; }
                }
                if (s != null)
                {
                    if (RuleOn("gamebar-presence")) { int k = KillPresenceWriter(); if (k > 0) { s.PresenceKills += k; Log("regra gamebar-presence: GameBarPresenceWriter encerrado (" + s.Game + ")"); } }
                    if (game != null) Sample(s);
                    if (game != null && tick % 5 == 0)   // every ~10 s with the game in front
                    {
                        recentGames.Add(game.ToLowerInvariant());
                        int vb = Drs.VrrBits();
                        if (vb >= 0) { s.VrrChecks++; if ((vb & 2) != 0) s.VrrSeen = true; }
                        if (s.VrrSeen && RuleOn("vrr-sync") && !File.Exists(VrrLedger) && ReadKv("state.txt").ContainsKey("drsUsable") && ReadKv("state.txt")["drsUsable"] == "yes")
                            VrrApply("VRR confirmado pelo driver em " + game);
                    }
                }
                if (tick % 30 == 0) { CheckDriver(); Guard(); }   // every ~60 s
            }
            catch (Exception e) { Log("laço: " + e.Message); }
            tick++;
            Thread.Sleep(2000);
        }
    }

    static int Status()
    {
        var st = ReadKv("state.txt");
        Console.WriteLine("driver atual: " + (DriverVersion() ?? "?") + " | registrado: " + (st.ContainsKey("driver") ? st["driver"] : "-"));
        Console.WriteLine("capacidades: " + (st.ContainsKey("caps") ? st["caps"] : Capabilities()));
        Console.WriteLine("regras DRS utilizáveis: " + (st.ContainsKey("drsUsable") ? st["drsUsable"] : "?"));
        Console.WriteLine("regra gamebar-presence: " + (RuleOn("gamebar-presence") ? "on" : "off"));
        int vb = Drs.VrrBits();
        Console.WriteLine("regra vrr-sync: " + (RuleOn("vrr-sync") ? "on" : "off") + " | VRR possível=" + ((vb >> 1) & 1) + " ligado=" + (vb & 1) + " | preset aplicado: " + (File.Exists(VrrLedger) ? File.ReadAllText(VrrLedger).Replace(Environment.NewLine, " ") : "não"));
        foreach (var l in ExpLines()) Console.WriteLine("experimento ativo: " + l);
        var b = new DirectoryInfo(Path.Combine(Home, "backups")).GetFiles("drs-*.nvx").OrderByDescending(x => x.LastWriteTime).FirstOrDefault();
        Console.WriteLine("último backup: " + (b == null ? "-" : b.Name));
        foreach (var f in new DirectoryInfo(Path.Combine(Home, "sessions")).GetFiles("*.json").OrderByDescending(x => x.LastWriteTime).Take(3)) Console.WriteLine("sessão: " + File.ReadAllText(f.FullName));
        return 0;
    }

    static int SelfTest()
    {
        int fail = 0;
        Action<bool, string> ok = (c, m) => { Console.WriteLine((c ? "ok   " : "FALHA ") + m); if (!c) fail++; };
        ok(IsGamePath(@"\device\harddiskvolume2\games\the last of us part i\tlou-i.exe"), "jogo em D:\\Games reconhecido");
        ok(IsGamePath(@"\device\x\program files (x86)\steam\steamapps\common\rocket league\rl.exe"), "jogo da Steam reconhecido");
        ok(!IsGamePath(@"\device\x\games\epic games\launcher\portal\binaries\win64\epicgameslauncher.exe"), "launcher da Epic ignorado");
        ok(!IsGamePath(@"\device\x\games\battle.net\battle.net.exe"), "Battle.net ignorado");
        ok(!IsGamePath(@"\device\x\program files\opera\opera.exe"), "navegador ignorado");
        ok(DriverVersion() != null, "NVML responde (driver " + DriverVersion() + ")");
        var caps = Capabilities(); ok(caps.Contains("drs=ok") && !caps.Contains("incompat"), "NVAPI DRS: " + caps);
        ok(Drs.VrrBits() >= 0, "NvAPI_Disp_GetVRRInfo responde");
        ok(RefreshHz() >= 60, "taxa do monitor lida (" + RefreshHz() + " Hz)");
        var tmp = Path.Combine(Path.GetTempPath(), "omega-gpu-selftest.nvx");
        IntPtr s = IntPtr.Zero; try { s = Drs.Open(); ok(Drs.SaveToFile(s, tmp) == 0 && new FileInfo(tmp).Length > 100000, "backup oficial gera arquivo"); } catch (Exception e) { ok(false, "backup: " + e.Message); } finally { if (s != IntPtr.Zero) Drs.Close(s); try { File.Delete(tmp); } catch { } }
        Console.WriteLine(fail == 0 ? "selftest ok" : fail + " falha(s)");
        return fail == 0 ? 0 : 1;
    }
}
