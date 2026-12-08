# Finds processes that burn CPU on a fixed period (e.g. a 5 s timer causing periodic game hitches). Read-only.
# Samples every process's CPU time every 200 ms for N seconds, then scores each by how well its bursts line up at -Period.
param([double]$Period = 5.02, [int]$Seconds = 21, [int]$StepMs = 200)
$n = [int]($Seconds * 1000 / $StepMs); $series = @{}; $names = @{}
$prev = @{}; Get-Process | ForEach-Object { try { $prev[$_.Id] = $_.TotalProcessorTime.TotalMilliseconds; $names[$_.Id] = $_.ProcessName } catch { } }
$sw = [Diagnostics.Stopwatch]::StartNew()
for ($i = 0; $i -lt $n; $i++) {
  while ($sw.ElapsedMilliseconds -lt ($i + 1) * $StepMs) { Start-Sleep -Milliseconds 5 }
  foreach ($p in Get-Process) {
    try { $t = $p.TotalProcessorTime.TotalMilliseconds } catch { continue }
    if ($prev.ContainsKey($p.Id)) { if (-not $series.ContainsKey($p.Id)) { $series[$p.Id] = New-Object double[] $n }; $series[$p.Id][$i] = $t - $prev[$p.Id] }
    $prev[$p.Id] = $t; $names[$p.Id] = $p.ProcessName
  }
}
$lag = [int][math]::Round($Period * 1000 / $StepMs)
$rows = foreach ($id in $series.Keys) {
  $v = $series[$id]; $tot = ($v | Measure-Object -Sum).Sum; if ($tot -lt 5) { continue }
  $mean = $tot / $n; $peaks = @(0..($n - 1) | Where-Object { $v[$_] -gt [math]::Max(3 * $mean, 3) })
  # periodic score: share of peaks that have another peak ~lag samples later (±1 sample)
  $hit = @($peaks | Where-Object { $k = $_; $peaks | Where-Object { [math]::Abs($_ - $k - $lag) -le 1 } }).Count
  [pscustomobject]@{ processo = $names[$id]; pid = $id; cpuMsTotal = [int]$tot; picos = $peaks.Count; picosEm5s = $hit; maiorPicoMs = [int](($v | Measure-Object -Maximum).Maximum); instantes = (($peaks | ForEach-Object { '{0:N1}' -f ($_ * $StepMs / 1000) }) -join ' ') }
}
$rows | Sort-Object @{e = 'picosEm5s'; Descending = $true }, @{e = 'cpuMsTotal'; Descending = $true } | Select-Object -First 12 | Format-Table -AutoSize -Wrap
