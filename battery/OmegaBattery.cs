// omega-battery: prints wireless peripheral battery levels as JSON, then exits.
// Sources: (1) Windows Bluetooth battery property (classic HFP + BLE GATT), (2) Compx 2.4G receivers (VID 25A7).
// Compx protocol from rajchauhan28/redragon-mouse-linux (MIT): feature 0x08 [cmd] padded to 17 bytes,
// last byte = (0x55 - sum(bytes 0..15)) & 0xFF; reply arrives on input report 0x09.
// Build: build.ps1 (uses the .NET Framework csc that ships with Windows, C# 5).
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

static partial class OmegaBattery   // + Dock.cs (the unified dock)
{
    [StructLayout(LayoutKind.Sequential)] struct DEVPROPKEY { public Guid fmtid; public uint pid; public DEVPROPKEY(string g, uint p) { fmtid = new Guid(g); pid = p; } }
    [StructLayout(LayoutKind.Sequential)] struct SP_DEVINFO_DATA { public int cbSize; public Guid ClassGuid; public uint DevInst; public IntPtr Reserved; }
    [StructLayout(LayoutKind.Sequential)] struct SP_DEVICE_INTERFACE_DATA { public int cbSize; public Guid g; public int f; public IntPtr r; }
    [StructLayout(LayoutKind.Sequential)] struct HIDP_CAPS { public ushort Usage, UsagePage, InLen, OutLen, FeatLen; [MarshalAs(UnmanagedType.ByValArray, SizeConst = 27)] public ushort[] R; }

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode)] static extern IntPtr SetupDiGetClassDevs(IntPtr g, string e, IntPtr w, int f);
    [DllImport("setupapi.dll", CharSet = CharSet.Unicode)] static extern IntPtr SetupDiGetClassDevs(ref Guid g, IntPtr e, IntPtr w, int f);
    [DllImport("setupapi.dll")] static extern bool SetupDiEnumDeviceInfo(IntPtr s, int i, ref SP_DEVINFO_DATA d);
    [DllImport("setupapi.dll")] static extern bool SetupDiDestroyDeviceInfoList(IntPtr s);
    [DllImport("setupapi.dll", CharSet = CharSet.Unicode)] static extern bool SetupDiGetDeviceInstanceId(IntPtr s, ref SP_DEVINFO_DATA d, StringBuilder b, int n, out int req);
    [DllImport("setupapi.dll", CharSet = CharSet.Unicode)] static extern bool SetupDiGetDeviceProperty(IntPtr s, ref SP_DEVINFO_DATA d, ref DEVPROPKEY k, out uint type, byte[] buf, int size, out int req, int flags);
    [DllImport("setupapi.dll")] static extern bool SetupDiEnumDeviceInterfaces(IntPtr s, IntPtr d, ref Guid g, int i, ref SP_DEVICE_INTERFACE_DATA x);
    [DllImport("setupapi.dll", CharSet = CharSet.Unicode)] static extern bool SetupDiGetDeviceInterfaceDetail(IntPtr s, ref SP_DEVICE_INTERFACE_DATA x, IntPtr d, int sz, out int req, IntPtr di);
    [DllImport("hid.dll")] static extern void HidD_GetHidGuid(out Guid g);
    [DllImport("hid.dll")] static extern bool HidD_GetPreparsedData(SafeFileHandle h, out IntPtr p);
    [DllImport("hid.dll")] static extern bool HidD_FreePreparsedData(IntPtr p);
    [DllImport("hid.dll")] static extern int HidP_GetCaps(IntPtr p, out HIDP_CAPS c);
    [DllImport("hid.dll")] static extern bool HidD_SetFeature(SafeFileHandle h, byte[] b, int n);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern SafeFileHandle CreateFile(string n, uint a, uint s, IntPtr sa, uint c, uint f, IntPtr t);

    static DEVPROPKEY KBattery = new DEVPROPKEY("104EA319-6EE2-4701-BD47-8DDBF425BBE5", 2);
    static DEVPROPKEY KFriendly = new DEVPROPKEY("a45c254e-df1c-4efd-8020-67d146a850e0", 14);
    static DEVPROPKEY KDesc = new DEVPROPKEY("a45c254e-df1c-4efd-8020-67d146a850e0", 2);
    static DEVPROPKEY KContainer = new DEVPROPKEY("8c7ed206-3f8a-4827-b3ab-ae9e1faefc6c", 2);
    static DEVPROPKEY KBusDesc = new DEVPROPKEY("540b947e-8b40-45bc-a8a2-6a0b894cbda2", 4);
    static DEVPROPKEY KCod = new DEVPROPKEY("2bd67d8b-8beb-48d5-87e0-6cda3428040a", 10);
    static DEVPROPKEY KConnected = new DEVPROPKEY("83DA6326-97A6-4088-9453-A1923F573B29", 15); // paired BT devices stay "present" when disconnected

    class Dev { public string Id, Name, Container; public int Battery = -1; public uint Cod; public bool? Connected; }

    static byte[] Prop(IntPtr set, ref SP_DEVINFO_DATA d, DEVPROPKEY k)
    {
        uint t; int req; var buf = new byte[512];
        return SetupDiGetDeviceProperty(set, ref d, ref k, out t, buf, buf.Length, out req, 0) ? buf : null;
    }
    static string PropStr(IntPtr set, ref SP_DEVINFO_DATA d, DEVPROPKEY k)
    {
        var b = Prop(set, ref d, k); if (b == null) return null;
        var s = Encoding.Unicode.GetString(b); int z = s.IndexOf('\0'); return z >= 0 ? s.Substring(0, z) : s;
    }

    static List<Dev> AllDevices()
    {
        var list = new List<Dev>();
        IntPtr set = SetupDiGetClassDevs(IntPtr.Zero, null, IntPtr.Zero, 0x2 | 0x4); // DIGCF_PRESENT | DIGCF_ALLCLASSES
        var d = new SP_DEVINFO_DATA(); d.cbSize = Marshal.SizeOf(d);
        var sb = new StringBuilder(512);
        for (int i = 0; SetupDiEnumDeviceInfo(set, i, ref d); i++)
        {
            int req; if (!SetupDiGetDeviceInstanceId(set, ref d, sb, sb.Capacity, out req)) continue;
            var id = sb.ToString();
            if (!(id.StartsWith("BTH") || id.StartsWith("USB\\VID_25A7"))) continue; // only what we need: cheap
            var dev = new Dev { Id = id, Name = PropStr(set, ref d, KFriendly) ?? PropStr(set, ref d, KDesc) };
            var bat = Prop(set, ref d, KBattery); if (bat != null) dev.Battery = bat[0];
            var c = Prop(set, ref d, KContainer); if (c != null) { var g = new byte[16]; Array.Copy(c, g, 16); dev.Container = new Guid(g).ToString(); }
            var cod = Prop(set, ref d, KCod); if (cod != null) dev.Cod = BitConverter.ToUInt32(cod, 0);
            if (id.StartsWith("USB\\VID_25A7")) dev.Name = PropStr(set, ref d, KBusDesc) ?? dev.Name;
            if (id.StartsWith("BTHENUM\\DEV_") || id.StartsWith("BTHLE\\DEV_")) { var cn = Prop(set, ref d, KConnected); if (cn != null) dev.Connected = cn[0] != 0; }
            list.Add(dev);
        }
        SetupDiDestroyDeviceInfoList(set);
        return list;
    }

    static string Kind(string name, uint cod, string ids)
    {
        string n = (name ?? "").ToLowerInvariant();
        if (n.Contains("mouse") || n.Contains("mx ")) return "mouse";
        if (n.Contains("keyboard") || n.Contains("keys")) return "keyboard";
        if (n.Contains("controller") || n.Contains("gamepad") || n.Contains("xbox") || n.Contains("dualsense")) return "gamepad";
        if (n.Contains("pen") || n.Contains("stylus")) return "pen";
        uint major = (cod >> 8) & 0x1F, minor = (cod >> 6) & 0x3;
        if (major == 4) return "headphones";
        if (major == 5) return minor == 1 ? "keyboard" : minor == 2 ? "mouse" : "gamepad";
        if (major == 2) return "phone";
        if (ids.Contains("0000111E") || ids.Contains("0000110B") || ids.Contains("00001108")) return "headphones";
        return "device";
    }

    // --- Compx 2.4G ---------------------------------------------------------
    public static byte[] Frame(byte cmd)
    {
        var p = new byte[17]; p[0] = 0x08; p[1] = cmd; int s = 0;
        for (int i = 0; i < 16; i++) s += p[i];
        p[16] = (byte)((0x55 - s) & 0xFF);
        return p;
    }

    static byte[] CompxCmd(string featPath, string inPath, byte cmd)
    {
        using (var fh = CreateFile(featPath, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero))
        using (var ih = CreateFile(inPath, 0xC0000000, 3, IntPtr.Zero, 3, 0x40000000, IntPtr.Zero))
        {
            if (fh.IsInvalid || ih.IsInvalid) return null;
            using (var fs = new FileStream(ih, FileAccess.Read, 17, true))
            {
                var frame = Frame(cmd);
                for (int attempt = 0; attempt < 3; attempt++)
                {
                    if (!HidD_SetFeature(fh, frame, 17)) return null;
                    var end = DateTime.Now.AddMilliseconds(400);
                    while (DateTime.Now < end)
                    {
                        var b = new byte[17]; var t = fs.ReadAsync(b, 0, 17);
                        var left = end - DateTime.Now; if (left < TimeSpan.Zero || !t.Wait(left)) break;
                        if (b[0] == 0x09 && b[1] == cmd && b[2] == 0) return b;
                    }
                }
                return null;
            }
        }
    }

    static void Compx(List<Dev> devs, StringBuilder json, ref bool first)
    {
        Guid g; HidD_GetHidGuid(out g);
        IntPtr set = SetupDiGetClassDevs(ref g, IntPtr.Zero, IntPtr.Zero, 0x12); // PRESENT | DEVICEINTERFACE
        var feat = new Dictionary<string, string>(); var input = new Dictionary<string, string>();
        for (int i = 0; ; i++)
        {
            var x = new SP_DEVICE_INTERFACE_DATA(); x.cbSize = Marshal.SizeOf(x);
            if (!SetupDiEnumDeviceInterfaces(set, IntPtr.Zero, ref g, i, ref x)) break;
            int req; SetupDiGetDeviceInterfaceDetail(set, ref x, IntPtr.Zero, 0, out req, IntPtr.Zero);
            IntPtr buf = Marshal.AllocHGlobal(req); Marshal.WriteInt32(buf, IntPtr.Size == 8 ? 8 : 6);
            string path = SetupDiGetDeviceInterfaceDetail(set, ref x, buf, req, out req, IntPtr.Zero) ? Marshal.PtrToStringUni(buf + 4) : "";
            Marshal.FreeHGlobal(buf);
            if (path.IndexOf("vid_25a7", StringComparison.OrdinalIgnoreCase) < 0) continue;
            var seg = path.Split('#'); if (seg.Length < 3) continue;
            int col = seg[1].IndexOf("&col", StringComparison.OrdinalIgnoreCase);
            var inst = seg[2].Split('&');
            string key = (col > 0 ? seg[1].Substring(0, col) : seg[1]) + "|" + inst[0] + "&" + (inst.Length > 1 ? inst[1] : "");
            using (var h = CreateFile(path, 0, 3, IntPtr.Zero, 3, 0, IntPtr.Zero))
            {
                IntPtr pp; if (h.IsInvalid || !HidD_GetPreparsedData(h, out pp)) continue;
                HIDP_CAPS c; HidP_GetCaps(pp, out c); HidD_FreePreparsedData(pp);
                if (c.UsagePage == 0xFF02 && c.FeatLen == 17) feat[key] = path;
                if (c.UsagePage == 0xFF01 && c.InLen == 17) input[key] = path;
            }
        }
        SetupDiDestroyDeviceInfoList(set);

        foreach (var kv in feat)
        {
            string inPath; if (!input.TryGetValue(kv.Key, out inPath)) continue;
            string vidpid = kv.Key.Split('|')[0].ToLowerInvariant(); // vid_25a7&pid_fa7b&mi_01
            string pid = vidpid.Substring(13, 4);
            string name = "2.4G Mouse";
            foreach (var d in devs) if (d.Id.StartsWith("USB\\VID_25A7&PID_" + pid.ToUpperInvariant() + "\\") && d.Name != null) name = d.Name;
            var conn = CompxCmd(kv.Value, inPath, 0x03);
            bool online = conn != null && conn[6] != 0;
            int level = -1; bool charging = false;
            if (online)
            {
                var pw = CompxCmd(kv.Value, inPath, 0x04);
                if (pw != null && pw[6] <= 100) { level = pw[6]; charging = pw[7] != 0; }
            }
            Emit(json, ref first, "25a7:" + pid, name, "mouse", level, online ? (object)charging : null, online, "2.4g");
        }
    }

    // --- output ---------------------------------------------------------------
    static string Esc(string s)
    {
        var b = new StringBuilder();
        foreach (char ch in s ?? "") { if (ch == '"' || ch == '\\') b.Append('\\').Append(ch); else if (ch < 0x20) b.AppendFormat("\\u{0:x4}", (int)ch); else b.Append(ch); }
        return b.ToString();
    }
    static void Emit(StringBuilder j, ref bool first, string id, string name, string kind, int level, object charging, bool online, string source)
    {
        if (!first) j.Append(','); first = false;
        j.AppendFormat("{{\"id\":\"{0}\",\"name\":\"{1}\",\"kind\":\"{2}\",\"level\":{3},\"charging\":{4},\"online\":{5},\"source\":\"{6}\"}}",
            Esc(id), Esc(name), kind, level < 0 ? "null" : level.ToString(), charging == null ? "null" : ((bool)charging ? "true" : "false"), online ? "true" : "false", source);
    }

    static string CleanName(string n)
    {
        if (n == null) return "Bluetooth device";
        foreach (var suf in new[] { " Hands-Free AG", " Hands-Free", " Stereo", " Avrcp Transport", "Transporte de Avrcp", " Audio" })
            if (n.EndsWith(suf, StringComparison.OrdinalIgnoreCase)) return n.Substring(0, n.Length - suf.Length).Trim();
        return n;
    }

    static int SelfTest()
    {
        var f = Frame(0x04);
        bool ok = f.Length == 17 && f[0] == 0x08 && f[1] == 0x04 && f[16] == 0x49 && Frame(0x03)[16] == 0x4A;
        ok &= Esc("a\"b\\c\n") == "a\\\"b\\\\c\\u000a";
        ok &= Kind("QCY H4", 0x240404, "") == "headphones" && Kind("MX Master 3", 0, "") == "mouse" && Kind("x", 0x2540, "") == "keyboard";
        bool hz = InHotZone(960, 1079, 1920, 1080) && InHotZone(1500, 1078, 1920, 1080) && !InHotZone(960, 1060, 1920, 1080) && !InHotZone(100, 1079, 1920, 1080);
        Console.WriteLine("hot zone (borda de baixo, sob o dock central): " + (hz ? "ok" : "FALHOU")); ok &= hz;
        var hb = new Habits();
        hb.Observe("valorant", "H", 1); hb.Observe("valorant", "H", 1); bool h1 = hb.RuleFor("valorant") == null;   // 2 times: not yet
        hb.Observe("valorant", "H", 1); bool h2 = hb.RuleFor("valorant") == "H";                                     // 3 times: learned
        hb.Observe("valorant", "M", 1); bool h3 = hb.RuleFor("valorant") == null;                                    // 3 of 4 = 75%: unsure, no rule
        foreach (var d in new[] { "H", "M", "H", "M", "H", "M" }) hb.Observe("opera", d, 1); bool h4 = hb.RuleFor("opera") == null; // back and forth
        hb.Observe("valorant", "H", 2); hb.Observe("valorant", "H", -2); bool h5 = hb.RuleFor("valorant") == null;   // an undo unlearns
        var hf = Path.Combine(Path.GetTempPath(), "omega-habits-selftest.txt"); var hs = new Habits(); for (int i = 0; i < 3; i++) hs.Observe("Spotify", "{0.0.0.00000000}.{x}", 1);
        hs.Save(hf); bool h6 = Habits.Load(hf).RuleFor("spotify") == "{0.0.0.00000000}.{x}"; File.Delete(hf);
        bool hOk = h1 && h2 && h3 && h4 && h5 && h6;
        Console.WriteLine("motor de intenção (3 vezes, 80% de certeza, desfazer desaprende, salva/lê): " + (hOk ? "ok" : "FALHOU " + h1 + h2 + h3 + h4 + h5 + h6)); ok &= hOk;
        // intellihide: a window frame reaching into the pill's strip covers it; one ending above it, or beside it, does not
        dockL = 700; dockR = 1220; dockTop = 1018; dockB = 1076;
        Func<int, int, int, int, RECT> rc = (l, t, r, b) => { var x = new RECT(); x.l = l; x.t = t; x.r = r; x.b = b; return x; };
        bool ih = CoversDock(rc(0, 0, 960, 1040)) && !CoversDock(rc(0, 0, 960, 1010)) && !CoversDock(rc(0, 600, 690, 1080)) && CoversDock(rc(1200, 900, 1900, 1080));
        dockL = dockR = dockTop = dockB = 0; ih &= !CoversDock(rc(0, 0, 1920, 1080)); // before the first "place": never
        Console.WriteLine("esconder inteligente (janela encostando no dock): " + (ih ? "ok" : "FALHOU")); ok &= ih;
        var em = EventRx.Match("{\"type\":\"ram\",\"level\":\"warn\",\"title\":\"Memória comprometida em 92%\",\"sub\":\"salve seu trabalho\"}");
        bool ev = em.Success && em.Groups[2].Value == "Memória comprometida em 92%" && !EventRx.IsMatch("{\"type\":\"ram\",\"level\":\"info\",\"title\":\"x\",\"sub\":\"y\"}");
        Console.WriteLine("avisos de RAM/GPU viram notificação só em warn/error: " + (ev ? "ok" : "FALHOU")); ok &= ev;
        var rb = new SHQUERYRBINFO { cbSize = Marshal.SizeOf(typeof(SHQUERYRBINFO)) }; bool tr = SHQueryRecycleBin(null, ref rb) == 0;
        Console.WriteLine("lixeira: " + (tr ? "ok (" + rb.items + " itens)" : "FALHOU")); ok &= tr;
        ok &= DockSelfTest();
        Console.WriteLine(ok ? "selftest ok" : "selftest FAILED");
        return ok ? 0 : 1;
    }

    // QUNS_BUSY (2) = a full-screen app, QUNS_RUNNING_D3D_FULL_SCREEN (3) = exclusive game, QUNS_PRESENTATION_MODE (4).
    // (5 = QUNS_ACCEPTS_NOTIFICATIONS is the normal desktop state.)
    [DllImport("shell32.dll")] static extern int SHQueryUserNotificationState(out int state);
    // QUNS_BUSY also fires for any MAXIMIZED window: with the taskbar auto-hiding on maximize (Windhawk) a maximized window covers
    // the whole monitor and the shell calls it "full screen" (2026-11-30: pill and island vanished whenever a program was open).
    static bool Fullscreen()
    {
        int s; bool shell = SHQueryUserNotificationState(out s) == 0 && (s == 3 || s == 4 || (s == 2 && !IsZoomed(GetForegroundWindow())));
        return shell || BorderlessFullscreen();
    }
    // Borderless "windowed full screen" (Rocket League and most modern games) is not reported by SHQueryUserNotificationState:
    // a foreground window without a title bar covering the whole primary monitor counts as full screen (2026-11-27: the tray
    // pill showed over Rocket League from the hot corner and the game lost focus).
    static bool BorderlessFullscreen()
    {
        var h = GetForegroundWindow(); if (h == IntPtr.Zero) return false;
        var sb = new StringBuilder(64); GetClassName(h, sb, 64); var c = sb.ToString();
        if (c == "Progman" || c == "WorkerW" || c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd") return false;
        if ((GetWindowLong(h, -16) & 0x00C00000) == 0x00C00000) return false; // WS_CAPTION: a normal (maybe maximized) window
        if (IsZoomed(h)) return false; // maximized frameless app (Claude, Discord, Spotify, Steam): games are popups, never "maximized"
        if (MonitorFromWindow(h, 2) != MonitorFromPoint(new POINT(), 1)) return false;
        RECT r; if (!GetWindowRect(h, out r)) return false;
        return r.l <= 0 && r.t <= 0 && r.r >= GetSystemMetrics(0) && r.b >= GetSystemMetrics(1);
    }

    static int Main(string[] args)
    {
        if (args.Length > 0 && args[0] == "--selftest") return SelfTest();
        Console.OutputEncoding = new UTF8Encoding(false);
        if (args.Length > 0 && args[0] == "--watch") return Watch();
        Console.WriteLine(Snapshot());
        return 0;
    }

    // Long-lived agent for the widgets: one JSON object per line on stdout.
    //   {"type":"batteries","devices":[...]}  every 30 s, or right away when stdin receives "refresh"
    //   {"type":"fullscreen","on":true|false}  when a full-screen app/game starts or stops (checked every second)
    // Exits when stdin closes, i.e. when Zebar goes away — never orphaned.
    //   {"type":"raise"}  the taskbar just took the foreground (it then covers widgets drawn over it)
    delegate void WinEventProc(IntPtr hook, uint ev, IntPtr hwnd, int obj, int child, uint thread, uint time);
    [DllImport("user32.dll")] static extern IntPtr SetWinEventHook(uint min, uint max, IntPtr mod, WinEventProc proc, uint pid, uint tid, uint flags);
    [DllImport("user32.dll")] static extern int GetMessage(out MSG m, IntPtr h, uint min, uint max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr h; public uint m; public IntPtr w, l; public uint t; public int x, y; }
    static readonly object OutLock = new object();
    static WinEventProc foregroundProc; // kept alive: the hook calls back into it

    static void Say(string line)
    {
        lock (OutLock)
        {
            try { Console.WriteLine(line); Console.Out.Flush(); }
            catch (IOException) { PerfRestore(); Environment.Exit(0); } // Zebar is gone: put Windows back, then leave
        }
    }

    static void HookTaskbarForeground()
    {
        var t = new System.Threading.Thread(() =>
        {
            foregroundProc = (hook, ev, hwnd, obj, child, thread, time) =>
            {
                var sb = new StringBuilder(64); GetClassName(hwnd, sb, 64);
                var c = sb.ToString();
                if (c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd") RaiseTray();
            };
            SetWinEventHook(3, 3, IntPtr.Zero, foregroundProc, 0, 0, 0); // EVENT_SYSTEM_FOREGROUND, out-of-context
            MSG m; while (GetMessage(out m, IntPtr.Zero, 0, 0) > 0) { } // out-of-context hooks need a message loop
        });
        t.IsBackground = true; t.Start();
    }

    //   {"type":"chrome","maxed":bool,"tbHidden":bool,"hot":bool}  (hot = cursor inside the tray pill's hot zone)  the foreground window is maximized on the primary monitor /
    //   the taskbar is auto-hidden (Windhawk "taskbar auto-hide when maximized"). Widgets get out of the way of maximized apps.
    // Polled 5x/s: three cheap user32 calls, no hooks that would fire on every mouse move.
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string name);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromPoint(POINT p, uint flags);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out POINT p);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int l, t, r, b; }
    [StructLayout(LayoutKind.Sequential)] struct POINT { public int x, y; }

    // "A maximized app is in front": the first LARGE window in z-order (top to bottom) on the primary monitor is maximized.
    // Small windows on top (a browser side panel, popups, menus, our own widgets) are skipped, so clicking Opera's WhatsApp
    // panel over a maximized Opera still counts as maximized (2026-11-25: the panel took the foreground and the island showed).
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int attr, out int v, int size);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT v, int size);
    static readonly uint MyPid = (uint)System.Diagnostics.Process.GetCurrentProcess().Id;
    // shell surfaces that open over the dock on purpose (Start, search, notification centre, quick settings, menus, tooltips)
    static readonly HashSet<string> NotCovering = new HashSet<string> { "Windows.UI.Core.CoreWindow", "ControlCenterWindow", "#32768", "tooltips_class32", "Xaml_WindowedPopupClass", "TopLevelWindowForOverflowXamlIsland", "NotifyIconOverflowWindow" };
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr l);
    // Zebar's own windows (the dock itself is not a tool window: 0x40118) never cover the dock, or it would hide itself
    static uint zebarPid;
    static bool MaximizedForeground()
    {
        var dockWin = FindWindow(null, "Zebar - omega / tray"); if (dockWin != IntPtr.Zero) GetWindowThreadProcessId(dockWin, out zebarPid);
        var primary = MonitorFromPoint(new POINT(), 1);
        long screen = (long)GetSystemMetrics(0) * GetSystemMetrics(1);
        bool result = false;
        EnumWindows((h, l) =>
        {
            if (!IsWindowVisible(h) || IsIconic(h)) return true;
            if ((GetWindowLong(h, -20) & 0x80) != 0) return true; // WS_EX_TOOLWINDOW (incl. the Zebar widgets)
            int cloaked; if (DwmGetWindowAttribute(h, 14, out cloaked, 4) == 0 && cloaked != 0) return true; // hidden UWP / other desktop
            if (MonitorFromWindow(h, 2) != primary) return true;
            var sb = new StringBuilder(64); GetClassName(h, sb, 64); var c = sb.ToString();
            if (c == "Shell_TrayWnd" || c == "Progman" || c == "WorkerW" || c == "Shell_SecondaryTrayWnd") return true;
            RECT r; if (!GetWindowRect(h, out r)) return true;
            // intellihide (user, 2026-12-03): the front window reaching into the dock's strip hides it, like the macOS dock.
            // Measured on the visible frame (GetWindowRect counts the invisible resize border); our own windows don't count.
            uint pid; GetWindowThreadProcessId(h, out pid);
            RECT f; if (DwmGetWindowAttribute(h, 9, out f, 16) != 0) f = r; // DWMWA_EXTENDED_FRAME_BOUNDS
            if (pid != MyPid && pid != zebarPid && !NotCovering.Contains(c) && CoversDock(f)) { result = true; return false; }
            if ((long)(r.r - r.l) * (r.b - r.t) * 2 < screen) return true; // smaller than half the screen: a panel/popup
            // also full-screen-sized windows that are not "maximized" to Windows (Opera GX: 0,0 → 1920,1080): they reach the
            // dock's strip just the same (user, 2026-12-01: the dock covered WhatsApp's message box)
            result = IsZoomed(h) || (r.b >= GetSystemMetrics(1) - 4 && (long)(r.r - r.l) * 10 >= (long)GetSystemMetrics(0) * 9);
            return false; // decided by the first large window
        }, IntPtr.Zero);
        return result;
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string name);
    [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    // Explorer's taskbar. Zebar's systray provider creates a hidden window of the same class (to receive tray icons)
    // and FindWindow("Shell_TrayWnd") used to return that one: pick the one owned by the shell's process.
    static IntPtr RealTray()
    {
        uint shellPid; GetWindowThreadProcessId(GetShellWindow(), out shellPid);
        for (IntPtr h = FindWindowEx(IntPtr.Zero, IntPtr.Zero, "Shell_TrayWnd", null); h != IntPtr.Zero; h = FindWindowEx(IntPtr.Zero, h, "Shell_TrayWnd", null))
        {
            uint pid; GetWindowThreadProcessId(h, out pid);
            if (pid == shellPid) return h;
        }
        return IntPtr.Zero;
    }
    static bool TaskbarHidden()
    {
        var tb = RealTray(); RECT r;
        if (tb == IntPtr.Zero || !GetWindowRect(tb, out r)) return false;
        return r.t > GetSystemMetrics(1) - (r.b - r.t) / 2; // more than half below the screen's bottom edge
    }
    // Hot zone of the tray pill: the very bottom edge under it, like the taskbar's auto-hide reveal (user, 2026-11-27: the old
    // 320x240 ellipse over the corner popped the pill up on the way to scrollbars and buttons). Once shown, hovering keeps it.
    // the dock is centred: the bottom edge under it (±560 px from the centre) brings it back over maximized windows / games
    static bool InHotZone(int x, int y, int w, int h) { return y >= h - 2 && Math.Abs(x - w / 2) <= 560; }
    static bool CursorInHotZone()
    {
        POINT p; return GetCursorPos(out p) && InHotZone(p.x, p.y, GetSystemMetrics(0), GetSystemMetrics(1));
    }
    // Win+<key>: opens the native flyouts the hidden tray used to open (A = quick settings, N = notifications/calendar).
    static void WinKey(byte key)
    {
        keybd_event(0x5B, 0, 0, UIntPtr.Zero); keybd_event(key, 0, 0, UIntPtr.Zero);
        keybd_event(key, 0, 2, UIntPtr.Zero); keybd_event(0x5B, 0, 2, UIntPtr.Zero);
    }

    // Put the tray pill back above the taskbar (both topmost) without dropping it out of the topmost band first:
    // toggling always-on-top from the widget made it blink behind the taskbar for a frame.
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    static void RaiseTray()
    {
        var h = FindWindow(null, "Zebar - omega / tray");
        if (h != IntPtr.Zero) SetWindowPos(h, (IntPtr)(-1), 0, 0, 0, 0, 0x0013); // HWND_TOPMOST; NOSIZE|NOMOVE|NOACTIVATE
    }

    static volatile bool gameRunning;
    [DllImport("user32.dll")] static extern short GetKeyState(int vk);
    // set by the "refresh" command: re-send every state that is otherwise only sent on change (a respawned/reloaded widget
    // may have missed the first lines)
    static volatile bool resendChrome, resendMain;
    // "nohot" (native Rust dock, 2026-12-04): the dock detects the bottom edge itself through a mouse hook, so this loop stops
    // polling the cursor (80-120 ms: 0.47 % of a core at rest, measured) and only wakes on window events + a 1 s safety scan
    static volatile bool noHot;
    // "noart" (native Rust dock, 2026-12-04): album art comes from the dock's own media thread, event-driven, once per track
    static volatile bool noArt;
    static void WatchChrome()
    {
        var t = new System.Threading.Thread(() =>
        {
            string last = null; IntPtr lastTray = IntPtr.Zero;
            bool block = false, maxed = false, tbHidden = false, woke = true; var scanned = DateTime.MinValue;
            while (true)
            {
                var tray = RealTray(); // new taskbar window = Explorer restarted: it is on top of us again
                if (tray != IntPtr.Zero && tray != lastTray) { if (lastTray != IntPtr.Zero && !gameRunning) RaiseTray(); lastTray = tray; }
                if (resendChrome) { resendChrome = false; last = null; }
                // No edge reveal over full screen or a game in front (user, 2026-12-02: the dock popped over Valorant's
                // menus); Alt+Tab brings everything back.
                if (woke || last == null || (DateTime.Now - scanned).TotalMilliseconds >= 1000)
                {   // the window scan: after a window event, or once a second as a safety net
                    block = gameRunning || Fullscreen(); maxed = MaximizedForeground(); tbHidden = TaskbarHidden(); scanned = DateTime.Now;
                }
                bool isHot = !noHot && !block && CursorInHotZone();
                string now = "{\"type\":\"chrome\",\"maxed\":" + (maxed ? "true" : "false") + ",\"tbHidden\":" + (tbHidden ? "true" : "false") + ",\"hot\":" + (isHot ? "true" : "false") + "}";
                if (now != last) { last = now; Say(now); }
                // the cursor still needs a look (no event for it without a mouse hook): 80 ms near the bottom edge, 120 ms
                // elsewhere, 500 ms over a game / full screen (nothing reveals there); a burst of events is taken 30 ms apart
                POINT cp; bool near = !noHot && GetCursorPos(out cp) && cp.y >= GetSystemMetrics(1) - 300;
                woke = chromeWake.WaitOne(noHot ? 1000 : block ? 500 : near ? 80 : 120);
                if (woke) System.Threading.Thread.Sleep(30);
            }
        });
        t.IsBackground = true; t.Start();
    }

    //   {"type":"art","key":"title|artist","data":"data:image/jpeg;base64,..."|null}  album art of the current media session
    // Zebar's media provider has no artwork; Windows' media session manager (GSMTC) does. Checked every 2 s, cheap when unchanged.
    static Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager mediaMgr;
    static string artKey; static int artTries;
    // Blocking wait on a WinRT async op (AsTask() would need the SDK's unified Windows.winmd).
    static T Await<T>(Windows.Foundation.IAsyncOperation<T> op)
    {
        using (var done = new System.Threading.ManualResetEvent(false))
        {   // WinRT calls Completed right away if the op already finished; a late call after a timeout hits a disposed event
            op.Completed = (o, st) => { try { done.Set(); } catch (ObjectDisposedException) { } };
            if (!done.WaitOne(3000)) { op.Cancel(); throw new TimeoutException(); }
        }
        if (op.Status != Windows.Foundation.AsyncStatus.Completed) throw new InvalidOperationException("WinRT op " + op.Status);
        return op.GetResults();
    }

    // Core Audio device enumeration (audio output switching).
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumeratorCo { }
    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDeviceEnumerator
    {
        [PreserveSig] int EnumAudioEndpoints(int flow, int mask, out IntPtr col); [PreserveSig] int GetDefaultAudioEndpoint(int flow, int role, out IMMDevice dev);
        [PreserveSig] int GetDevice([MarshalAs(UnmanagedType.LPWStr)] string id, out IMMDevice dev);
    }
    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDevice
    {
        [PreserveSig] int Activate(ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o);
        [PreserveSig] int OpenPropertyStore(int access, out IntPtr store); [PreserveSig] int GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
        [PreserveSig] int GetState(out int state);
    }
    [ComImport, Guid("1BE09788-6894-4089-8586-9A2A6C265AC5"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMEndpoint { [PreserveSig] int GetDataFlow(out int flow); }
    // Default audio output: IPolicyConfig (undocumented but stable since Windows 7; what EarTrumpet / SoundSwitch use).
    [ComImport, Guid("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9")] class PolicyConfigClient { }
    [ComImport, Guid("F8679F50-850A-41CF-9C72-430F290290C8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPolicyConfig
    {   // vtable order matters; only SetDefaultEndpoint is called
        void _GetMixFormat(); void _GetDeviceFormat(); void _ResetDeviceFormat(); void _SetDeviceFormat(); void _GetProcessingPeriod();
        void _SetProcessingPeriod(); void _GetShareMode(); void _SetShareMode(); void _GetPropertyValue(); void _SetPropertyValue();
        [PreserveSig] int SetDefaultEndpoint([MarshalAs(UnmanagedType.LPWStr)] string id, int role);
    }
    // Only an existing, active playback endpoint is accepted (the id comes from the widget).
    static bool SetAudioOutput(string id)
    {
        try
        {
            var en = (IMMDeviceEnumerator)new MMDeviceEnumeratorCo(); IMMDevice d; int st, flow;
            if (en.GetDevice(id, out d) != 0 || d == null || d.GetState(out st) != 0 || st != 1) return false; // DEVICE_STATE_ACTIVE
            if (((IMMEndpoint)d).GetDataFlow(out flow) != 0 || flow != 0) return false;                          // eRender
            var pc = (IPolicyConfig)new PolicyConfigClient(); bool ok = true;
            for (int role = 0; role < 3; role++) ok &= pc.SetDefaultEndpoint(id, role) == 0; // console, multimedia, communications
            return ok;
        }
        catch { return false; }
    }
    // ---------- intent engine: learns which audio output you pick for each app, then picks it for you ----------
    //   {"type":"habit","app":"VALORANT-Win64-Shipping","to":"<deviceId>","from":"<deviceId>"}  switched automatically
    // Observation = you change the default output while app X is the last real app in front (clicking our own widgets
    // does not count as an app). Rule = X has >= 3 observations and one device holds >= 80% of them (someone who switches
    // back and forth in the browser never gets a rule). When X comes to the front with another output active, the agent
    // switches (once per 20 min per app); "habitundo" puts it back and counts twice against the rule, so it unlearns fast.
    // Local only: %USERPROFILE%\.omega\habits.txt. App names come from the kernel's process record (no handle opened).
    class Habits
    {
        public readonly Dictionary<string, Dictionary<string, int>> Seen = new Dictionary<string, Dictionary<string, int>>(StringComparer.OrdinalIgnoreCase);
        public void Observe(string app, string dev, int w)
        {
            Dictionary<string, int> m; if (!Seen.TryGetValue(app, out m)) Seen[app] = m = new Dictionary<string, int>();
            int c; m.TryGetValue(dev, out c); m[dev] = Math.Max(0, c + w);
        }
        public string RuleFor(string app)
        {
            Dictionary<string, int> m; if (!Seen.TryGetValue(app, out m)) return null;
            int total = 0; string best = null; int top = 0;
            foreach (var kv in m) { total += kv.Value; if (kv.Value > top) { top = kv.Value; best = kv.Key; } }
            return top >= 3 && top * 5 >= total * 4 ? best : null;
        }
        public static Habits Load(string f)
        {
            var h = new Habits();
            try { foreach (var l in File.ReadAllLines(f)) { var a = l.Split('|'); int c; if (a.Length == 3 && int.TryParse(a[2], out c)) h.Observe(a[0], a[1], c); } } catch { }
            return h;
        }
        public void Save(string f)
        {
            var lines = new List<string>();
            foreach (var app in Seen) foreach (var d in app.Value) if (d.Value > 0) lines.Add(app.Key + "|" + d.Key + "|" + d.Value);
            try { Directory.CreateDirectory(Path.GetDirectoryName(f)); File.WriteAllLines(f, lines.ToArray()); } catch { }
        }
    }
    static readonly string HabitsFile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), @".omega\habits.txt");
    static Habits habits; static string fgApp = "", lastDev, autoApp, autoTo, autoFrom; static DateTime autoAt, engineQuietUntil;
    static readonly Dictionary<string, DateTime> lastAutoAt = new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);
    static readonly HashSet<string> NotAnApp = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
        "zebar", "msedgewebview2", "omega-battery", "explorer", "applicationframehost", "searchhost", "startmenuexperiencehost",
        "shellexperiencehost", "textinputhost", "lockapp", "dwm", "systemsettings" };
    static string DefaultRenderId()
    {
        IMMDeviceEnumerator en = null; IMMDevice d = null;
        try { en = (IMMDeviceEnumerator)new MMDeviceEnumeratorCo(); string id; return en.GetDefaultAudioEndpoint(0, 1, out d) == 0 && d != null && d.GetId(out id) == 0 ? id : null; } // eRender, eMultimedia
        catch { return null; }
        finally { if (d != null) Marshal.ReleaseComObject(d); if (en != null) Marshal.ReleaseComObject(en); }
    }
    static string RealForegroundApp()
    {
        var h = GetForegroundWindow(); if (h == IntPtr.Zero) return null;
        uint pid; GetWindowThreadProcessId(h, out pid); var path = ImagePath((int)pid, null);
        if (path == "") return null;
        var name = Path.GetFileNameWithoutExtension(path);
        return NotAnApp.Contains(name) ? null : name;
    }
    static readonly object HabitLock = new object(); // the tick runs on the main loop, "habitundo" on the stdin thread
    static void HabitTick() { lock (HabitLock) HabitTickLocked(); }
    static void HabitTickLocked()
    {
        if (habits == null) habits = Habits.Load(HabitsFile);
        var dev = DefaultRenderId(); if (dev == null) return;
        if (lastDev == null) lastDev = dev;
        var app = RealForegroundApp();
        if (app != null && !app.Equals(fgApp, StringComparison.OrdinalIgnoreCase)) { fgApp = app; if (AutoSwitch(app, dev)) return; }
        if (dev == lastDev) return;
        lastDev = dev;
        if (DateTime.Now < engineQuietUntil || fgApp == "") return; // our own switch echoing back
        habits.Observe(fgApp, dev, 1); habits.Save(HabitsFile);
    }
    static bool AutoSwitch(string app, string cur)
    {
        var want = habits.RuleFor(app); DateTime last;
        if (want == null || want == cur || (lastAutoAt.TryGetValue(app, out last) && (DateTime.Now - last).TotalMinutes < 20)) return false;
        if (!SetAudioOutput(want)) return false; // that device isn't plugged in / active: do nothing
        lastAutoAt[app] = DateTime.Now; engineQuietUntil = DateTime.Now.AddSeconds(3);
        autoApp = app; autoTo = want; autoFrom = cur; autoAt = DateTime.Now; lastDev = want;
        Say("{\"type\":\"habit\",\"app\":\"" + Esc(app) + "\",\"to\":\"" + Esc(want) + "\",\"from\":\"" + Esc(cur) + "\"}");
        return true;
    }
    static void HabitUndo() { lock (HabitLock) HabitUndoLocked(); }
    static void HabitUndoLocked()
    {
        if (autoApp == null || (DateTime.Now - autoAt).TotalMinutes > 10 || !SetAudioOutput(autoFrom)) return;
        engineQuietUntil = DateTime.Now.AddSeconds(3); lastDev = autoFrom;
        habits.Observe(autoApp, autoTo, -2); habits.Observe(autoApp, autoFrom, 1); habits.Save(HabitsFile);
        autoApp = null;
    }

    //   {"type":"drive","added":true,"letter":"E","label":"KINGSTON","removable":true,"free":123,"total":456}  a drive appeared
    //   {"type":"drive","added":false,"letter":"E","label":"KINGSTON"}                                           a drive went away
    // GetLogicalDrives() is a bitmask compared once per tick: free. Network and optical drives are ignored.
    [DllImport("kernel32.dll")] static extern uint GetLogicalDrives();
    static uint driveMask; static bool drivesKnown;
    static readonly Dictionary<char, string> driveLabels = new Dictionary<char, string>(); // letter -> label (null = unknown)
    static readonly HashSet<char> driveEjectable = new HashSet<char>();            // removable at start, or plugged in while running
    static readonly Dictionary<char, DateTime> ejectAsked = new Dictionary<char, DateTime>();
    static bool LocalDrive(char l) { var t = new DriveInfo(l + ":\\").DriveType; return t == DriveType.Removable || t == DriveType.Fixed; } // GetDriveType: no media access
    static void CheckDrives()
    {
        uint m = GetLogicalDrives();
        if (!drivesKnown)
        {
            drivesKnown = true; driveMask = m;
            for (int i = 0; i < 26; i++) if ((m >> i & 1) != 0)
            {
                char l = (char)('A' + i);
                try
                {
                    if (!LocalDrive(l)) continue;
                    lock (driveLabels) driveLabels[l] = null;
                    if (new DriveInfo(l + ":\\").DriveType == DriveType.Removable) AnnounceDrive(l, true); // the tray's eject button needs it
                }
                catch { }
            }
            return;
        }
        if (m == driveMask) return;
        uint added = m & ~driveMask, removed = driveMask & ~m; driveMask = m;
        for (int i = 0; i < 26; i++)
        {
            char l = (char)('A' + i);
            if ((added >> i & 1) != 0) AnnounceDrive(l);
            if ((removed >> i & 1) != 0)
            {
                string label; bool known, ejected; DateTime at;
                lock (driveLabels)
                {
                    known = driveLabels.TryGetValue(l, out label); driveLabels.Remove(l); driveEjectable.Remove(l);
                    ejected = ejectAsked.TryGetValue(l, out at) && (DateTime.Now - at).TotalSeconds < 20; ejectAsked.Remove(l);
                }
                if (known) Say("{\"type\":\"drive\",\"added\":false,\"letter\":\"" + l + "\",\"label\":\"" + Esc(label ?? "") + "\",\"ejected\":" + (ejected ? "true" : "false") + "}");
            }
        }
    }
    static void AnnounceDrive(char l, bool initial = false)
    {
        System.Threading.ThreadPool.QueueUserWorkItem(_ =>
        {
            for (int i = 0; i < 16; i++) // a freshly mounted volume can take a few seconds to become readable
            {
                try
                {
                    var d = new DriveInfo(l + ":\\");
                    if (d.DriveType != DriveType.Removable && d.DriveType != DriveType.Fixed) return;
                    if ((GetLogicalDrives() >> (l - 'A') & 1) == 0) return; // already gone
                    if (d.IsReady)
                    {
                        string label = d.VolumeLabel;
                        lock (driveLabels)
                        {
                            if ((GetLogicalDrives() >> (l - 'A') & 1) == 0) return; // pulled meanwhile: announcing it would leave a ghost
                            driveLabels[l] = label; driveEjectable.Add(l);
                        }
                        Say("{\"type\":\"drive\",\"added\":true,\"initial\":" + (initial ? "true" : "false") + ",\"ejectable\":true,\"letter\":\"" + l + "\",\"label\":\"" + Esc(label) + "\",\"removable\":" + (d.DriveType == DriveType.Removable ? "true" : "false")
                            + ",\"free\":" + d.AvailableFreeSpace + ",\"total\":" + d.TotalSize + "}");
                        return;
                    }
                }
                catch { }
                System.Threading.Thread.Sleep(500);
            }
        });
    }
    // "Eject" through the shell (Explorer's own verb: flushes, and shows Windows' dialog if files are open). Reported back as a
    // removal with "ejected":true, or {"type":"drive","ejectFailed":true,...} if the drive is still there 8 s later.
    static void EjectDrive(char l)
    {
        lock (driveLabels) { if (!driveEjectable.Contains(l)) return; ejectAsked[l] = DateTime.Now; }
        var t = new System.Threading.Thread(() =>
        {
            bool asked = false;
            try
            {
                var bf = System.Reflection.BindingFlags.InvokeMethod; var gp = System.Reflection.BindingFlags.GetProperty;
                var shellType = Type.GetTypeFromProgID("Shell.Application"); object shell = Activator.CreateInstance(shellType);
                object folder = shellType.InvokeMember("NameSpace", bf, null, shell, new object[] { 17 }); // ssfDRIVES
                object item = folder.GetType().InvokeMember("ParseName", bf, null, folder, new object[] { l + ":\\" });
                object verbs = item.GetType().InvokeMember("Verbs", bf, null, item, null);
                int count = (int)verbs.GetType().InvokeMember("Count", gp, null, verbs, null);
                for (int i = 0; i < count && !asked; i++)
                {
                    object v = verbs.GetType().InvokeMember("Item", bf, null, verbs, new object[] { i });
                    var name = ((string)v.GetType().InvokeMember("Name", gp, null, v, null) ?? "").Replace("&", "");
                    if (System.Text.RegularExpressions.Regex.IsMatch(name, "ejet|eject", System.Text.RegularExpressions.RegexOptions.IgnoreCase))
                    { v.GetType().InvokeMember("DoIt", bf, null, v, null); asked = true; }
                }
            }
            catch { }
            for (int i = 0; i < 16 && asked; i++) { System.Threading.Thread.Sleep(500); if ((GetLogicalDrives() >> (l - 'A') & 1) == 0) return; }
            string label; lock (driveLabels) { driveLabels.TryGetValue(l, out label); ejectAsked.Remove(l); }
            Say("{\"type\":\"drive\",\"ejectFailed\":true,\"letter\":\"" + l + "\",\"label\":\"" + Esc(label ?? "") + "\"}");
        });
        t.SetApartmentState(System.Threading.ApartmentState.STA); t.IsBackground = true; t.Start();
    }

    //   {"type":"brightness","ok":true,"value":45}  monitor brightness over DDC/CI ("brightness ?" asks, "brightness 60" sets).
    // DDC calls take ~60 ms each, so a worker thread applies only the latest requested value (wheel steps coalesce).
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct PHYSICAL_MONITOR { public IntPtr h; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string desc; }
    delegate bool MonEnumProc(IntPtr hMon, IntPtr hdc, IntPtr rect, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr hdc, IntPtr clip, MonEnumProc cb, IntPtr data);
    [DllImport("dxva2.dll")] static extern bool GetNumberOfPhysicalMonitorsFromHMONITOR(IntPtr h, out uint n);
    [DllImport("dxva2.dll")] static extern bool GetPhysicalMonitorsFromHMONITOR(IntPtr h, uint n, [Out] PHYSICAL_MONITOR[] a);
    [DllImport("dxva2.dll")] static extern bool GetMonitorBrightness(IntPtr h, out uint min, out uint cur, out uint max);
    [DllImport("dxva2.dll")] static extern bool SetMonitorBrightness(IntPtr h, uint v);
    [DllImport("dxva2.dll")] static extern bool DestroyPhysicalMonitors(uint n, PHYSICAL_MONITOR[] a);
    static int brightTarget = -1; static volatile bool brightQuery; static bool brightStarted;
    static readonly System.Threading.AutoResetEvent brightWake = new System.Threading.AutoResetEvent(false);
    static void BrightnessCmd(string arg)
    {
        if (arg == "?") brightQuery = true;
        else { int v; if (!int.TryParse(arg, out v) || v < 0 || v > 100) return; System.Threading.Interlocked.Exchange(ref brightTarget, v); }
        lock (brightWake)
            if (!brightStarted) { brightStarted = true; var t = new System.Threading.Thread(BrightnessLoop); t.IsBackground = true; t.Start(); }
        brightWake.Set();
    }
    static void BrightnessLoop()
    {
        while (true)
        {
            brightWake.WaitOne();
            int target = System.Threading.Interlocked.Exchange(ref brightTarget, -1); bool q = brightQuery; brightQuery = false;
            if (target < 0 && !q) continue;
            int got = -1;
            try
            {
                MonEnumProc cb = (hm, dc, rc, d) =>
                {
                    uint n; if (!GetNumberOfPhysicalMonitorsFromHMONITOR(hm, out n) || n == 0) return true;
                    var a = new PHYSICAL_MONITOR[n]; if (!GetPhysicalMonitorsFromHMONITOR(hm, n, a)) return true;
                    foreach (var mon in a)
                    {
                        uint mn, cu, mx; if (!GetMonitorBrightness(mon.h, out mn, out cu, out mx) || mx <= mn) continue;
                        if (target >= 0) { cu = mn + (uint)Math.Round((mx - mn) * target / 100.0); if (!SetMonitorBrightness(mon.h, cu)) continue; }
                        if (got < 0) got = (int)Math.Round((cu - mn) * 100.0 / (mx - mn));
                    }
                    DestroyPhysicalMonitors(n, a); return true;
                };
                EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, cb, IntPtr.Zero);
                GC.KeepAlive(cb);
            }
            catch { }
            Say(got < 0 ? "{\"type\":\"brightness\",\"ok\":false}" : "{\"type\":\"brightness\",\"ok\":true,\"value\":" + got + "}");
            System.Threading.Thread.Sleep(50); // monitors need a breather between DDC writes; queued wheel steps coalesce meanwhile
        }
    }

    static void OpenDrive(char l)
    {
        lock (driveLabels) if (!driveLabels.ContainsKey(l)) return; // only drives we track (never an arbitrary path)
        try { if (Directory.Exists(l + ":\\")) System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe", l + ":\\") { UseShellExecute = false }); } catch { }
    }

    // Device arrival/removal on a message-only window in its own STA thread: batteries are re-read 2 s later.
    class DevWatcher : System.Windows.Forms.NativeWindow
    {
        public DevWatcher()
        {
            CreateHandle(new System.Windows.Forms.CreateParams { Parent = (IntPtr)(-3) });
            var f = Marshal.AllocHGlobal(32); // DEV_BROADCAST_DEVICEINTERFACE: size, DBT_DEVTYP_DEVICEINTERFACE, reserved, class guid (ignored), name
            for (int i = 0; i < 32; i += 4) Marshal.WriteInt32(f, i, 0);
            Marshal.WriteInt32(f, 0, 32); Marshal.WriteInt32(f, 4, 5);
            RegisterDeviceNotification(Handle, f, 4); // DEVICE_NOTIFY_ALL_INTERFACE_CLASSES (the filter is copied: freeing it is fine)
            Marshal.FreeHGlobal(f);
        }
        protected override void WndProc(ref System.Windows.Forms.Message m)
        {
            if (m.Msg == 0x0219 && ((int)m.WParam == 0x8000 || (int)m.WParam == 0x8004)) // WM_DEVICECHANGE: arrival / removal
                System.Threading.Interlocked.Exchange(ref devChangedAt, DateTime.Now.AddSeconds(2).Ticks); // debounced: a headset brings many interfaces
            base.WndProc(ref m);
        }
    }
    [DllImport("user32.dll")] static extern IntPtr RegisterDeviceNotification(IntPtr recipient, IntPtr filter, int flags);
    static long devChangedAt; // ticks: when to re-read devices after a connect/disconnect (0 = nothing pending)
    static DevWatcher devWatcher; // NativeWindow is weakly referenced: without this the listener dies at the first GC
    static void WatchDevices()
    {
        var t = new System.Threading.Thread(() => { devWatcher = new DevWatcher(); System.Windows.Forms.Application.Run(); });
        t.SetApartmentState(System.Threading.ApartmentState.STA);
        t.IsBackground = true; t.Start();
    }

    // "mediaapp": the app behind the media session (the dock's album art) comes to the front
    static void MediaApp()
    {
        try
        {
            var mgr = mediaMgr ?? Await(Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager.RequestAsync());
            var s = mgr.GetCurrentSession(); if (s == null) return;
            string id = s.SourceAppUserModelId ?? ""; if (id == "") return;
            string bare = id.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? id.Substring(0, id.Length - 4) : id;
            AppRef hit = null;
            lock (knownWins)
                foreach (var r in appRefs.Values)
                {
                    if (r.Wins.Count == 0) continue;
                    string exe = r.Exe != null ? Path.GetFileNameWithoutExtension(r.Exe) : null;
                    if ((r.Aumid != null && string.Equals(r.Aumid, id, StringComparison.OrdinalIgnoreCase)) ||
                        (exe != null && (string.Equals(exe, bare, StringComparison.OrdinalIgnoreCase) || bare.IndexOf(exe, StringComparison.OrdinalIgnoreCase) >= 0)))
                    { hit = r; break; }
                }
            if (hit != null) Focus(hit.Wins[0]);
            else if (id.Contains("!")) System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("shell:AppsFolder\\" + id) { UseShellExecute = true });
        }
        catch { }
    }

    // ---- Windows notifications (user, 2026-12-03: the island's alerts, now native toasts). An unpackaged app gets toasts
    // through an AppUserModelId registered under HKCU\Software\Classes\AppUserModelId (name + icon); no shortcut needed.
    const string ToastId = "OmegaWin.Dock";
    static readonly Dictionary<string, DateTime> toastAt = new Dictionary<string, DateTime>();
    static void RegisterToastId()
    {
        try
        {
            var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".omega"); Directory.CreateDirectory(dir);
            var icon = Path.Combine(dir, "omega-toast.png");
            if (!File.Exists(icon))
                using (var bmp = new System.Drawing.Bitmap(96, 96))
                using (var g = System.Drawing.Graphics.FromImage(bmp))
                using (var font = new System.Drawing.Font("Segoe UI Semibold", 46, System.Drawing.GraphicsUnit.Pixel))
                {
                    g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias; g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
                    g.FillEllipse(System.Drawing.Brushes.Black, 0, 0, 95, 95);
                    var fmt = new System.Drawing.StringFormat { Alignment = System.Drawing.StringAlignment.Center, LineAlignment = System.Drawing.StringAlignment.Center };
                    g.DrawString("\u03A9", font, System.Drawing.Brushes.White, new System.Drawing.RectangleF(0, 0, 96, 96), fmt);
                    bmp.Save(icon, System.Drawing.Imaging.ImageFormat.Png);
                }
            using (var k = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(@"Software\Classes\AppUserModelId\" + ToastId))
            { k.SetValue("DisplayName", "Omega"); k.SetValue("IconUri", icon); }
        }
        catch { }
    }
    static string Clean(string v, int max) { var b = new StringBuilder(); foreach (var ch in v ?? "") if (ch >= ' ') b.Append(ch); var r = b.ToString().Trim(); return r.Length > max ? r.Substring(0, max) : r; }
    static void Toast(string title, string body)
    {
        title = Clean(title, 120); body = Clean(body, 240); if (title == "") return;
        lock (toastAt)
        {
            DateTime at; if (toastAt.TryGetValue(title, out at) && (DateTime.Now - at).TotalMinutes < 10) return; // the same alert at most every 10 min
            toastAt[title] = DateTime.Now;
        }
        try
        {
            var xml = Windows.UI.Notifications.ToastNotificationManager.GetTemplateContent(Windows.UI.Notifications.ToastTemplateType.ToastText02);
            var t = xml.GetElementsByTagName("text");
            t[0].AppendChild(xml.CreateTextNode(title)); t[1].AppendChild(xml.CreateTextNode(body));
            Windows.UI.Notifications.ToastNotificationManager.CreateToastNotifier(ToastId).Show(new Windows.UI.Notifications.ToastNotification(xml));
        }
        catch { }
    }
    // RAM / GPU engines write their alerts to %USERPROFILE%\.omega\<kind>\events.jsonl; warnings and errors become toasts
    static readonly Dictionary<string, long> eventOffsets = new Dictionary<string, long>();
    static readonly List<FileSystemWatcher> eventWatchers = new List<FileSystemWatcher>();
    static readonly System.Text.RegularExpressions.Regex EventRx = new System.Text.RegularExpressions.Regex("^\\{\"type\":\"(?:gpu|ram)\",\"level\":\"(warn|error)\",\"title\":\"([^\"]*)\",\"sub\":\"([^\"]*)\"\\}$");
    static void WatchEngineEvents() { WatchEvents("gpu"); WatchEvents("ram"); }
    static void WatchEvents(string kind)
    {
        try
        {
            var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), @".omega\" + kind);
            Directory.CreateDirectory(dir);
            var file = Path.Combine(dir, "events.jsonl");
            lock (eventOffsets) eventOffsets[file] = File.Exists(file) ? new FileInfo(file).Length : 0; // only events from now on
            var w = new FileSystemWatcher(dir, "events.jsonl") { NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.Size | NotifyFilters.FileName };
            FileSystemEventHandler h = (o, e) => ReadEvents(file);
            w.Changed += h; w.Created += h; w.EnableRaisingEvents = true;
            eventWatchers.Add(w);
        }
        catch { }
    }
    static void ReadEvents(string file)
    {
        lock (eventOffsets)
        {
            try
            {
                using (var fs = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    long off = eventOffsets[file];
                    if (fs.Length < off) off = 0; // rotated
                    fs.Seek(off, SeekOrigin.Begin);
                    var text = new StreamReader(fs, Encoding.UTF8).ReadToEnd();
                    int end = text.LastIndexOf('\n'); if (end < 0) return; // wait for a complete line
                    eventOffsets[file] = off + Encoding.UTF8.GetByteCount(text.Substring(0, end + 1));
                    foreach (var line in text.Substring(0, end).Split('\n'))
                    {
                        var m = EventRx.Match(line.Trim());
                        if (m.Success) Toast(m.Groups[2].Value.Replace("\\\\", "\\"), m.Groups[3].Value.Replace("\\\\", "\\"));
                    }
                }
            }
            catch { }
        }
    }

    static void CheckArt()
    {
        if (mediaMgr == null) mediaMgr = Await(Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager.RequestAsync());
        var s = mediaMgr.GetCurrentSession();
        if (s == null) { if (artKey != "") { artKey = ""; Say("{\"type\":\"art\",\"key\":\"\",\"data\":null}"); } return; }
        var p = Await(s.TryGetMediaPropertiesAsync());
        string key = (p.Title ?? "") + "|" + (p.Artist ?? "");
        if (key == artKey) return;
        if (p.Thumbnail == null && artTries++ < 3) return; // apps often publish the thumbnail a moment after the title
        artTries = 0;
        string data = "null";
        if (p.Thumbnail != null)
        {
            byte[] raw;
            using (var ras = Await(p.Thumbnail.OpenReadAsync()))
            using (var reader = new Windows.Storage.Streams.DataReader(ras.GetInputStreamAt(0)))
            {
                uint n = Await(reader.LoadAsync((uint)Math.Min(ras.Size, 8 * 1024 * 1024)));
                raw = new byte[n]; reader.ReadBytes(raw);
            }
            using (var st = new MemoryStream(raw))
            using (var img = System.Drawing.Image.FromStream(st))
            using (var bmp = new System.Drawing.Bitmap(128, 128))
            using (var g = System.Drawing.Graphics.FromImage(bmp))
            using (var ms = new MemoryStream())
            {
                int side = Math.Min(img.Width, img.Height); // centre square crop (video thumbnails are 16:9)
                g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
                g.DrawImage(img, new System.Drawing.Rectangle(0, 0, 128, 128), (img.Width - side) / 2, (img.Height - side) / 2, side, side, System.Drawing.GraphicsUnit.Pixel);
                var enc = Array.Find(System.Drawing.Imaging.ImageCodecInfo.GetImageEncoders(), e => e.MimeType == "image/jpeg");
                var ep = new System.Drawing.Imaging.EncoderParameters(1);
                ep.Param[0] = new System.Drawing.Imaging.EncoderParameter(System.Drawing.Imaging.Encoder.Quality, 88L);
                bmp.Save(ms, enc, ep);
                data = "\"data:image/jpeg;base64," + Convert.ToBase64String(ms.ToArray()) + "\"";
            }
        }
        Say("{\"type\":\"art\",\"key\":\"" + Esc(key) + "\",\"data\":" + data + "}");
        artKey = key; // set after sending: a thumbnail that fails to decode is retried, not silently skipped
    }

    // ---------- performance mode ----------
    //   {"type":"perf","on":bool}  a game is running: widgets drop every effect, the agent stops optional polling and
    //   Windows' transparency + window animations are switched off; all restored ~3 s after it closes.
    // The original values are saved to %LOCALAPPDATA%\Omega\perf-restore.txt before changing anything, so a killed agent
    // still gets them back on its next start.
    static readonly string[] GameDirs = {
        @"\steamapps\common\", @"\epic games\", @"\riot games\", @"\xboxgames\", @"\gog galaxy\games\",
        @"\ubisoft game launcher\games\", @"\ea games\", @"\games\" }; // "\games\": custom library folders (D:\Games\rocketleague)
    // launchers and their background helpers live next to the games: they must not count as "a game is running"
    static readonly string[] LauncherDirs = { @"\riot client\", @"\epic games\launcher\", @"\epic online services\", @"\wallpaper_engine\", @"\battle.net\", @"\minecraft launcher\" };
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action, uint param, ref ANIMATIONINFO v, uint ini);
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action, uint param, ref int v, uint ini);
    [DllImport("user32.dll", EntryPoint = "SystemParametersInfo")] static extern bool SystemParametersInfoSet(uint action, uint param, IntPtr v, uint ini);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, IntPtr w, string l, uint flags, uint timeout, out IntPtr result);
    [StructLayout(LayoutKind.Sequential)] struct ANIMATIONINFO { public uint cbSize; public int iMinAnimate; }
    const string PersonalizeKey = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    static string RestoreFile { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Omega\perf-restore.txt"); } }

    // Image paths come from NtQuerySystemInformation(SystemProcessIdInformation): the kernel's own record of the process,
    // read WITHOUT opening any handle to it — games and their anti-cheat are never touched. Cached per pid; the process
    // list itself is a system snapshot (no handles either). Paths are NT device paths (\device\harddiskvolumeN\...),
    // which is fine for the folder-name matching below.
    [StructLayout(LayoutKind.Sequential)] struct UNICODE_STRING { public ushort Length, MaximumLength; public IntPtr Buffer; }
    [StructLayout(LayoutKind.Sequential)] struct SYSTEM_PROCESS_ID_INFORMATION { public IntPtr ProcessId; public UNICODE_STRING ImageName; }
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int cls, ref SYSTEM_PROCESS_ID_INFORMATION info, int len, out int ret);
    // No cache: one syscall per lookup is cheap, and a shared cache raced between the dock and main threads and went stale on recycled pids.
    static string ImagePath(int pid, StringBuilder unused)
    {
        string path = "";
        const int Max = 2048;
        var buf = Marshal.AllocHGlobal(Max);
        try
        {
            var info = new SYSTEM_PROCESS_ID_INFORMATION { ProcessId = (IntPtr)pid };
            info.ImageName.MaximumLength = Max; info.ImageName.Buffer = buf;
            int ret;
            if (NtQuerySystemInformation(0x58, ref info, Marshal.SizeOf(info), out ret) == 0 && info.ImageName.Length > 0)
                path = Marshal.PtrToStringUni(buf, info.ImageName.Length / 2).ToLowerInvariant();
        }
        finally { Marshal.FreeHGlobal(buf); }
        return path;
    }
    // null = nothing heavy; "game:<name>" = a game (widgets get fully out of the way); otherwise a heavy app's name.
    static string PerfReason()
    {
        if (Fullscreen()) return "game:fullscreen";
        // only the game IN FRONT counts (user, 2026-12-01: Alt+Tab out of a game must give the normal desktop back),
        // so one kernel lookup of the foreground process is enough: no process enumeration every second
        uint fgPid; GetWindowThreadProcessId(GetForegroundWindow(), out fgPid);
        var path = fgPid == 0 ? "" : ImagePath((int)fgPid, null);
        if (path == "") return null;
        foreach (var l in LauncherDirs) if (path.Contains(l)) return null;
        foreach (var d in GameDirs) if (path.Contains(d)) return "game:" + Path.GetFileNameWithoutExtension(path);
        return null;
    }

    static readonly object PerfLock = new object();
    // Only one --watch agent may own the performance-mode state (a widget reload can briefly run two):
    // the other one neither applies nor restores it, so it cannot undo a live game's settings.
    static System.Threading.Mutex perfMutex;
    static bool PerfOwner()
    {
        if (perfMutex != null) return true;
        bool created; var m = new System.Threading.Mutex(false, @"Local\OmegaPerfMode", out created);
        try { if (!m.WaitOne(0)) { m.Dispose(); return false; } } catch (System.Threading.AbandonedMutexException) { }
        perfMutex = m; return true;
    }

    static void BroadcastTheme() { IntPtr r; SendMessageTimeout((IntPtr)0xFFFF, 0x1A, IntPtr.Zero, "ImmersiveColorSet", 2, 500, out r); }
    static void PerfApply()
    {
        lock (PerfLock) {
        if (!PerfOwner()) return;
        if (File.Exists(RestoreFile)) return; // already applied (or a previous run died): keep the original values
        var ai = new ANIMATIONINFO { cbSize = 8 }; SystemParametersInfo(0x0048, 8, ref ai, 0);      // SPI_GETANIMATION
        int client = 1; SystemParametersInfo(0x1042, 0, ref client, 0);                            // SPI_GETCLIENTAREAANIMATION
        int menu = 1; SystemParametersInfo(0x1002, 0, ref menu, 0);                                 // SPI_GETMENUANIMATION
        object tr; using (var k = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(PersonalizeKey)) tr = k == null ? null : k.GetValue("EnableTransparency");
        Directory.CreateDirectory(Path.GetDirectoryName(RestoreFile));
        File.WriteAllText(RestoreFile, ai.iMinAnimate + "\n" + client + "\n" + (tr == null ? "" : tr.ToString()) + "\n" + menu);
        var off = new ANIMATIONINFO { cbSize = 8, iMinAnimate = 0 }; SystemParametersInfo(0x0049, 8, ref off, 2); // SPI_SETANIMATION, send change (not persisted)
        SystemParametersInfoSet(0x1043, 0, IntPtr.Zero, 2);                                         // SPI_SETCLIENTAREAANIMATION off (Explorer content animation pauses)
        SystemParametersInfoSet(0x1003, 0, IntPtr.Zero, 2);                                         // SPI_SETMENUANIMATION off (menu animations pause)
        using (var k = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(PersonalizeKey)) k.SetValue("EnableTransparency", 0, Microsoft.Win32.RegistryValueKind.DWord);
        BroadcastTheme();
        }
    }
    static void PerfRestore()
    {
        lock (PerfLock)
        {
            if (!File.Exists(RestoreFile) || !PerfOwner()) return;
            try
            {
                var v = File.ReadAllText(RestoreFile).Split('\n');
                var ai = new ANIMATIONINFO { cbSize = 8, iMinAnimate = int.Parse(v[0]) }; SystemParametersInfo(0x0049, 8, ref ai, 2);
                SystemParametersInfoSet(0x1043, 0, (IntPtr)int.Parse(v[1]), 2);
                if (v.Length > 3 && v[3].Trim() != "") SystemParametersInfoSet(0x1003, 0, (IntPtr)int.Parse(v[3]), 2);
                using (var k = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(PersonalizeKey))
                {
                    if (v.Length > 2 && v[2].Trim() != "") k.SetValue("EnableTransparency", int.Parse(v[2]), Microsoft.Win32.RegistryValueKind.DWord);
                    else k.DeleteValue("EnableTransparency", false); // it did not exist before: Windows' default (on) again
                }
                BroadcastTheme();
                File.Delete(RestoreFile); // only after a successful restore: a bad read keeps the original values for a retry
            }
            catch (FormatException) { try { File.Delete(RestoreFile); } catch { } }          // truncated file: nothing to restore
            catch (IndexOutOfRangeException) { try { File.Delete(RestoreFile); } catch { } }
            catch { }
        }
    }

    static int Watch()
    {
        HookTaskbarForeground();
        WatchChrome();
        WatchApps();
        WatchAttention();
        WatchWinNumbers();
        WatchDevices();
        WatchWinEvents();
        RegisterToastId();
        WatchEngineEvents();
        var refresh = new System.Threading.AutoResetEvent(false);
        var reader = new System.Threading.Thread(() =>
        {
            string line;
            while ((line = Console.In.ReadLine()) != null)
            {
                var cmd = line.Trim();
                if (cmd == "refresh") { resendChrome = true; resendMain = true; resendApps = true; trashState = -1; refresh.Set(); appsWake.Set(); }
                else if (cmd == "nohot") { noHot = true; resendChrome = true; chromeWake.Set(); }
                else if (cmd == "noart") noArt = true;
                else if (cmd == "quick") WinKey(0x41);
                else if (cmd == "notif") WinKey(0x4E);
                else if (cmd == "raise") RaiseTray();
                else if (cmd.Length == 7 && cmd.StartsWith("eject ") && cmd[6] >= 'A' && cmd[6] <= 'Z') EjectDrive(cmd[6]);
                else if (cmd.StartsWith("brightness ")) BrightnessCmd(cmd.Substring(11));
                else if (cmd.StartsWith("audioout ") && cmd.Length < 200) SetAudioOutput(cmd.Substring(9));
                else if (cmd == "habitundo") HabitUndo();
                else if (cmd.StartsWith("activate ") && cmd.Length < 40) ActivateWindow(cmd.Substring(9));
                else if (cmd.StartsWith("launch ") && cmd.Length < 20) LaunchPin(cmd.Substring(7));
                else if (cmd == "startmenu") StartMenu();
                else if (cmd.StartsWith("place ") && cmd.Length < 60) PlaceDock(cmd.Substring(6));
                else if (cmd.StartsWith("menu ") && cmd.Length < 500) MenuFor(cmd.Substring(5));
                else if (cmd.StartsWith("jl ") && cmd.Length < 10) RunJump(cmd.Substring(3));
                else if (cmd.StartsWith("open ") && cmd.Length < 500) OpenNew(cmd.Substring(5));
                else if (cmd.StartsWith("close ") && cmd.Length < 500) CloseApp(cmd.Substring(6));
                else if (cmd.StartsWith("pin ") && cmd.Length < 500) PinApp(cmd.Substring(4), true);
                else if (cmd.StartsWith("unpin ") && cmd.Length < 500) PinApp(cmd.Substring(6), false);
                else if (cmd == "showdesktop") ShowDesktop();
                else if (cmd.StartsWith("order ") && cmd.Length < 400) SetOrder(cmd.Substring(6));
                else if (cmd.StartsWith("dropopen ") && cmd.Length < 2000) DropOpen(cmd.Substring(9));
                else if (cmd.StartsWith("preview ") && cmd.Length < 600) PreviewCmd(cmd.Substring(8));
                else if (cmd.StartsWith("region ") && cmd.Length < 20) RegionDock(cmd.Substring(7));
                else if (cmd == "mediaapp") MediaApp();
                else if (cmd.StartsWith("focus ") && cmd.Length < 40) FocusCmd(cmd.Substring(6));
                else if (cmd.StartsWith("runas ") && cmd.Length < 500) OpenAdmin(cmd.Substring(6));
                else if (cmd.StartsWith("trash ") && cmd.Length < 2000) TrashPath(cmd.Substring(6));
                else if (cmd == "trashopen") TrashOpen();
                else if (cmd == "trashempty") TrashEmpty();
                else if (cmd.StartsWith("toast ") && cmd.Length < 500) { var a = cmd.Substring(6).Split('\t'); Toast(a[0], a.Length > 1 ? a[1] : ""); }
                else if (cmd == "taskmgr") { try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("taskmgr.exe") { UseShellExecute = true }); } catch { } }
                else if (cmd.Length == 11 && cmd.StartsWith("opendrive ") && cmd[10] >= 'A' && cmd[10] <= 'Z') OpenDrive(cmd[10]);
            }
            PerfRestore(); // Zebar closed: never leave Windows without transparency/animations
            Environment.Exit(0);
        });
        reader.IsBackground = true; reader.Start();

        PerfRestore(); // values left behind by a run that was killed while a game was open
        bool? fs = null; var nextPoll = DateTime.MinValue; bool force = true; int tick = 0;
        bool perf = false, game = false, perfAnnounced = false, offAnnounced = false; var perfOffSince = DateTime.MaxValue;
        while (true)
        {
            gameRunning = game;
            if (resendMain) { resendMain = false; fs = null; perfAnnounced = false; offAnnounced = false; }
            // games only, and only while in front (user, 2026-12-01: heavy apps / an Alt+Tabbed game kept the desktop in performance mode)
            if (true) // every second: the game coming to / leaving the front is felt at once
            {
                var reason = PerfReason();
                bool isGame = reason != null && reason.StartsWith("game:");
                if (reason != null)
                {
                    perfOffSince = DateTime.MaxValue;
                    if (!perf) { perf = true; try { PerfApply(); } catch { } }
                    if (isGame != game || !perfAnnounced)
                    {   // "game": the widgets hide completely (nothing of ours is drawn over a game or near its anti-cheat)
                        game = isGame; perfAnnounced = true;
                        Say("{\"type\":\"perf\",\"on\":true,\"game\":" + (game ? "true" : "false") + ",\"why\":\"" + Esc(reason) + "\"}");
                    }
                }
                else if (!perf && !offAnnounced) { offAnnounced = true; Say("{\"type\":\"perf\",\"on\":false,\"game\":false}"); } // first scan done: nothing heavy
                else if (perf)
                {   // 3 s grace (was 8): enough for a launcher handing over, short enough to feel instant after closing the game
                    if (perfOffSince == DateTime.MaxValue) perfOffSince = DateTime.Now;
                    else if ((DateTime.Now - perfOffSince).TotalSeconds >= 1.5) /* 1.5 s: a quick Alt+Tab peek doesn't flap the desktop */ { perf = false; game = false; perfAnnounced = false; offAnnounced = true; PerfRestore(); Say("{\"type\":\"perf\",\"on\":false,\"game\":false}"); }
                }
            }
            try { HabitTick(); } catch { } // intent engine: two calls per second (default output id, foreground app)
            CheckDrives();
            if (tick % 3 == 0 && !game) { try { CheckTrash(); } catch { } }
            if (tick % 15 == 5) CloseHiddenZebarSettings();
            bool artTick = tick++ % 2 == 0;   // counted every pass: "noart" once froze tick at 0 and the trash check ran every second
            if (!noArt && artTick && fs != true && !perf) { try { CheckArt(); } catch { mediaMgr = null; } }
            bool now = Fullscreen();
            if (now != fs) { fs = now; Say("{\"type\":\"fullscreen\",\"on\":" + (now ? "true" : "false") + "}"); }
            long dc = System.Threading.Interlocked.Read(ref devChangedAt);
            bool devDue = dc != 0 && DateTime.Now.Ticks >= dc;
            if (devDue) System.Threading.Interlocked.CompareExchange(ref devChangedAt, 0, dc);
            if (force || devDue || DateTime.Now >= nextPoll)
            {
                if (!now && !perf) Say("{\"type\":\"batteries\"," + Snapshot().Substring(1)); // skip device I/O while gaming / working
                nextPoll = DateTime.Now.AddSeconds(30);
            }
            force = refresh.WaitOne(1000); // true = "refresh" requested; false = 1 s tick for the full-screen check
        }
    }

    static string Snapshot()
    {
        var json = new StringBuilder("{\"devices\":["); bool first = true;
        List<Dev> devs;
        try { devs = AllDevices(); } catch { devs = new List<Dev>(); }

        // Bluetooth: one entry per physical device (ContainerId); name comes from its main BTHENUM/BTHLE node.
        var seen = new HashSet<string>();
        foreach (var d in devs)
        {
            if (d.Battery < 0 || d.Battery > 100 || d.Container == null || !seen.Add(d.Container)) continue;
            string name = null, ids = ""; uint cod = 0; bool? conn = null;
            foreach (var o in devs)
            {
                if (o.Container != d.Container) continue;
                ids += o.Id + ";"; if (o.Cod != 0) cod = o.Cod;
                if (o.Connected.HasValue) conn = (conn ?? false) || o.Connected.Value;
                if (name == null && (o.Id.StartsWith("BTHENUM\\DEV_") || o.Id.StartsWith("BTHLE\\DEV_"))) name = o.Name;
            }
            name = CleanName(name ?? d.Name);
            Emit(json, ref first, "bt:" + d.Container, name, Kind(name, cod, ids.ToUpperInvariant()), d.Battery, null, conn ?? true, "bluetooth"); // no connection info (old driver): assume connected, as before
        }

        try { Compx(devs, json, ref first); } catch { }
        json.Append("]}");
        return json.ToString();
    }
}
