# Omega GPU: read-only probe of the official NVIDIA interfaces shipped with the driver (NVML + NVAPI). Changes nothing.
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Nvml {
  const string L = "nvml.dll";
  [DllImport(L)] public static extern int nvmlInit_v2();
  [DllImport(L)] public static extern int nvmlShutdown();
  [DllImport(L)] public static extern int nvmlSystemGetDriverVersion(StringBuilder v, uint len);
  [DllImport(L)] public static extern int nvmlSystemGetNVMLVersion(StringBuilder v, uint len);
  [DllImport(L)] public static extern int nvmlDeviceGetHandleByIndex_v2(uint i, out IntPtr d);
  [DllImport(L)] public static extern int nvmlDeviceGetName(IntPtr d, StringBuilder n, uint len);
  [DllImport(L)] public static extern int nvmlDeviceGetTemperature(IntPtr d, int sensor, out uint t);
  [DllImport(L)] public static extern int nvmlDeviceGetPowerUsage(IntPtr d, out uint mw);
  [DllImport(L)] public static extern int nvmlDeviceGetEnforcedPowerLimit(IntPtr d, out uint mw);
  [DllImport(L)] public static extern int nvmlDeviceGetPowerManagementLimitConstraints(IntPtr d, out uint min, out uint max);
  [DllImport(L)] public static extern int nvmlDeviceGetClockInfo(IntPtr d, int type, out uint mhz);
  [DllImport(L)] public static extern int nvmlDeviceGetMaxClockInfo(IntPtr d, int type, out uint mhz);
  [DllImport(L)] public static extern int nvmlDeviceGetCurrentClocksEventReasons(IntPtr d, out ulong r);
  [DllImport(L)] public static extern int nvmlDeviceGetCurrPcieLinkGeneration(IntPtr d, out uint g);
  [DllImport(L)] public static extern int nvmlDeviceGetCurrPcieLinkWidth(IntPtr d, out uint w);
  [DllImport(L)] public static extern int nvmlDeviceGetFanSpeed(IntPtr d, out uint pct);
  [DllImport(L)] public static extern int nvmlDeviceGetPerformanceState(IntPtr d, out int p);
  [DllImport(L)] public static extern int nvmlDeviceGetVbiosVersion(IntPtr d, StringBuilder v, uint len);
  [StructLayout(LayoutKind.Sequential)] public struct Mem { public ulong total, free, used; }
  [DllImport(L)] public static extern int nvmlDeviceGetMemoryInfo(IntPtr d, out Mem m);
}
public static class NvApi {
  [DllImport("nvapi64.dll", EntryPoint = "nvapi_QueryInterface")] public static extern IntPtr Q(uint id);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] public delegate int Fn0();
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] public delegate int FnSession(out IntPtr s);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] public delegate int FnS(IntPtr s);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] public delegate int FnNumProfiles(IntPtr s, out uint n);
  public static T F<T>(uint id) where T : class { var p = Q(id); return p == IntPtr.Zero ? null : (T)(object)Marshal.GetDelegateForFunctionPointer(p, typeof(T)); }
  // public NVAPI interface ids (nvapi_interface.h in github.com/NVIDIA/nvapi, MIT)
  public const uint Initialize = 0x0150E828, DRS_CreateSession = 0x0694D52E, DRS_LoadSettings = 0x375DBD6B, DRS_GetNumProfiles = 0x1DAE4FBC, DRS_DestroySession = 0xDAD9CFF8;
  public static string ProbeDrs() {
    var init = F<Fn0>(Initialize); if (init == null) return "nvapi missing";
    int rc = init(); if (rc != 0) return "init " + rc;
    var cs = F<FnSession>(DRS_CreateSession); var ld = F<FnS>(DRS_LoadSettings); var np = F<FnNumProfiles>(DRS_GetNumProfiles); var ds = F<FnS>(DRS_DestroySession);
    IntPtr s; int a = cs(out s); int b = ld(s); uint n; int c = np(s, out n); ds(s);
    return string.Format("init 0 | session {0} | load {1} | profiles {2} (rc {3})", a, b, n, c);
  }
}
'@
$r = [ordered]@{}
$rc = [Nvml]::nvmlInit_v2(); $r.nvmlInit = $rc
$sb = New-Object System.Text.StringBuilder 96
[void][Nvml]::nvmlSystemGetDriverVersion($sb, 96); $r.driver = "$sb"
[void][Nvml]::nvmlSystemGetNVMLVersion($sb, 96); $r.nvml = "$sb"
$d = [IntPtr]::Zero; [void][Nvml]::nvmlDeviceGetHandleByIndex_v2(0, [ref]$d)
[void][Nvml]::nvmlDeviceGetName($d, $sb, 96); $r.gpu = "$sb"
[void][Nvml]::nvmlDeviceGetVbiosVersion($d, $sb, 96); $r.vbios = "$sb"
$u = 0; [void][Nvml]::nvmlDeviceGetTemperature($d, 0, [ref]$u); $r.tempC = $u
[void][Nvml]::nvmlDeviceGetPowerUsage($d, [ref]$u); $r.powerW = $u / 1000
[void][Nvml]::nvmlDeviceGetEnforcedPowerLimit($d, [ref]$u); $r.powerLimitW = $u / 1000
$a = 0; $b = 0; [void][Nvml]::nvmlDeviceGetPowerManagementLimitConstraints($d, [ref]$a, [ref]$b); $r.powerRangeW = "$($a/1000)-$($b/1000)"
[void][Nvml]::nvmlDeviceGetClockInfo($d, 0, [ref]$u); $r.gfxMHz = $u
[void][Nvml]::nvmlDeviceGetClockInfo($d, 2, [ref]$u); $r.memMHz = $u
[void][Nvml]::nvmlDeviceGetMaxClockInfo($d, 0, [ref]$u); $r.gfxMaxMHz = $u
$l = [uint64]0; [void][Nvml]::nvmlDeviceGetCurrentClocksEventReasons($d, [ref]$l); $r.clockReasons = '0x{0:X}' -f $l
[void][Nvml]::nvmlDeviceGetCurrPcieLinkGeneration($d, [ref]$u); $r.pcieGen = $u
[void][Nvml]::nvmlDeviceGetCurrPcieLinkWidth($d, [ref]$u); $r.pcieWidth = $u
$p = 0; [void][Nvml]::nvmlDeviceGetPerformanceState($d, [ref]$p); $r.pstate = "P$p"
$m = New-Object Nvml+Mem; [void][Nvml]::nvmlDeviceGetMemoryInfo($d, [ref]$m); $r.vramUsedMB = [int]($m.used / 1MB); $r.vramTotalMB = [int]($m.total / 1MB)
[void][Nvml]::nvmlShutdown()

# NVAPI: init + open the driver-settings database read-only (count profiles)
$r.nvapiDrs = [NvApi]::ProbeDrs()

$mon = Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorID | ForEach-Object { (-join ($_.ManufacturerName | Where-Object { $_ } | ForEach-Object { [char]$_ })) + ' ' + (-join ($_.UserFriendlyName | Where-Object { $_ } | ForEach-Object { [char]$_ })) + ' ' + (-join ($_.ProductCodeID | Where-Object { $_ } | ForEach-Object { [char]$_ })) }
$r.monitor = $mon -join ' | '
$r.GetEnumerator() | ForEach-Object { '{0,-14} {1}' -f $_.Key, $_.Value }
