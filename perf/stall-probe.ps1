# Synthetic CPU-bound "game": N threads doing 1 ms work units, logging every gap > threshold (preemption/stall).
# Shows system-wide periodic hitches without a real game. Read-only.
param([int]$Seconds = 30, [int]$Threads = 15, [double]$ThresholdMs = 8)
. (Join-Path $PSScriptRoot 'bench-lib.ps1')
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Diagnostics; using System.Threading;
public static class Stall {
  public static List<string> Run(int seconds, int threads, double thrMs) {
    var hits = new List<string>(); var stop = DateTime.Now.AddSeconds(seconds); long t0 = Stopwatch.GetTimestamp(); double f = Stopwatch.Frequency;
    var ths = new List<Thread>();
    for (int k = 0; k < threads; k++) { int id = k;
      var t = new Thread(() => {
        long last = Stopwatch.GetTimestamp(); ulong x = 1;
        while (DateTime.Now < stop) {
          long until = Stopwatch.GetTimestamp() + (long)(f / 1000);            // ~1 ms of work
          while (Stopwatch.GetTimestamp() < until) x = x * 6364136223846793005UL + 1;
          long now = Stopwatch.GetTimestamp(); double gap = (now - last) * 1000.0 / f;
          if (gap > thrMs + 1) lock (hits) hits.Add(string.Format(System.Globalization.CultureInfo.InvariantCulture, "{0:F3}|{1}|{2:F1}", (last - t0) / f, id, gap - 1));
          last = now;
        }
      }); t.IsBackground = true; t.Start(); ths.Add(t); }
    foreach (var t in ths) t.Join();
    return hits;
  }
}
'@
$h = [Stall]::Run($Seconds, $Threads, $ThresholdMs)
$ev = $h | ForEach-Object { $a = $_ -split '\|'; [pscustomobject]@{ t = [double]$a[0]; th = [int]$a[1]; ms = [double]$a[2] } } | Sort-Object t
# merge stalls that hit several threads at once into one event
$events = @(); foreach ($e in $ev) { if ($events.Count -and ($e.t - $events[-1].t) -lt 0.05) { $events[-1].threads++; $events[-1].maxMs = [math]::Max($events[-1].maxMs, $e.ms) } else { $events += [pscustomobject]@{ t = $e.t; threads = 1; maxMs = $e.ms } } }
"eventos de travada (> $ThresholdMs ms): $($events.Count)"
$events | ForEach-Object { '  t={0,6:N2}s  threads afetadas={1,2}  pior={2:N1} ms' -f $_.t, $_.threads, $_.maxMs }
$big = @($events | Where-Object { $_.threads -ge 3 }); if ($big.Count -gt 1) { 'intervalos entre eventos amplos (s): ' + ((1..($big.Count - 1) | ForEach-Object { '{0:N2}' -f ($big[$_].t - $big[$_ - 1].t) }) -join ' ') }
