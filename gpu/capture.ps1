# Omega GPU: in-game capture (run elevated: PresentMon needs ETW access).
# Waits until the game is in the foreground with the GPU >= 85 % busy for 20 s (gameplay, not a menu), beeps, records
# -Seconds of frame data (PresentMon) + GPU telemetry (NVML, 4 Hz), beeps again. Output: gpu\results\<label>-<time>\
param([string]$Exe = 'tlou-i.exe', [string]$Label = 'baseline', [int]$Seconds = 90, [int]$TimeoutMin = 40, [switch]$NoWait, [int]$MinUtil = 50, [switch]$Threads)
$root = $PSScriptRoot
$dir = Join-Path $root ("results\{0}-{1:yyyyMMdd-HHmmss}" -f $Label, (Get-Date)); New-Item -ItemType Directory -Force $dir | Out-Null
Start-Transcript -Path (Join-Path $dir 'capture-log.txt') | Out-Null
Add-Type -TypeDefinition @'
using System; using System.IO; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class GpuSampler {
  const string L = "nvml.dll";
  [DllImport(L)] static extern int nvmlInit_v2();
  [DllImport(L)] static extern int nvmlDeviceGetHandleByIndex_v2(uint i, out IntPtr d);
  [DllImport(L)] static extern int nvmlDeviceGetTemperature(IntPtr d, int s, out uint t);
  [DllImport(L)] static extern int nvmlDeviceGetPowerUsage(IntPtr d, out uint mw);
  [DllImport(L)] static extern int nvmlDeviceGetClockInfo(IntPtr d, int type, out uint mhz);
  [DllImport(L)] static extern int nvmlDeviceGetCurrentClocksEventReasons(IntPtr d, out ulong r);
  [DllImport(L)] static extern int nvmlDeviceGetCurrPcieLinkGeneration(IntPtr d, out uint g);
  [DllImport(L)] static extern int nvmlDeviceGetFanSpeed(IntPtr d, out uint p);
  [StructLayout(LayoutKind.Sequential)] struct Util { public uint gpu, mem; }
  [DllImport(L)] static extern int nvmlDeviceGetUtilizationRates(IntPtr d, out Util u);
  [StructLayout(LayoutKind.Sequential)] struct Mem { public ulong total, free, used; }
  [DllImport(L)] static extern int nvmlDeviceGetMemoryInfo(IntPtr d, out Mem m);
  static IntPtr dev; static volatile bool stop;
  public static void Init() { nvmlInit_v2(); nvmlDeviceGetHandleByIndex_v2(0, out dev); }
  public static uint GpuUtil() { Util u; nvmlDeviceGetUtilizationRates(dev, out u); return u.gpu; }
  public static Thread Start(string csv) {
    stop = false;
    var t = new Thread(() => {
      using (var w = new StreamWriter(csv)) {
        w.WriteLine("ms,gfxMHz,memMHz,powerW,tempC,gpuUtil,memUtil,reasons,pcieGen,vramMB,fanPct");
        var sw = System.Diagnostics.Stopwatch.StartNew();
        while (!stop) {
          uint g, m, p, t2, pg, f; ulong r; Util u; Mem mm;
          nvmlDeviceGetClockInfo(dev, 0, out g); nvmlDeviceGetClockInfo(dev, 2, out m); nvmlDeviceGetPowerUsage(dev, out p); nvmlDeviceGetTemperature(dev, 0, out t2);
          nvmlDeviceGetUtilizationRates(dev, out u); nvmlDeviceGetCurrentClocksEventReasons(dev, out r); nvmlDeviceGetCurrPcieLinkGeneration(dev, out pg); nvmlDeviceGetMemoryInfo(dev, out mm); nvmlDeviceGetFanSpeed(dev, out f);
          w.WriteLine(string.Format(System.Globalization.CultureInfo.InvariantCulture, "{0},{1},{2},{3:F1},{4},{5},{6},{7},{8},{9},{10}", sw.ElapsedMilliseconds, g, m, p / 1000.0, t2, u.gpu, u.mem, r, pg, mm.used >> 20, f));
          Thread.Sleep(250);
        }
      }
    });
    t.IsBackground = true; t.Start(); return t;
  }
  public static void Stop() { stop = true; }
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  public static uint ForegroundPid() { uint pid; GetWindowThreadProcessId(GetForegroundWindow(), out pid); return pid; }
}
'@
[GpuSampler]::Init()
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Diagnostics; using System.IO; using System.Threading;
public static class ThreadSampler {
  static volatile bool stop;
  [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, int tid);
  [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [System.Runtime.InteropServices.DllImport("ntdll.dll")] static extern int NtQueryInformationThread(IntPtr h, int cls, out IntPtr info, int len, IntPtr ret);
  // Win32 start address (ThreadQuerySetWin32StartAddress = 9): the function the creator passed, i.e. the real owning module
  static long Win32Start(int tid) { IntPtr h = OpenThread(0x40, false, tid); if (h == IntPtr.Zero) return 0; try { IntPtr a; return NtQueryInformationThread(h, 9, out a, IntPtr.Size, IntPtr.Zero) == 0 ? a.ToInt64() : 0; } finally { CloseHandle(h); } }
  // every 100 ms: CPU time of each thread of the target process + the module its start address belongs to
  public static Thread Start(int pid, string csv) {
    stop = false;
    var t = new Thread(() => {
      var proc = Process.GetProcessById(pid);
      var mods = new List<Tuple<long, long, string>>();
      foreach (ProcessModule m in proc.Modules) mods.Add(Tuple.Create(m.BaseAddress.ToInt64(), m.BaseAddress.ToInt64() + m.ModuleMemorySize, m.ModuleName));
      var startMod = new Dictionary<int, string>(); var last = new Dictionary<int, double>();
      using (var w = new StreamWriter(csv)) {
        w.WriteLine("ms,tid,cpuMs,module");
        var sw = Stopwatch.StartNew();
        while (!stop) {
          try { proc.Refresh(); foreach (ProcessThread th in proc.Threads) {
            double cpu; try { cpu = th.TotalProcessorTime.TotalMilliseconds; } catch { continue; }
            if (!startMod.ContainsKey(th.Id)) { string mod = "?"; try { long a = Win32Start(th.Id); foreach (var m in mods) if (a >= m.Item1 && a < m.Item2) { mod = m.Item3; break; } } catch { } startMod[th.Id] = mod; }
            double prev; if (last.TryGetValue(th.Id, out prev) && cpu - prev > 0.01) w.WriteLine(sw.ElapsedMilliseconds + "," + th.Id + "," + (cpu - prev).ToString("F2", System.Globalization.CultureInfo.InvariantCulture) + "," + startMod[th.Id]);
            last[th.Id] = cpu; } } catch { }
          Thread.Sleep(100);
        }
      }
    });
    t.IsBackground = true; t.Start(); return t;
  }
  public static void Stop() { stop = true; }
}
'@

# only one capture at a time: stop earlier instances still waiting (this script runs elevated, so it can)
Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" | Where-Object { $_.ProcessId -ne $PID -and $_.CommandLine -match 'capture\.ps1' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue; "captura anterior encerrada (pid $($_.ProcessId))" }
$name = [IO.Path]::GetFileNameWithoutExtension($Exe)
$deadline = (Get-Date).AddMinutes($TimeoutMin); $busy = 0
"esperando $Exe em primeiro plano com GPU >= $MinUtil% por 20 s..."
if ($NoWait) { $busy = 20 }
while ($busy -lt 20 -and (Get-Date) -lt $deadline) {
  $p = Get-Process $name -ErrorAction SilentlyContinue
  $fg = [GpuSampler]::ForegroundPid(); $util = [GpuSampler]::GpuUtil(); $isFg = $p -and ($fg -in $p.Id)
  if ($isFg -and $util -ge $MinUtil) { $busy++ } else { $busy = 0 }
  if ((++$tick % 5) -eq 0) { "{0:HH:mm:ss} jogo={1} primeiroPlano={2} (fg pid {3}) gpu={4}% seguidos={5}" -f (Get-Date), [bool]$p, [bool]$isFg, $fg, $util, $busy }
  if ($busy -ge 20) { break }
  Start-Sleep 1
}
if ($busy -lt 20) { "tempo esgotado sem gameplay detectado"; Stop-Transcript | Out-Null; exit 1 }
[System.Media.SystemSounds]::Asterisk.Play()
"gravando $Seconds s..."
try { & (Join-Path $root 'vrr-probe.ps1') | Out-File (Join-Path $dir 'vrr.txt') } catch { }   # VRR state while the game is in front
$pm = Join-Path $root 'tools\presentmon\PresentMon-2.6.0-x64.exe'
$t = [GpuSampler]::Start((Join-Path $dir 'gpu.csv'))
$tt = $null; if ($Threads) { $gp = Get-Process $name | Select-Object -First 1; $tt = [ThreadSampler]::Start($gp.Id, (Join-Path $dir 'threads.csv')) }
& $pm --process_name $Exe --output_file (Join-Path $dir 'frames.csv') --v2_metrics --timed $Seconds --terminate_after_timed --no_console_stats --stop_existing_session --session_name OmegaGpuCapture --track_pc_latency 2>&1 | Out-File (Join-Path $dir 'presentmon-out.txt')
[GpuSampler]::Stop(); $t.Join(2000) | Out-Null
if ($tt) { [ThreadSampler]::Stop(); $tt.Join(2000) | Out-Null }
[System.Media.SystemSounds]::Exclamation.Play()
"pronto: $dir"
Stop-Transcript | Out-Null
