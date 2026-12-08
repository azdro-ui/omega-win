# Omega-Win perf: benchmark primitives (dot-source me). Changes nothing.
if (-not ('Bench' -as [type])) {
Add-Type -TypeDefinition @'
using System; using System.Diagnostics; using System.Threading; using System.Threading.Tasks; using System.Runtime.InteropServices;
public static class Bench {
  [DllImport("ntdll.dll")] static extern int NtQueryTimerResolution(out uint min, out uint max, out uint cur);
  public static double TimerResMs() { uint a, b, c; NtQueryTimerResolution(out a, out b, out c); return c / 10000.0; }
  static double Pct(double[] v, double p) { Array.Sort(v); return v[Math.Min(v.Length - 1, (int)(v.Length * p))]; }
  // wake-up latency: one thread sets an event, another wakes; time from Set to running (µs). Scheduler + DPC + C-state exit.
  public static double[] WakeLatencyUs(int n) {
    var ev = new AutoResetEvent(false); var done = new AutoResetEvent(false); long t0 = 0; var lat = new double[n];
    var th = new Thread(() => { for (int i = 0; i < n; i++) { ev.WaitOne(); lat[i] = (Stopwatch.GetTimestamp() - Interlocked.Read(ref t0)) * 1e6 / Stopwatch.Frequency; done.Set(); } });
    th.IsBackground = true; th.Start();
    for (int i = 0; i < n; i++) { Thread.Sleep(2); Interlocked.Exchange(ref t0, Stopwatch.GetTimestamp()); ev.Set(); done.WaitOne(); }
    return new[] { Pct((double[])lat.Clone(), 0.5), Pct((double[])lat.Clone(), 0.99), Pct((double[])lat.Clone(), 0.999) };
  }
  // Sleep(1) jitter: what a 1 ms timer really gives (timer resolution + scheduling)
  public static double[] Sleep1Ms(int n) { var v = new double[n]; var sw = new Stopwatch(); for (int i = 0; i < n; i++) { sw.Restart(); Thread.Sleep(1); v[i] = sw.Elapsed.TotalMilliseconds; } return new[] { Pct((double[])v.Clone(), 0.5), Pct((double[])v.Clone(), 0.99) }; }
  // fixed CPU work: integer + branchy loop (boost clock / power plan sensitive)
  static ulong Work(int iters) { ulong x = 88172645463325252UL, s = 0; for (int i = 0; i < iters; i++) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; if ((x & 7) == 3) s += x; else s ^= x >> 3; } return s; }
  public static double SingleMs() { var sw = Stopwatch.StartNew(); Work(300000000); return sw.Elapsed.TotalMilliseconds; }
  public static double MultiMs() { var sw = Stopwatch.StartNew(); Parallel.For(0, Environment.ProcessorCount, i => Work(150000000)); return sw.Elapsed.TotalMilliseconds; }
  // allocate + touch 1 GiB (page faults; slow when the OS must trim/page out other memory first)
  public static double TouchGiBMs() { var sw = Stopwatch.StartNew(); IntPtr p = Marshal.AllocHGlobal(1 << 30); try { unsafe { byte* b = (byte*)p; for (long i = 0; i < (1L << 30); i += 4096) b[i] = 1; } } finally { Marshal.FreeHGlobal(p); } return sw.Elapsed.TotalMilliseconds; }
  // memory bandwidth/latency proxy: copy 256 MiB x4
  public static double CopyGBs() { var a = new byte[256 << 20]; var b = new byte[256 << 20]; for (int i = 0; i < a.Length; i += 4096) a[i] = 1; var sw = Stopwatch.StartNew(); for (int k = 0; k < 4; k++) Buffer.BlockCopy(a, 0, b, 0, a.Length); return 4.0 * 256 / 1024 / sw.Elapsed.TotalSeconds; }
  // pointer chase over 64 MiB: DRAM latency (ns per access)
  public static double ChaseNs() { int n = 16 << 20; var next = new int[n]; var r = new Random(1); var perm = new int[n]; for (int i = 0; i < n; i++) perm[i] = i; for (int i = n - 1; i > 0; i--) { int j = r.Next(i + 1); int t = perm[i]; perm[i] = perm[j]; perm[j] = t; } for (int i = 0; i < n; i++) next[perm[i]] = perm[(i + 1) % n]; int p = 0; int steps = 20000000; var sw = Stopwatch.StartNew(); for (int i = 0; i < steps; i++) p = next[p]; double ns = sw.Elapsed.TotalMilliseconds * 1e6 / steps; if (p == -1) Console.Write(""); return ns; }
}
'@ -CompilerParameters $(
  $cp = New-Object System.CodeDom.Compiler.CompilerParameters; $cp.CompilerOptions = '/unsafe /optimize+'
  [void]$cp.ReferencedAssemblies.Add('System.dll'); [void]$cp.ReferencedAssemblies.Add('System.Core.dll'); $cp.GenerateInMemory = $true; $cp)
}
