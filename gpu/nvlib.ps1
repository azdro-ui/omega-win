# Omega GPU: thin wrapper over NVIDIA's official NVAPI Driver Settings (DRS) API, the same database the NVIDIA Control
# Panel / NVIDIA App edit. Function ids and struct layouts from github.com/NVIDIA/nvapi (MIT): nvapi_interface.h,
# nvapi.h (NVDRS_SETTING_V1, NVDRS_PROFILE_V1, NVDRS_APPLICATION_V3), NvApiDriverSettings.h (setting ids).
# Dot-source me. Nothing here patches or touches driver files: every change goes through NvAPI_DRS_* calls.
if (-not ('Drs' -as [type])) {
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Drs {
  [DllImport("nvapi64.dll", EntryPoint = "nvapi_QueryInterface")] static extern IntPtr Q(uint id);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int D0();
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DOutPtr(out IntPtr s);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DS(IntPtr s);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DSStr(IntPtr s, [MarshalAs(UnmanagedType.LPWStr)] string path);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DSOutPtr(IntPtr s, out IntPtr p);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DGet(IntPtr s, IntPtr prof, uint id, byte[] setting);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DSet(IntPtr s, IntPtr prof, byte[] setting);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DRestoreOne(IntPtr s, IntPtr prof, uint id);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DFindApp(IntPtr s, [MarshalAs(UnmanagedType.LPWStr)] string app, out IntPtr prof, byte[] application);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DEnum(IntPtr s, IntPtr prof, uint start, ref uint count, byte[] settings);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DProfInfo(IntPtr s, IntPtr prof, byte[] info);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DNameFromId(uint id, byte[] name);
  static T F<T>(uint id) where T : class { var p = Q(id); if (p == IntPtr.Zero) throw new Exception("NVAPI function 0x" + id.ToString("X8") + " unavailable"); return (T)(object)Marshal.GetDelegateForFunctionPointer(p, typeof(T)); }

  public const int SettingSize = 12320, ProfileSize = 4116, AppSize = 16392; // NVDRS_APPLICATION_V2 (V3 is rejected with -9 by driver 621)
  public const uint SettingVer = SettingSize | (1u << 16), ProfileVer = ProfileSize | (1u << 16), AppVer = AppSize | (2u << 16);
  static IntPtr session = IntPtr.Zero;
  public static int Open() { int rc = F<D0>(0x0150e828)(); if (rc != 0) return rc; rc = F<DOutPtr>(0x0694d52e)(out session); if (rc != 0) return rc; return F<DS>(0x375dbd6b)(session); }
  public static void Close() { if (session != IntPtr.Zero) { F<DS>(0xdad9cff8)(session); session = IntPtr.Zero; } }
  public static int SaveToFile(string path) { return F<DSStr>(0x2be25df8)(session, path); }
  public static int LoadFromFileAndCommit(string path) { int rc = F<DSStr>(0xd3ede889)(session, path); return rc != 0 ? rc : F<DS>(0xfcbc7e14)(session); }
  public static int Commit() { return F<DS>(0xfcbc7e14)(session); }
  public static IntPtr Base() { IntPtr p; int rc = F<DSOutPtr>(0xda8466a0)(session, out p); if (rc != 0) throw new Exception("GetBaseProfile " + rc); return p; }
  public static IntPtr Global() { IntPtr p; int rc = F<DSOutPtr>(0x617bff9f)(session, out p); if (rc != 0) throw new Exception("GetCurrentGlobalProfile " + rc); return p; }
  public static IntPtr FindApp(string exe) { var app = new byte[AppSize]; BitConverter.GetBytes(AppVer).CopyTo(app, 0); IntPtr p; int rc = F<DFindApp>(0xeee566b2)(session, exe, out p, app); return rc == 0 ? p : IntPtr.Zero; }
  public static string ProfileName(IntPtr prof) { var b = new byte[ProfileSize]; BitConverter.GetBytes(ProfileVer).CopyTo(b, 0); int rc = F<DProfInfo>(0x61cd6fd6)(session, prof, b); return rc == 0 ? Str(b, 4, 4096) : "rc " + rc; }
  static string Str(byte[] b, int off, int len) { var s = Encoding.Unicode.GetString(b, off, len); int z = s.IndexOf('\0'); return z >= 0 ? s.Substring(0, z) : s; }
  public static string SettingName(uint id) { var b = new byte[4096]; return F<DNameFromId>(0xd61cbe6e)(id, b) == 0 ? Str(b, 0, 4096) : ""; }
  // Returns "location|type|current|predefined" or "" when the setting is not set anywhere for this profile. location: 0 current profile, 1 global, 2 base, 3 default
  public static string Get(IntPtr prof, uint id) {
    var s = new byte[SettingSize]; BitConverter.GetBytes(SettingVer).CopyTo(s, 0);
    int rc = F<DGet>(0x73bf8338)(session, prof, id, s); if (rc == -160) return "padrão"; if (rc != 0) return "rc " + rc; // -160 NVAPI_SETTING_NOT_FOUND: driver default applies
    return Describe(s, 0);
  }
  static string Describe(byte[] s, int o) {
    uint type = BitConverter.ToUInt32(s, o + 4104), loc = BitConverter.ToUInt32(s, o + 4108), predefValid = BitConverter.ToUInt32(s, o + 4116);
    string cur = type == 0 ? "0x" + BitConverter.ToUInt32(s, o + 8220).ToString("X8") : type == 3 ? Str(s, o + 8220, 4096) : "(binary)";
    string pre = predefValid != 0 && type == 0 ? "0x" + BitConverter.ToUInt32(s, o + 4120).ToString("X8") : "-";
    return loc + "|" + type + "|" + cur + "|" + pre;
  }
  public static int SetDword(IntPtr prof, uint id, uint value) {
    var s = new byte[SettingSize]; BitConverter.GetBytes(SettingVer).CopyTo(s, 0);
    BitConverter.GetBytes(id).CopyTo(s, 4100); BitConverter.GetBytes(0u).CopyTo(s, 4104); BitConverter.GetBytes(value).CopyTo(s, 8220);
    return F<DSet>(0x577dd202)(session, prof, s);
  }
  public static int RestoreDefault(IntPtr prof, uint id) { return F<DRestoreOne>(0x53f0381e)(session, prof, id); }
  // every setting stored in a profile: "id|name|location|type|current|predefined"
  public static List<string> Enum(IntPtr prof) {
    var list = new List<string>(); uint start = 0;
    while (true) {
      uint count = 32; var buf = new byte[SettingSize * 32];
      for (int i = 0; i < 32; i++) BitConverter.GetBytes(SettingVer).CopyTo(buf, i * SettingSize);
      int rc = F<DEnum>(0xae3039da)(session, prof, start, ref count, buf);
      if (rc != 0 || count == 0) break;
      for (int i = 0; i < count; i++) { int o = i * SettingSize; uint id = BitConverter.ToUInt32(buf, o + 4100); list.Add("0x" + id.ToString("X8") + "|" + Str(buf, o + 4, 4096) + "|" + Describe(buf, o)); }
      start += count; if (count < 32) break;
    }
    return list;
  }
}
'@
}
# Settings this layer manages (ids from NvApiDriverSettings.h)
$NvSettings = [ordered]@{
  PowerMode = 0x1057EB71; VSync = 0x00A879CF; MaxPreRendered = 0x007BA09E; FpsLimiter = 0x10835002
  ShaderCache = 0x00198FFF; ShaderCacheMaxSize = 0x00AC8497; GSyncGlobal = 0x1194F158; GSyncApp = 0x10A879CF
  ThreadedOptimization = 0x20C1221E
}
