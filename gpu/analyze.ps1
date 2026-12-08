# Omega GPU: turns a capture folder into numbers. Frame pacing, latency, GPU- vs CPU-bound, clocks/power/thermals/limits.
param([Parameter(Mandatory)][string]$Dir)
function Pct($a, $p) { $s = @($a | Sort-Object); if (-not $s.Count) { return $null }; $s[[math]::Min($s.Count - 1, [int][math]::Floor($s.Count * $p))] }
function Col($row, [string[]]$names) { foreach ($n in $names) { if ($row.PSObject.Properties[$n] -and $row.$n -ne '' -and $row.$n -ne 'NA') { return [double]$row.$n } }; $null }
$frames = Import-Csv (Join-Path $Dir 'frames.csv')
$hdr = ($frames | Select-Object -First 1).PSObject.Properties.Name
$ft = @($frames | ForEach-Object { Col $_ 'FrameTime', 'MsBetweenPresents' } | Where-Object { $_ -gt 0 })
$disp = @($frames | ForEach-Object { Col $_ 'DisplayedTime', 'MsBetweenDisplayChange' } | Where-Object { $_ -gt 0 })
$gpuBusy = @($frames | ForEach-Object { Col $_ 'GPUBusy', 'MsGPUBusy' } | Where-Object { $_ -ne $null })
$cpuBusy = @($frames | ForEach-Object { Col $_ 'CPUBusy', 'MsCPUBusy' } | Where-Object { $_ -ne $null })
$lat = @($frames | ForEach-Object { Col $_ 'PCLatency', 'MsPCLatency' } | Where-Object { $_ -gt 0 })
$disLat = @($frames | ForEach-Object { Col $_ 'DisplayLatency', 'MsUntilDisplayed' } | Where-Object { $_ -gt 0 })
$med = Pct $ft 0.5
$r = [ordered]@{
  frames = $ft.Count; seconds = [math]::Round(($ft | Measure-Object -Sum).Sum / 1000, 1)
  avgFps = [math]::Round(1000 * $ft.Count / ($ft | Measure-Object -Sum).Sum, 1)
  low1Fps = [math]::Round(1000 / (Pct $ft 0.99), 1); low01Fps = [math]::Round(1000 / (Pct $ft 0.999), 1)
  frametimeP50ms = [math]::Round($med, 2); frametimeP99ms = [math]::Round((Pct $ft 0.99), 2)
  stutters = @($ft | Where-Object { $_ -gt [math]::Max(2.5 * $med, 25) }).Count
  gpuBoundPct = if ($gpuBusy.Count) { [math]::Round(100 * @(0..($ft.Count - 1) | Where-Object { $gpuBusy[$_] -ge 0.9 * $ft[$_] }).Count / $ft.Count, 1) } else { 'n/a' }
  gpuBusyP50ms = if ($gpuBusy.Count) { [math]::Round((Pct $gpuBusy 0.5), 2) } else { 'n/a' }
  cpuBusyP50ms = if ($cpuBusy.Count) { [math]::Round((Pct $cpuBusy 0.5), 2) } else { 'n/a' }
  pcLatencyP50ms = if ($lat.Count) { [math]::Round((Pct $lat 0.5), 1) } else { 'n/a (sem Reflex)' }
  displayLatencyP50ms = if ($disLat.Count) { [math]::Round((Pct $disLat 0.5), 1) } else { 'n/a' }
  presentMode = (($frames | Group-Object PresentMode | Sort-Object Count -Descending | Select-Object -First 1).Name)
  syncInterval = (($frames | Group-Object SyncInterval | Sort-Object Count -Descending | Select-Object -First 1).Name)
}
$g = Import-Csv (Join-Path $Dir 'gpu.csv')
$num = { param($c) @($g | ForEach-Object { [double]$_.$c }) }
$reasons = @($g | ForEach-Object { [uint64]$_.reasons })
$bits = [ordered]@{ powerCap = 0x4; hwSlowdown = 0x8; syncBoost = 0x10; swThermal = 0x20; hwThermal = 0x40; hwPowerBrake = 0x80; displayClock = 0x100 }
$r.gfxMHzAvg = [int]((& $num gfxMHz) | Measure-Object -Average).Average; $r.gfxMHzMin = [int]((& $num gfxMHz) | Measure-Object -Minimum).Minimum
$r.memMHz = [int]((& $num memMHz) | Measure-Object -Average).Average
$r.powerWAvg = [math]::Round(((& $num powerW) | Measure-Object -Average).Average, 1); $r.powerWMax = [math]::Round(((& $num powerW) | Measure-Object -Maximum).Maximum, 1)
$r.tempCMax = [int]((& $num tempC) | Measure-Object -Maximum).Maximum; $r.fanPctMax = [int]((& $num fanPct) | Measure-Object -Maximum).Maximum
$r.gpuUtilAvg = [int]((& $num gpuUtil) | Measure-Object -Average).Average
$r.vramMBMax = [int]((& $num vramMB) | Measure-Object -Maximum).Maximum
$r.pcieGen = (($g | Group-Object pcieGen | Sort-Object Count -Descending | Select-Object -First 1).Name)
foreach ($b in $bits.Keys) { $r["limit_$b`Pct"] = [math]::Round(100 * @($reasons | Where-Object { ($_ -band $bits[$b]) -ne 0 }).Count / [math]::Max(1, $reasons.Count), 1) }
$r | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $Dir 'summary.json')
"colunas PresentMon: " + ($hdr -join ', ')
$r.GetEnumerator() | ForEach-Object { '{0,-22} {1}' -f $_.Key, $_.Value }
