// Omega dock — the agent side of the single pill that replaces the taskbar (user, 2026-12-01: "one pill, no side widget").
//   {"type":"apps","pins":[{"k":key,"n":name}],"run":[{"k":key,"n":name,"w":[[hwnd,"title"],..],"a":bool}]}  on change
//   {"type":"icon","k":key,"d":"data:image/png;base64,..."}  once per app: the shell's own 64 px icon (Store apps too)
//   stdin: "activate <hwnd>" (taskbar toggle: in front -> minimize, else bring to front), "launch <i>" (pin i), "startmenu"
// Windows are listed like Alt+Tab (visible, not cloaked / tool / owned). Apps are grouped by AppUserModelID — what the
// taskbar groups by — or by exe path. Process paths come from the kernel's record (no process handle: games/anti-cheat untouched).
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;

static partial class OmegaBattery
{
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool attach);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern uint QueryDosDevice(string dev, StringBuilder target, int max);

    // ---- property stores: AppUserModelID of a window / a pinned shortcut
    [StructLayout(LayoutKind.Sequential)] struct PKEY { public Guid fmtid; public uint pid; public PKEY(string g, uint p) { fmtid = new Guid(g); pid = p; } }
    [StructLayout(LayoutKind.Explicit, Size = 24)] struct PROPVARIANT { [FieldOffset(0)] public ushort vt; [FieldOffset(8)] public IntPtr p; }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore { [PreserveSig] int GetCount(out uint n); [PreserveSig] int GetAt(uint i, out PKEY k); [PreserveSig] int GetValue(ref PKEY k, out PROPVARIANT v); }
    [DllImport("shell32.dll")] static extern int SHGetPropertyStoreForWindow(IntPtr h, ref Guid iid, out IPropertyStore ps);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern int SHGetPropertyStoreFromParsingName(string path, IntPtr bc, int flags, ref Guid iid, out IPropertyStore ps);
    [DllImport("ole32.dll")] static extern int PropVariantClear(ref PROPVARIANT v);
    static PKEY AumidKey = new PKEY("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3", 5), TargetKey = new PKEY("B9B4B3FC-2B51-4A42-B5D8-324146AFCF25", 2);
    static string PropString(IPropertyStore ps, PKEY k)
    {
        if (ps == null) return null; PROPVARIANT v;
        try { if (ps.GetValue(ref k, out v) != 0) return null; var s = v.vt == 31 && v.p != IntPtr.Zero ? Marshal.PtrToStringUni(v.p) : null; PropVariantClear(ref v); return string.IsNullOrEmpty(s) ? null : s; }
        catch { return null; }
    }
    static string WindowAumid(IntPtr h)
    {
        var iid = typeof(IPropertyStore).GUID; IPropertyStore ps = null;
        try { return SHGetPropertyStoreForWindow(h, ref iid, out ps) == 0 ? PropString(ps, AumidKey) : null; }
        finally { if (ps != null) Marshal.ReleaseComObject(ps); }
    }

    // ---- kernel device path (\device\harddiskvolume3\...) -> C:\...
    static Dictionary<string, string> dosMap;
    static string DosPath(string dev)
    {
        if (dosMap == null) { dosMap = new Dictionary<string, string>(); var sb = new StringBuilder(260); for (char c = 'A'; c <= 'Z'; c++) if (QueryDosDevice(c + ":", sb, 260) > 0) dosMap[sb.ToString().ToLowerInvariant()] = c + ":"; }
        foreach (var kv in dosMap) if (dev.StartsWith(kv.Key + "\\")) return kv.Value + dev.Substring(kv.Key.Length);
        return dev;
    }

    // ---- 64 px icon from the shell (exe, .lnk or shell:AppsFolder\<aumid>), alpha kept, as a PNG data URL
    [StructLayout(LayoutKind.Sequential)] struct SIZE { public int cx, cy; }
    [ComImport, Guid("BCC18B79-BA16-442F-80C4-8A59C30C463B"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItemImageFactory { [PreserveSig] int GetImage(SIZE size, int flags, out IntPtr hbmp); }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern int SHCreateItemFromParsingName(string path, IntPtr bc, ref Guid iid, out IShellItemImageFactory f);
    [StructLayout(LayoutKind.Sequential)] struct BITMAPINFOHEADER { public int biSize, biWidth, biHeight; public short biPlanes, biBitCount; public int biCompression, biSizeImage, biXPelsPerMeter, biYPelsPerMeter, biClrUsed, biClrImportant; }
    [StructLayout(LayoutKind.Sequential)] struct BMP { public int bmType, bmWidth, bmHeight, bmWidthBytes; public short bmPlanes, bmBitsPixel; public IntPtr bmBits; }
    [DllImport("gdi32.dll")] static extern int GetObject(IntPtr h, int size, ref BMP b);
    [DllImport("gdi32.dll")] static extern int GetDIBits(IntPtr dc, IntPtr bmp, uint start, uint lines, byte[] bits, ref BITMAPINFOHEADER bi, uint usage);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
    static string IconData(string parsingName)
    {
        IShellItemImageFactory f = null; IntPtr hb = IntPtr.Zero;
        try
        {
            var iid = typeof(IShellItemImageFactory).GUID;
            if (SHCreateItemFromParsingName(parsingName, IntPtr.Zero, ref iid, out f) != 0 || f.GetImage(new SIZE { cx = 64, cy = 64 }, 0x1 | 0x4, out hb) != 0) return null; // BIGGERSIZEOK | ICONONLY
            var bm = new BMP(); GetObject(hb, Marshal.SizeOf(typeof(BMP)), ref bm);
            int w = bm.bmWidth, h = Math.Abs(bm.bmHeight); var px = new byte[w * h * 4];
            var bi = new BITMAPINFOHEADER { biSize = 40, biWidth = w, biHeight = -h, biPlanes = 1, biBitCount = 32 }; // top-down
            var dc = CreateCompatibleDC(IntPtr.Zero); GetDIBits(dc, hb, 0, (uint)h, px, ref bi, 0); DeleteDC(dc);
            using (var b = new Bitmap(w, h, PixelFormat.Format32bppPArgb))
            {
                var d = b.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.WriteOnly, PixelFormat.Format32bppPArgb);
                for (int y = 0; y < h; y++) Marshal.Copy(px, y * w * 4, new IntPtr(d.Scan0.ToInt64() + (long)y * d.Stride), w * 4);
                b.UnlockBits(d);
                using (var ms = new MemoryStream()) { b.Save(ms, ImageFormat.Png); return "data:image/png;base64," + Convert.ToBase64String(ms.ToArray()); }
            }
        }
        catch { return null; }
        finally { if (hb != IntPtr.Zero) DeleteObject(hb); if (f != null) Marshal.ReleaseComObject(f); }
    }

    // ---- pinned apps: the taskbar's own pin folder
    class Pin { public string Key, Name, Lnk, Target; }
    static List<Pin> pins = new List<Pin>(); static DateTime pinsRead = DateTime.MinValue;
    static readonly string PinDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), @"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    static List<Pin> ReadPins()
    {
        var list = new List<Pin>(); if (!Directory.Exists(PinDir)) return list;
        // shortcut: order by creation time ≈ pin order; the taskbar's exact order lives in an undocumented registry blob
        foreach (var f in new DirectoryInfo(PinDir).GetFiles("*.lnk").OrderBy(x => x.CreationTimeUtc))
        {
            var iid = typeof(IPropertyStore).GUID; IPropertyStore ps = null; string aumid = null, target = null;
            try { if (SHGetPropertyStoreFromParsingName(f.FullName, IntPtr.Zero, 0, ref iid, out ps) == 0) { aumid = PropString(ps, AumidKey); target = PropString(ps, TargetKey); } }
            catch { }
            finally { if (ps != null) Marshal.ReleaseComObject(ps); }
            var key = aumid ?? (target ?? f.FullName).ToLowerInvariant();
            list.Add(new Pin { Key = key, Name = Path.GetFileNameWithoutExtension(f.Name), Lnk = f.FullName, Target = target == null ? null : target.ToLowerInvariant() });
        }
        return list;
    }

    // ---- running apps (Alt+Tab rules)
    static readonly HashSet<IntPtr> knownWins = new HashSet<IntPtr>();
    static readonly Dictionary<string, string> iconSent = new Dictionary<string, string>(); // key -> data (kept for "refresh")
    static readonly Dictionary<string, string> exeNames = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
    static volatile bool resendApps;
    static string AppName(string exe, string fallback)
    {
        string n; if (exeNames.TryGetValue(exe, out n)) return n;
        try { var d = System.Diagnostics.FileVersionInfo.GetVersionInfo(exe).FileDescription; n = string.IsNullOrWhiteSpace(d) ? null : d.Trim(); } catch { }
        n = n ?? Path.GetFileNameWithoutExtension(exe); exeNames[exe] = n; return n;
    }
    class RunApp { public string Key, Name, Icon, Exe, Aumid; public List<KeyValuePair<IntPtr, string>> Wins = new List<KeyValuePair<IntPtr, string>>(); }
    static List<RunApp> ListApps(out string activeKey)
    {
        var apps = new Dictionary<string, RunApp>(); var order = new List<string>(); var fg = GetForegroundWindow(); string act = null;
        EnumWindows((h, l) =>
        {
            if (!IsWindowVisible(h) || GetWindow(h, 4) != IntPtr.Zero) return true;                 // GW_OWNER: dialogs belong to their app
            int ex = GetWindowLong(h, -20); if ((ex & 0x80) != 0 || (ex & 0x08000000) != 0) return true; // TOOLWINDOW / NOACTIVATE
            int cloaked; if (DwmGetWindowAttribute(h, 14, out cloaked, 4) == 0 && cloaked != 0) return true;
            var cls = new StringBuilder(64); GetClassName(h, cls, 64); var c = cls.ToString();
            if (c == "Progman" || c == "WorkerW" || c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd" || c == "Windows.UI.Core.CoreWindow") return true;
            var title = new StringBuilder(256); if (GetWindowText(h, title, 256) == 0) return true;
            uint pid; GetWindowThreadProcessId(h, out pid); var dev = ImagePath((int)pid, null); if (dev == "") return true;
            var exe = DosPath(dev);
            var fn = Path.GetFileNameWithoutExtension(exe); if (fn.Equals("zebar", StringComparison.OrdinalIgnoreCase) || fn.Equals("omega-battery", StringComparison.OrdinalIgnoreCase)) return true; // ourselves
            var aumid = WindowAumid(h) ?? PackagedAumid(pid, exe);
            var key = aumid ?? exe.ToLowerInvariant();
            // the pin and its window can carry different ids (Opera GX: AUMID on one, exe path on the other): same exe = same app
            if (!pins.Exists(p => p.Key == key)) { var byExe = pins.Find(p => p.Target == exe.ToLowerInvariant()); if (byExe != null) key = byExe.Key; }
            RunApp a;
            if (!apps.TryGetValue(key, out a))
            {
                var name = aumid != null ? ShellName("shell:AppsFolder\\" + aumid) ?? AppName(exe, title.ToString()) : AppName(exe, title.ToString());
                apps[key] = a = new RunApp { Key = key, Name = name, Icon = aumid != null ? "shell:AppsFolder\\" + aumid : exe, Exe = exe.ToLowerInvariant(), Aumid = aumid }; order.Add(key);
            }
            a.Wins.Add(new KeyValuePair<IntPtr, string>(h, title.ToString()));
            if (h == fg) act = key;
            return true;
        }, IntPtr.Zero);
        activeKey = act;
        return order.Select(k => apps[k]).ToList();
    }
    static void WatchApps()
    {
        var t = new System.Threading.Thread(() =>
        {
            string last = null;
            while (true)
            {
                try
                {
                    if ((DateTime.Now - pinsRead).TotalSeconds > 10) { pins = Ordered(ReadPins()); pinsRead = DateTime.Now; }
                    string act; var run = ListApps(out act);
                    var refs = new Dictionary<string, AppRef>();
                    foreach (var p in pins) refs[p.Key] = new AppRef { Key = p.Key, PinLnk = p.Lnk, Exe = p.Target != null && p.Target.EndsWith(".exe") ? p.Target : null };
                    foreach (var a in run) { AppRef r; if (!refs.TryGetValue(a.Key, out r)) refs[a.Key] = r = new AppRef { Key = a.Key }; r.Exe = a.Exe; r.Aumid = a.Aumid; r.Wins = a.Wins.Select(w => w.Key).ToList(); }
                    lock (knownWins) { knownWins.Clear(); foreach (var a in run) foreach (var w in a.Wins) knownWins.Add(w.Key); appRefs = refs; }
                    var pinNames = pins.ToDictionary(p => p.Key, p => p.Name);
                    var js = new StringBuilder("{\"type\":\"apps\",\"pins\":[");
                    js.Append(string.Join(",", pins.Select(p => "{\"k\":\"" + Esc(p.Key) + "\",\"n\":\"" + Esc(p.Name) + "\"}").ToArray()));
                    js.Append("],\"run\":[");
                    js.Append(string.Join(",", run.Select(a => "{\"k\":\"" + Esc(a.Key) + "\",\"n\":\"" + Esc(pinNames.ContainsKey(a.Key) ? pinNames[a.Key] : a.Name) + "\",\"a\":" + (a.Key == act ? "true" : "false") +
                        ",\"w\":[" + string.Join(",", a.Wins.Select(w => "[" + w.Key.ToInt64() + ",\"" + Esc(w.Value) + "\"]").ToArray()) + "]}").ToArray()));
                    js.Append("]}");
                    // icons first (once per app), then the list that refers to them
                    foreach (var p in pins) if (!iconSent.ContainsKey(p.Key)) { var d = IconData(p.Lnk); iconSent[p.Key] = d; if (d != null) Say("{\"type\":\"icon\",\"k\":\"" + Esc(p.Key) + "\",\"d\":\"" + d + "\"}"); }
                    foreach (var a in run) if (!iconSent.ContainsKey(a.Key)) { var d = IconData(a.Icon); iconSent[a.Key] = d; if (d != null) Say("{\"type\":\"icon\",\"k\":\"" + Esc(a.Key) + "\",\"d\":\"" + d + "\"}"); }
                    if (resendApps) { resendApps = false; last = null; foreach (var kv in iconSent) if (kv.Value != null) Say("{\"type\":\"icon\",\"k\":\"" + Esc(kv.Key) + "\",\"d\":\"" + kv.Value + "\"}"); }
                    var s = js.ToString(); if (s != last) { last = s; Say(s); }
                }
                catch { }
                // woken by window events (WatchWinEvents) and by pin/unpin from the dock; the 30 s timeout only catches what they
                // miss (pin folder edited by hand). It was 2 s: a full rescan (every window's AUMID through COM) every ~2 s even
                // with nothing happening = the agent's largest cost (A/B 2026-12-04, 5 copies side by side: 1.11 -> 0.82 % of a core)
                appsWake.WaitOne(30000);
                System.Threading.Thread.Sleep(gameRunning ? 400 : 120); // a burst (one window opening fires several events) becomes one refresh
            }
        });
        t.IsBackground = true; t.Start();
    }

    // ---- commands
    static void ActivateWindow(string arg)
    {
        long v; if (!long.TryParse(arg, out v)) return; var h = new IntPtr(v);
        lock (knownWins) if (!knownWins.Contains(h)) return; // only windows we listed ourselves
        if (GetForegroundWindow() == h && !IsIconic(h)) { ShowWindow(h, 6); return; } // SW_MINIMIZE: the taskbar toggle
        Focus(h);
    }
    // "focus <hwnd>": the wheel stepping through an app's windows (no minimize toggle)
    static void FocusCmd(string arg) { long v; if (!long.TryParse(arg, out v)) return; var h = new IntPtr(v); lock (knownWins) if (!knownWins.Contains(h)) return; Focus(h); }
    // bring a window to the front (restored if minimized), no minimize toggle
    static void Focus(IntPtr h)
    {
        if (IsIconic(h)) ShowWindow(h, 9); // SW_RESTORE
        uint pid; uint fgThread = GetWindowThreadProcessId(GetForegroundWindow(), out pid), me = GetCurrentThreadId();
        AttachThreadInput(me, fgThread, true); SetForegroundWindow(h); BringWindowToTop(h); AttachThreadInput(me, fgThread, false);
    }
    static void LaunchPin(string arg)
    {
        int i; var list = pins; if (!int.TryParse(arg, out i) || i < 0 || i >= list.Count) return;
        try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(list[i].Lnk) { UseShellExecute = true }); } catch { }
    }
    // "place x y w h" (physical px): move + resize the dock window in ONE SetWindowPos. Tauri's separate setPosition/setSize
    // left a frame with the pill out of place every time the window grew for the hover label (user: "it blinks").
    static void PlaceDock(string arg)
    {
        var a = arg.Split(' '); int x, y, w, h;
        if (a.Length != 4 || !int.TryParse(a[0], out x) || !int.TryParse(a[1], out y) || !int.TryParse(a[2], out w) || !int.TryParse(a[3], out h)) return;
        if (w < 40 || h < 20 || w > 4000 || h > 1200) return;
        // the Zebar pill is moved here; the native dock (dock/) places itself and only reports its band
        var win = FindWindow(null, "Zebar - omega / tray");
        if (win != IntPtr.Zero) SetWindowPos(win, IntPtr.Zero, x, y, w, h, 0x0014); // NOZORDER | NOACTIVATE
        uint dpi = win != IntPtr.Zero ? GetDpiForWindow(win) : 0; if (dpi == 0) dpi = 96;
        dockL = x; dockR = x + w; dockB = y + h; dockTop = dockB - (int)Math.Round(58 * dpi / 96.0); // the pill: 54 px + 4 px gap
    }
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
    // where the pill sits on screen (physical px), for intellihide; dockB == 0 until the first "place"
    static volatile int dockL, dockR, dockTop, dockB;
    static bool CoversDock(RECT f) { return dockB > 0 && f.l < dockR && f.r > dockL && f.b > dockTop && f.t < dockB; }
    // "region <top>": the window only exists below <top> physical px (0 = everywhere). The dock window always keeps room
    // for the hover label (resizing it on hover blinked: WebView2 repaints a frame late); outside the hover that empty band
    // is cut out of the window, so clicks there reach the app behind.
    [DllImport("gdi32.dll")] static extern IntPtr CreateRectRgn(int l, int t, int r, int b);
    [DllImport("user32.dll")] static extern int SetWindowRgn(IntPtr h, IntPtr rgn, bool redraw);
    static void RegionDock(string arg)
    {
        int top; if (!int.TryParse(arg, out top) || top < 0 || top > 1000) return;
        var win = FindWindow(null, "Zebar - omega / tray"); RECT r; if (win == IntPtr.Zero || !GetWindowRect(win, out r)) return;
        SetWindowRgn(win, top == 0 ? IntPtr.Zero : CreateRectRgn(0, top, r.r - r.l, r.b - r.t), true); // the system owns the region
    }
    // Zebar creates its settings window ("Tauri App") hidden at startup, and it keeps a whole second WebView2 (~130 MB:
    // browser, GPU, renderer...) alive for nothing (measured 2026-12-03: 324 -> 188 MB). Closed while hidden; never when
    // the user has it open. Zebar, the dock and the agent keep running (checked).
    static void CloseHiddenZebarSettings()
    {
        var dock = FindWindow(null, "Zebar - omega / tray"); if (dock == IntPtr.Zero) return; // the dock first
        var h = FindWindow("Tauri Window", "Tauri App"); if (h == IntPtr.Zero || IsWindowVisible(h)) return;
        uint zp, hp; GetWindowThreadProcessId(dock, out zp); GetWindowThreadProcessId(h, out hp);
        if (zp == hp) PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero); // WM_CLOSE
    }
    static void StartMenu() { keybd_event(0x5B, 0, 0, UIntPtr.Zero); keybd_event(0x5B, 0, 2, UIntPtr.Zero); }

    // ---- display names of Store / AUMID apps ("SnippingTool.exe" -> "Ferramenta de Captura")
    [ComImport, Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItem { void BindToHandler(); void GetParent(); [PreserveSig] int GetDisplayName(uint sigdn, out IntPtr name); }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "SHCreateItemFromParsingName")] static extern int SHCreateItem(string path, IntPtr bc, ref Guid iid, out IShellItem item);
    static readonly Dictionary<string, string> shellNames = new Dictionary<string, string>();
    static string ShellName(string parsing)
    {
        string n; if (shellNames.TryGetValue(parsing, out n)) return n;
        IShellItem it = null;
        try { var iid = typeof(IShellItem).GUID; IntPtr p; if (SHCreateItem(parsing, IntPtr.Zero, ref iid, out it) == 0 && it.GetDisplayName(0, out p) == 0) { n = Marshal.PtrToStringUni(p); Marshal.FreeCoTaskMem(p); } }
        catch { }
        finally { if (it != null) Marshal.ReleaseComObject(it); }
        if (n != null && (n.Contains("\\") || n.Contains("!"))) n = null; // not a friendly name
        shellNames[parsing] = n; return n;
    }

    // Store apps whose window carries no AUMID (Snipping Tool): ask the process (read-only query, only for \WindowsApps\ exes)
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern int GetApplicationUserModelId(IntPtr h, ref uint len, StringBuilder id);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    static readonly Dictionary<uint, string> pkgAumid = new Dictionary<uint, string>();
    static string PackagedAumid(uint pid, string exe)
    {
        if (exe.IndexOf("\\windowsapps\\", StringComparison.OrdinalIgnoreCase) < 0) return null;
        string a; if (pkgAumid.TryGetValue(pid, out a)) return a;
        IntPtr h = OpenProcess(0x1000, false, (int)pid); // QUERY_LIMITED_INFORMATION
        if (h != IntPtr.Zero) try { uint len = 260; var sb = new StringBuilder(260); if (GetApplicationUserModelId(h, ref len, sb) == 0) a = sb.ToString(); } finally { CloseHandle(h); }
        pkgAumid[pid] = a; return a;
    }

    // ---- what each app key maps to (for menu / open / close / pin), refreshed with every list
    class AppRef { public string Key, Exe, Aumid, PinLnk; public List<IntPtr> Wins = new List<IntPtr>(); }
    static Dictionary<string, AppRef> appRefs = new Dictionary<string, AppRef>();

    // ---- jump lists: the tasks an app registers for its taskbar menu (Opera: "Nova janela privativa")
    // Each %APPDATA%\...\CustomDestinations\*.customDestinations-ms file embeds the app's shortcuts back to back; they are carved
    // out to temp .lnk files and read through the shell (title, target), and the file whose shortcuts launch this app's exe wins.
    class JumpTask { public string Title, Lnk; }
    static readonly Dictionary<string, KeyValuePair<DateTime, List<JumpTask>>> jlCache = new Dictionary<string, KeyValuePair<DateTime, List<JumpTask>>>();
    static readonly Dictionary<string, string> jlRun = new Dictionary<string, string>(); // menu id -> temp .lnk
    static PKEY TitleKey = new PKEY("F29F85E0-4FF9-1068-AB91-08002B27B3D9", 2);
    [DllImport("shlwapi.dll", CharSet = CharSet.Unicode)] static extern int SHLoadIndirectString(string src, StringBuilder buf, int len, IntPtr reserved);
    static List<JumpTask> CarveJumpFile(string file)
    {
        var res = new List<JumpTask>(); var b = File.ReadAllBytes(file);
        byte[] sig = { 0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46 };
        var starts = new List<int>();
        for (int i = 0; i <= b.Length - sig.Length; i++) { int j = 0; while (j < sig.Length && b[i + j] == sig[j]) j++; if (j == sig.Length) starts.Add(i); }
        var dir = Path.Combine(Path.GetTempPath(), "omega-jumplists"); Directory.CreateDirectory(dir);
        for (int k = 0; k < starts.Count; k++)
        {
            int end = k + 1 < starts.Count ? starts[k + 1] : b.Length;
            var lnk = Path.Combine(dir, Path.GetFileNameWithoutExtension(file) + "-" + k + ".lnk");
            File.WriteAllBytes(lnk, b.Skip(starts[k]).Take(end - starts[k]).ToArray());
            var iid = typeof(IPropertyStore).GUID; IPropertyStore ps = null; string title = null, target = null;
            try { if (SHGetPropertyStoreFromParsingName(lnk, IntPtr.Zero, 0, ref iid, out ps) == 0) { title = PropString(ps, TitleKey); target = PropString(ps, TargetKey); } }
            catch { }
            finally { if (ps != null) Marshal.ReleaseComObject(ps); }
            if (title != null && title.StartsWith("@")) { var sb = new StringBuilder(260); if (SHLoadIndirectString(title, sb, 260, IntPtr.Zero) == 0) title = sb.ToString(); }
            if (string.IsNullOrEmpty(title)) continue;
            res.Add(new JumpTask { Title = title, Lnk = lnk });
            if (target != null) res[res.Count - 1].Lnk = lnk + "|" + target.ToLowerInvariant();
        }
        return res;
    }
    static List<JumpTask> JumpTasks(string exe)
    {
        var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), @"Microsoft\Windows\Recent\CustomDestinations");
        if (exe == null || !Directory.Exists(dir)) return new List<JumpTask>();
        exe = exe.ToLowerInvariant(); var needle = Encoding.Unicode.GetBytes(Path.GetFileName(exe));
        // newest first; a cheap byte search for the exe name before carving anything
        foreach (var f in new DirectoryInfo(dir).GetFiles("*.customDestinations-ms").OrderByDescending(x => x.LastWriteTimeUtc))
        {
            KeyValuePair<DateTime, List<JumpTask>> c;
            if (!jlCache.TryGetValue(f.FullName, out c) || c.Key != f.LastWriteTimeUtc)
            {
                var raw = File.ReadAllBytes(f.FullName); var lower = Encoding.Unicode.GetBytes(Encoding.Unicode.GetString(raw).ToLowerInvariant());
                bool mentions = false; for (int i = 0; i <= lower.Length - needle.Length && !mentions; i += 2) { int j = 0; while (j < needle.Length && lower[i + j] == needle[j]) j++; mentions = j == needle.Length; }
                c = new KeyValuePair<DateTime, List<JumpTask>>(f.LastWriteTimeUtc, mentions ? CarveJumpFile(f.FullName) : new List<JumpTask>());
                jlCache[f.FullName] = c;
            }
            var mine = c.Value.Where(t => t.Lnk.EndsWith("|" + exe)).ToList();
            // the "Tasks" category comes last in the file: reversed, the app's own tasks lead like in the native menu
            if (mine.Count > 0) return c.Value.Select(t => new JumpTask { Title = t.Title, Lnk = t.Lnk.Split('|')[0] }).Reverse().Take(12).ToList();
        }
        return new List<JumpTask>();
    }
    static void MenuFor(string key)
    {
        AppRef r; lock (knownWins) appRefs.TryGetValue(key, out r); if (r == null) return;
        var pin = pins.Find(p => p.Key == key);
        var tasks = JumpTasks(r.Exe ?? (pin != null ? pin.Target : null));
        var js = new StringBuilder("{\"type\":\"menu\",\"k\":\"" + Esc(key) + "\",\"tasks\":[");
        for (int i = 0; i < tasks.Count; i++) { var id = "j" + i; jlRun[id] = tasks[i].Lnk; js.Append((i > 0 ? "," : "") + "{\"id\":\"" + id + "\",\"t\":\"" + Esc(tasks[i].Title) + "\"}"); }
        js.Append("],\"pinned\":" + (r.PinLnk != null ? "true" : "false") + ",\"wins\":" + r.Wins.Count + ",\"canPin\":" + (r.Exe != null && r.Aumid == null ? "true" : "false") + "}");
        Say(js.ToString());
    }
    static void RunJump(string id) { string lnk; if (jlRun.TryGetValue(id, out lnk) && File.Exists(lnk)) try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(lnk) { UseShellExecute = true }); } catch { } }
    static void OpenNew(string key)
    {
        AppRef r; lock (knownWins) appRefs.TryGetValue(key, out r); if (r == null) return;
        var target = r.PinLnk ?? (r.Aumid != null ? "shell:AppsFolder\\" + r.Aumid : r.Exe); if (target == null) return;
        try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(target) { UseShellExecute = true }); } catch { }
    }
    // Ctrl+Shift+click: a new window as administrator (the UAC prompt is Windows' own; cancelling it does nothing)
    static void OpenAdmin(string key)
    {
        AppRef r; lock (knownWins) appRefs.TryGetValue(key, out r); if (r == null || r.Aumid != null) return; // Store apps can't
        var target = r.Exe ?? r.PinLnk; if (target == null) return;
        try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(target) { UseShellExecute = true, Verb = "runas" }); } catch { }
    }
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    static void CloseApp(string key) { AppRef r; lock (knownWins) appRefs.TryGetValue(key, out r); if (r != null) foreach (var h in r.Wins) PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero); } // WM_CLOSE: the app may still ask to save
    // pin = a shortcut in the taskbar's own pin folder (what this dock reads); unpin = that shortcut removed
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class ShellLinkCo { }
    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellLinkW { void GetPath(); void GetIDList(); void SetIDList(); void GetDescription(); void SetDescription(); void GetWorkingDirectory(); [PreserveSig] int SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string d); void GetArguments(); void SetArguments(); void GetHotkey(); void SetHotkey(); void GetShowCmd(); void SetShowCmd(); void GetIconLocation(); void SetIconLocation(); void SetRelativePath(); void Resolve(); [PreserveSig] int SetPath([MarshalAs(UnmanagedType.LPWStr)] string p); }
    static void PinApp(string key, bool pin)
    {
        AppRef r; lock (knownWins) appRefs.TryGetValue(key, out r); if (r == null) return;
        try
        {
            if (!pin) { if (r.PinLnk != null && r.PinLnk.StartsWith(PinDir, StringComparison.OrdinalIgnoreCase)) File.Delete(r.PinLnk); }
            else if (r.Exe != null && r.Aumid == null)
            {
                var sl = (IShellLinkW)new ShellLinkCo(); sl.SetPath(r.Exe); sl.SetWorkingDirectory(Path.GetDirectoryName(r.Exe));
                var name = AppName(r.Exe, null); foreach (var c in Path.GetInvalidFileNameChars()) name = name.Replace(c, '_');
                ((System.Runtime.InteropServices.ComTypes.IPersistFile)sl).Save(Path.Combine(PinDir, name + ".lnk"), true);
                Marshal.ReleaseComObject(sl);
            }
        }
        catch { }
        pinsRead = DateTime.MinValue; appsWake.Set(); // re-read the pin folder now
    }
    static void ShowDesktop() { try { var t = Type.GetTypeFromProgID("Shell.Application"); var sh = Activator.CreateInstance(t); t.InvokeMember("ToggleDesktop", System.Reflection.BindingFlags.InvokeMethod, null, sh, null); Marshal.ReleaseComObject(sh); } catch { } }

    // ---- window events instead of polling: the app list and the dock's show/hide state are refreshed when a top-level
    // window appears, disappears, is renamed, moves, minimizes or takes the foreground (out-of-context WinEvent hooks,
    // delivered to this thread's message loop; nothing is injected into other processes)
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint flags);
    static WinEventProc winEventCb; // kept alive: the hooks call it for the life of the process
    static readonly System.Threading.AutoResetEvent appsWake = new System.Threading.AutoResetEvent(false), chromeWake = new System.Threading.AutoResetEvent(false);
    static void WinEvent(uint ev, IntPtr h, int obj, int child)
    {
        if (ev >= 0x8000 && (obj != 0 || child != 0 || h == IntPtr.Zero)) return; // the window itself, not its parts
        // show / uncloak / foreground / restore / move-end can bring a new window in; anything else (destroy, hide, rename,
        // move, cloak, minimize) only matters for a window the dock already lists (short-lived IME/GDI+ helper windows of
        // other apps fire bursts of these)
        bool mayAdd = ev == 0x8002 || ev == 0x8018 || ev == 0x0003 || ev == 0x0017 || ev == 0x000B;
        if (mayAdd) { if (ev >= 0x8000 && GetAncestor(h, 2) != h) return; }
        else { bool known; lock (knownWins) known = knownWins.Contains(h); if (!known) return; }
        if (ev != 0x800B) appsWake.Set();   // a move doesn't change the app list
        if (ev != 0x800C) chromeWake.Set(); // a title doesn't move anything
    }
    static void WatchWinEvents()
    {
        var t = new System.Threading.Thread(() =>
        {
            winEventCb = (hk, ev, h, obj, child, th, tm) => WinEvent(ev, h, obj, child);
            // foreground · move/size end · minimize · destroy/show/hide · location/name · cloak/uncloak (virtual desktops, Store apps)
            uint[] ranges = { 0x0003, 0x0003, 0x000A, 0x000B, 0x0016, 0x0017, 0x8001, 0x8003, 0x800B, 0x800C, 0x8017, 0x8018 };
            for (int i = 0; i < ranges.Length; i += 2) SetWinEventHook(ranges[i], ranges[i + 1], IntPtr.Zero, winEventCb, 0, 0, 2); // OUTOFCONTEXT | SKIPOWNPROCESS
            System.Windows.Forms.Application.Run();
        });
        t.IsBackground = true; t.SetApartmentState(System.Threading.ApartmentState.STA); t.Start();
    }

    // ---- Recycle Bin on the dock: state (empty/full), open, empty (Windows' own confirmation), files dropped on it
    //   {"type":"trash","full":true}
    [StructLayout(LayoutKind.Sequential)] struct SHQUERYRBINFO { public int cbSize; public long size, items; }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern int SHQueryRecycleBin(string root, ref SHQUERYRBINFO info);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern int SHEmptyRecycleBin(IntPtr hwnd, string root, uint flags);
    static int trashState = -1; // -1 unknown, 0 empty, 1 full
    static void CheckTrash()
    {
        var q = new SHQUERYRBINFO { cbSize = Marshal.SizeOf(typeof(SHQUERYRBINFO)) };
        if (SHQueryRecycleBin(null, ref q) != 0) return;
        int now = q.items > 0 ? 1 : 0;
        if (now != trashState) { trashState = now; Say("{\"type\":\"trash\",\"full\":" + (now == 1 ? "true" : "false") + "}"); }
    }
    static void TrashOpen() { try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe", "shell:RecycleBinFolder") { UseShellExecute = false }); } catch { } }
    static void TrashEmpty() { if (trashState == 1) SHEmptyRecycleBin(IntPtr.Zero, null, 0); CheckTrash(); } // flags 0: Windows asks "are you sure"
    // "trash <path>": a file or folder dragged onto the bin goes to the Recycle Bin (recoverable), never deleted for good
    static void TrashPath(string path)
    {
        try
        {
            if (File.Exists(path)) Microsoft.VisualBasic.FileIO.FileSystem.DeleteFile(path, Microsoft.VisualBasic.FileIO.UIOption.OnlyErrorDialogs, Microsoft.VisualBasic.FileIO.RecycleOption.SendToRecycleBin);
            else if (Directory.Exists(path)) Microsoft.VisualBasic.FileIO.FileSystem.DeleteDirectory(path, Microsoft.VisualBasic.FileIO.UIOption.OnlyErrorDialogs, Microsoft.VisualBasic.FileIO.RecycleOption.SendToRecycleBin);
        }
        catch { } // in use / cancelled in the error dialog
        CheckTrash();
    }

    // ---- "app wants attention": the shell hook the taskbar itself uses (HSHELL_FLASH)
    //   {"type":"attn","h":hwnd}
    [DllImport("user32.dll")] static extern bool RegisterShellHookWindow(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessage(string s);
    class ShellHook : System.Windows.Forms.NativeWindow
    {
        readonly uint msg;
        public ShellHook() { CreateHandle(new System.Windows.Forms.CreateParams()); msg = RegisterWindowMessage("SHELLHOOK"); RegisterShellHookWindow(Handle); }
        protected override void WndProc(ref System.Windows.Forms.Message m)
        {
            if (m.Msg == (int)msg && ((int)m.WParam.ToInt64() & 0x7FFF) == 6 && ((int)m.WParam.ToInt64() & 0x8000) != 0) // HSHELL_FLASH = HSHELL_REDRAW | HSHELL_HIGHBIT
                Say("{\"type\":\"attn\",\"h\":" + m.LParam.ToInt64() + "}");
            base.WndProc(ref m);
        }
    }
    static void WatchAttention()
    {
        var t = new System.Threading.Thread(() =>
        {
            try { preview = new PreviewForm(); var h = preview.Handle; new ShellHook(); System.Windows.Forms.Application.Run(); } catch { }
        });
        t.IsBackground = true; t.SetApartmentState(System.Threading.ApartmentState.STA); t.Start();
    }

    // ---- dock order: pins can be dragged; the order lives in %USERPROFILE%\.omega\dock-order.txt (shortcut file names)
    static readonly string OrderFile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), @".omega\dock-order.txt");
    static List<Pin> Ordered(List<Pin> list)
    {
        List<string> order; try { order = File.Exists(OrderFile) ? File.ReadAllLines(OrderFile).ToList() : new List<string>(); } catch { order = new List<string>(); }
        return list.Select((p, i) => new { p, i, o = order.IndexOf(Path.GetFileName(p.Lnk)) }).OrderBy(x => x.o < 0 ? 1000 + x.i : x.o).Select(x => x.p).ToList();
    }
    static void SetOrder(string arg) // "order 2,0,1,3": the new order as indexes of the current pin list
    {
        var cur = pins; var idx = arg.Split(',').Select(s => { int v; return int.TryParse(s, out v) ? v : -1; }).ToList();
        if (idx.Count != cur.Count || idx.Distinct().Count() != cur.Count || idx.Any(i => i < 0 || i >= cur.Count)) return;
        try { File.WriteAllLines(OrderFile, idx.Select(i => Path.GetFileName(cur[i].Lnk)).ToArray()); } catch { }
        pinsRead = DateTime.MinValue; appsWake.Set();
    }
    // ---- a file dropped on an icon: open it with that app ("dropopen <key>\t<path>")
    static void DropOpen(string arg)
    {
        var a = arg.Split('\t'); if (a.Length != 2 || !(File.Exists(a[1]) || Directory.Exists(a[1]))) return;
        AppRef r; lock (knownWins) appRefs.TryGetValue(a[0], out r); if (r == null) return;
        try
        {
            if (r.Exe != null && r.Aumid == null) System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(r.Exe, "\"" + a[1] + "\"") { UseShellExecute = true });
            else System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(a[1]) { UseShellExecute = true }); // Store app: let Windows pick its handler
        }
        catch { }
    }
    // the dock's items in its own order: pins, then the other open apps (what Win+1..9 counts)
    static List<string> DockKeys()
    {
        var keys = pins.Select(p => p.Key).ToList(); lock (knownWins) keys.AddRange(appRefs.Values.Where(r => r.Wins.Count > 0 && !keys.Contains(r.Key)).Select(r => r.Key));
        return keys;
    }
    static void ActivateItem(int n)
    {
        var keys = DockKeys(); if (n < 0 || n >= keys.Count) return;
        AppRef r; lock (knownWins) appRefs.TryGetValue(keys[n], out r);
        if (r != null && r.Wins.Count > 0) ActivateWindow(r.Wins[0].ToInt64().ToString());
        else { int pi = pins.FindIndex(p => p.Key == keys[n]); if (pi >= 0) LaunchPin(pi.ToString()); }
    }

    // ---- Win+1..9 in the dock's order. The taskbar's own handler follows ITS (now hidden) order; a low-level keyboard hook
    // takes Win+digit first. Never during a game (no hook installed at all while one is in front: anti-cheat safety).
    delegate IntPtr LLProc(int code, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int id, LLProc proc, IntPtr mod, uint thread);
    [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h, int code, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int vk);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandle(string name);
    static LLProc llProc; static IntPtr llHook = IntPtr.Zero;
    static IntPtr OnKey(int code, IntPtr w, IntPtr l)
    {
        if (code >= 0 && ((int)w == 0x100 || (int)w == 0x104)) // WM_KEYDOWN / WM_SYSKEYDOWN
        {
            int vk = Marshal.ReadInt32(l);
            bool win = (GetAsyncKeyState(0x5B) & 0x8000) != 0 || (GetAsyncKeyState(0x5C) & 0x8000) != 0;
            bool other = (GetAsyncKeyState(0x10) & 0x8000) != 0 || (GetAsyncKeyState(0x11) & 0x8000) != 0 || (GetAsyncKeyState(0x12) & 0x8000) != 0;
            if (win && !other && vk >= 0x31 && vk <= 0x39)
            {
                int n = vk - 0x31;
                keybd_event(0xE8, 0, 0, UIntPtr.Zero); keybd_event(0xE8, 0, 2, UIntPtr.Zero); // unassigned "mask" key: Win released alone would open Start
                System.Threading.ThreadPool.QueueUserWorkItem(_ => ActivateItem(n));
                return (IntPtr)1; // swallowed: the hidden taskbar's order does not apply
            }
        }
        return CallNextHookEx(llHook, code, w, l);
    }
    static void WatchWinNumbers()
    {
        var t = new System.Threading.Thread(() =>
        {
            llProc = OnKey;
            var timer = new System.Windows.Forms.Timer { Interval = 1000 };
            timer.Tick += (o, e) =>
            {
                bool want = !gameRunning; // a game in front: no hook at all
                if (want && llHook == IntPtr.Zero) llHook = SetWindowsHookEx(13, llProc, GetModuleHandle(null), 0); // WH_KEYBOARD_LL
                else if (!want && llHook != IntPtr.Zero) { UnhookWindowsHookEx(llHook); llHook = IntPtr.Zero; }
            };
            timer.Start(); System.Windows.Forms.Application.Run();
        });
        t.IsBackground = true; t.SetApartmentState(System.Threading.ApartmentState.STA); t.Start();
    }

    // ---- live window previews: DWM thumbnails (the taskbar's own technique) in a small native window above the icon
    //   "preview <key> <x> <y>" (physical px: icon centre, top of the pill) / "preview -" to hide
    [StructLayout(LayoutKind.Sequential)] struct DWM_THUMBNAIL_PROPERTIES { public int dwFlags; public RECT rcDestination, rcSource; public byte opacity; public int fVisible, fSourceClientAreaOnly; }
    [DllImport("dwmapi.dll")] static extern int DwmRegisterThumbnail(IntPtr dest, IntPtr src, out IntPtr thumb);
    [DllImport("dwmapi.dll")] static extern int DwmUnregisterThumbnail(IntPtr thumb);
    [DllImport("dwmapi.dll")] static extern int DwmUpdateThumbnailProperties(IntPtr thumb, ref DWM_THUMBNAIL_PROPERTIES p);
    [DllImport("dwmapi.dll")] static extern int DwmQueryThumbnailSourceSize(IntPtr thumb, out SIZE s);
    [DllImport("gdi32.dll")] static extern IntPtr CreateRoundRectRgn(int l, int t, int r, int b, int w, int h);
    class PreviewForm : System.Windows.Forms.Form
    {
        readonly List<IntPtr> thumbs = new List<IntPtr>(); readonly List<KeyValuePair<System.Drawing.Rectangle, IntPtr>> hits = new List<KeyValuePair<System.Drawing.Rectangle, IntPtr>>();
        readonly List<string> titles = new List<string>(); public DateTime HideAt = DateTime.MaxValue; public string Key;
        public PreviewForm()
        {
            FormBorderStyle = System.Windows.Forms.FormBorderStyle.None; ShowInTaskbar = false; TopMost = true; StartPosition = System.Windows.Forms.FormStartPosition.Manual;
            BackColor = System.Drawing.Color.FromArgb(18, 18, 20); DoubleBuffered = true;
            var tick = new System.Windows.Forms.Timer { Interval = 120 }; tick.Tick += (o, e) => { if (Visible && DateTime.Now > HideAt && !Bounds.Contains(System.Windows.Forms.Cursor.Position)) HideNow(); }; tick.Start();
            MouseClick += (o, e) =>
            {   // the X on a preview closes that window (WM_CLOSE: the app may still ask to save); elsewhere brings it front
                foreach (var h in hits) if (CloseBox(h.Key).Contains(e.Location)) { PostMessage(h.Value, 0x0010, IntPtr.Zero, IntPtr.Zero); HideNow(); return; }
                foreach (var h in hits) if (h.Key.Contains(e.Location)) { ActivateWindow(h.Value.ToInt64().ToString()); HideNow(); return; }
            };
            MouseLeave += (o, e) => HideAt = DateTime.Now.AddMilliseconds(250);
        }
        protected override bool ShowWithoutActivation { get { return true; } }
        protected override System.Windows.Forms.CreateParams CreateParams { get { var p = base.CreateParams; p.ExStyle |= 0x08000000 | 0x80 | 0x8; return p; } } // NOACTIVATE | TOOLWINDOW | TOPMOST
        static System.Drawing.Rectangle CloseBox(System.Drawing.Rectangle tile) { return new System.Drawing.Rectangle(tile.Right - 20, tile.Y + 1, 18, 18); }
        public void HideNow() { foreach (var t in thumbs) DwmUnregisterThumbnail(t); thumbs.Clear(); hits.Clear(); Hide(); Key = null; }
        public void ShowFor(string key, List<IntPtr> wins, List<string> names, int cx, int top)
        {
            HideAt = DateTime.MaxValue; if (Key == key && Visible) return;
            foreach (var t in thumbs) DwmUnregisterThumbnail(t); thumbs.Clear(); hits.Clear(); titles.Clear(); Key = key;
            const int W = 232, H = 140, PAD = 10, TITLE = 22;
            int n = Math.Min(wins.Count, 4), width = PAD + n * (W + PAD), height = PAD + TITLE + H + PAD;
            Bounds = new System.Drawing.Rectangle(Math.Max(0, cx - width / 2), top - height - 10, width, height);
            Region = System.Drawing.Region.FromHrgn(CreateRoundRectRgn(0, 0, width + 1, height + 1, 22, 22));
            for (int i = 0; i < n; i++)
            {
                IntPtr th; if (DwmRegisterThumbnail(Handle, wins[i], out th) != 0) continue;
                SIZE src; DwmQueryThumbnailSourceSize(th, out src);
                double k = Math.Min(W / (double)Math.Max(1, src.cx), H / (double)Math.Max(1, src.cy)); int tw = (int)(src.cx * k), tht = (int)(src.cy * k);
                int x0 = PAD + i * (W + PAD) + (W - tw) / 2, y0 = PAD + TITLE + (H - tht) / 2;
                var p = new DWM_THUMBNAIL_PROPERTIES { dwFlags = 0x1 | 0x4 | 0x8 | 0x10, rcDestination = new RECT { l = x0, t = y0, r = x0 + tw, b = y0 + tht }, opacity = 255, fVisible = 1, fSourceClientAreaOnly = 0 };
                DwmUpdateThumbnailProperties(th, ref p); thumbs.Add(th);
                hits.Add(new KeyValuePair<System.Drawing.Rectangle, IntPtr>(new System.Drawing.Rectangle(PAD + i * (W + PAD), PAD, W, TITLE + H), wins[i]));
                titles.Add(i < names.Count ? names[i] : "");
            }
            Show(); Invalidate();
        }
        protected override void OnPaint(System.Windows.Forms.PaintEventArgs e)
        {
            using (var f = new System.Drawing.Font("Segoe UI Variable Text", 9f)) using (var b = new System.Drawing.SolidBrush(System.Drawing.Color.FromArgb(235, 235, 240)))
                for (int i = 0; i < hits.Count; i++)
                {
                    e.Graphics.DrawString("✕", f, b, CloseBox(hits[i].Key).X + 3, CloseBox(hits[i].Key).Y + 1);
                    e.Graphics.DrawString(titles[i], f, b, new System.Drawing.RectangleF(hits[i].Key.X + 2, hits[i].Key.Y, hits[i].Key.Width - 26, 18), new System.Drawing.StringFormat { Trimming = System.Drawing.StringTrimming.EllipsisCharacter, FormatFlags = System.Drawing.StringFormatFlags.NoWrap });
                }
        }
    }
    static PreviewForm preview;
    static void PreviewCmd(string arg)
    {
        if (preview == null) return;
        if (arg == "-") { preview.BeginInvoke(new Action(() => preview.HideAt = DateTime.Now.AddMilliseconds(300))); return; }
        var a = arg.Split(' '); int x, y; if (a.Length < 3 || !int.TryParse(a[a.Length - 2], out x) || !int.TryParse(a[a.Length - 1], out y)) return;
        var key = string.Join(" ", a.Take(a.Length - 2).ToArray());
        AppRef r; lock (knownWins) appRefs.TryGetValue(key, out r); if (r == null || r.Wins.Count == 0 || gameRunning) return;
        var wins = r.Wins.ToList(); var names = wins.Select(h => { var sb = new StringBuilder(256); GetWindowText(h, sb, 256); return sb.ToString(); }).ToList();
        preview.BeginInvoke(new Action(() => preview.ShowFor(key, wins, names, x, y)));
    }

    static bool DockSelfTest()
    {
        string act; var run = ListApps(out act); var p = ReadPins();
        var icon = run.Count > 0 ? IconData(run[0].Icon) : null;
        Console.WriteLine(string.Format("dock: {0} apps abertos ({1}), {2} fixados, ícone 64 px: {3}", run.Count, string.Join(", ", run.Take(5).Select(a => a.Name).ToArray()), p.Count, icon != null ? (icon.Length / 1024) + " KB" : "falhou"));
        var opera = run.Find(a => a.Exe != null && a.Exe.EndsWith("opera.exe"));
        if (opera != null) Console.WriteLine("dock: tarefas do Opera no clique direito: " + string.Join(" · ", JumpTasks(opera.Exe).Select(t => t.Title).ToArray()));
        return run.Count > 0 && icon != null;
    }
}
