# Omega-Win perf: reproducible, invisible measurements (no windows, no clicks, nothing changed).
#   .\measure.ps1 -Label baseline            -> perf\results\baseline-<time>.json + summary
#   .\measure.ps1 -Label x -Quick            -> skips the 60 s idle sample
# Each micro-benchmark runs several times; the median is kept (p99 for latency).
param([string]$Label = 'run', [switch]$Quick)
$ErrorActionPreference = 'Stop'
$out = Join-Path $PSScriptRoot 'results'; New-Item -ItemType Directory -Force $out | Out-Null

. (Join-Path $PSScriptRoot 'bench-lib.ps1')

function Median($a) { $s = @($a | Sort-Object); $s[[int][math]::Floor($s.Count / 2)] }
function TimeMs([scriptblock]$b) { $sw = [Diagnostics.Stopwatch]::StartNew(); & $b | Out-Null; $sw.Elapsed.TotalMilliseconds }
$r = [ordered]@{ label = $Label; at = (Get-Date).ToString('s'); uptimeH = [math]::Round(((Get-Date) - (Get-CimInstance Win32_OperatingSystem).LastBootUpTime).TotalHours, 2) }

# ---- boot timeline (no admin): kernel start -> logon -> Explorer -> last autostart -------------------------------
$boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime
$logon = Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'Microsoft-Windows-Winlogon'; Id = 7001; StartTime = $boot } -MaxEvents 1 -ErrorAction SilentlyContinue | Select-Object -Last 1
$exp = Get-Process explorer -ErrorAction SilentlyContinue | Sort-Object StartTime | Select-Object -First 1
$r.bootToLogonS = if ($logon) { [math]::Round(($logon.TimeCreated - $boot).TotalSeconds, 1) } else { $null }
$r.bootToExplorerS = if ($exp) { [math]::Round(($exp.StartTime - $boot).TotalSeconds, 1) } else { $null }
try { $d = Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 100 } -MaxEvents 1; $x = [xml]$d.ToXml()
  $v = @{}; $x.Event.EventData.Data | ForEach-Object { $v[$_.Name] = $_.'#text' }
  $r.bootDiagMs = [int]$v.BootTime; $r.bootMainPathMs = [int]$v.MainPathBootTime; $r.bootPostMs = [int]$v.BootPostBootTime; $r.bootDiagAt = $d.TimeCreated.ToString('s') } catch { $r.bootDiagMs = 'needs-admin' }

# ---- resources now -------------------------------------------------------------------------------------------------
$os = Get-CimInstance Win32_OperatingSystem
$r.ramTotalGB = [math]::Round($os.TotalVisibleMemorySize / 1MB, 2)
$r.ramAvailGB = [math]::Round($os.FreePhysicalMemory / 1MB, 2)
# WMI perf classes: language-neutral (Get-Counter paths are localized on this pt-BR Windows)
$m = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
$r.availMB = [int]$m.AvailableMBytes; $r.commitGB = [math]::Round($m.CommittedBytes / 1GB, 2); $r.commitLimitGB = [math]::Round($m.CommitLimit / 1GB, 2)
$r.standbyGB = [math]::Round(($m.StandbyCacheNormalPriorityBytes + $m.StandbyCacheReserveBytes + $m.StandbyCacheCoreBytes) / 1GB, 2); $r.modifiedMB = [int]($m.ModifiedPageListBytes / 1MB); $r.poolNonpagedMB = [int]($m.PoolNonpagedBytes / 1MB)
$mc = Get-Process -Name 'Memory Compression' -ErrorAction SilentlyContinue; $r.compressedStoreMB = if ($mc) { [int]($mc.WorkingSet64 / 1MB) } else { $null }
$procs = Get-Process; $r.processes = $procs.Count; $r.threads = ($procs | ForEach-Object { $_.Threads.Count } | Measure-Object -Sum).Sum; $r.handles = ($procs | Measure-Object HandleCount -Sum).Sum
$r.servicesRunning = @(Get-Service | Where-Object Status -eq 'Running').Count
$r.topPrivateMB = @($procs | Group-Object ProcessName | ForEach-Object { [pscustomobject]@{ n = $_.Name; mb = [int](($_.Group | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB) } } | Sort-Object mb -Descending | Select-Object -First 12 | ForEach-Object { "$($_.n)=$($_.mb)" })
$r.timerResMs = [Bench]::TimerResMs()

# ---- idle sample: CPU, DPC/ISR, scheduling, paging, disk -----------------------------------------------------------
if (-not $Quick) {
  $t0 = @{}; Get-Process | ForEach-Object { $t0[$_.Id] = $_.CPU }
  $acc = @{}
  function Add-S($k, $v) { if (-not $acc.ContainsKey($k)) { $acc[$k] = New-Object System.Collections.Generic.List[double] }; $acc[$k].Add([double]$v) }
  [void](Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'")   # first read primes the rates
  for ($i = 0; $i -lt 30; $i++) {
    Start-Sleep -Seconds 2
    $p = Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'"
    Add-S cpuPct $p.PercentProcessorTime; Add-S dpcPct $p.PercentDPCTime; Add-S isrPct $p.PercentInterruptTime; Add-S dpcPerSec $p.DPCsQueuedPersec; Add-S intPerSec $p.InterruptsPersec
    $sy = Get-CimInstance Win32_PerfFormattedData_PerfOS_System; Add-S ctxSwitchPerSec $sy.ContextSwitchesPersec; Add-S runQueue $sy.ProcessorQueueLength
    $me = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory; Add-S hardFaultReadsPerSec $me.PageReadsPersec; Add-S pagesInPerSec $me.PagesInputPersec; Add-S pagesOutPerSec $me.PagesOutputPersec
    $dk = Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk -Filter "Name='_Total'"; Add-S diskIdlePct ([math]::Min(100, $dk.PercentIdleTime)); Add-S diskKBps ($dk.DiskBytesPersec / 1KB)
  }
  foreach ($k in $acc.Keys) { $r["idle_$k"] = [math]::Round(($acc[$k] | Measure-Object -Average).Average, 3) }
  $cores = [Environment]::ProcessorCount
  $r.idleTopCpu = @(Get-Process | ForEach-Object { if ($t0.ContainsKey($_.Id) -and $_.CPU) { [pscustomobject]@{ n = $_.ProcessName; p = ($_.CPU - $t0[$_.Id]) / 60 / $cores * 100 } } } | Group-Object n | ForEach-Object { [pscustomobject]@{ n = $_.Name; p = ($_.Group | Measure-Object p -Sum).Sum } } | Sort-Object p -Descending | Select-Object -First 10 | ForEach-Object { '{0}={1:N2}%' -f $_.n, $_.p })
}

# ---- responsiveness micro-benchmarks -------------------------------------------------------------------------------
$r.procCreateMs = [math]::Round((Median (1..25 | ForEach-Object { TimeMs { cmd.exe /c exit } })), 2)                 # process creation (AV, filters, loader)
$r.psStartMs = [math]::Round((Median (1..5 | ForEach-Object { TimeMs { powershell.exe -NoProfile -NonInteractive -Command 'exit' } })), 0)   # bigger app launch (.NET load)
$tmp = Join-Path $env:TEMP "omega-fs-bench"; Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
$fs = foreach ($k in 1..3) { New-Item -ItemType Directory $tmp | Out-Null; $ms = TimeMs { $buf = [byte[]]::new(4096); for ($i = 0; $i -lt 1500; $i++) { [IO.File]::WriteAllBytes("$tmp\f$i.txt", $buf) }; for ($i = 0; $i -lt 1500; $i++) { [void][IO.File]::ReadAllBytes("$tmp\f$i.txt") }; Remove-Item $tmp -Recurse -Force }; $ms }
$r.fs1500Ms = [math]::Round((Median $fs), 0)                                                                            # 1500 small files: create/read/delete
$w = [Bench]::WakeLatencyUs(3000); $r.wakeP50us = [math]::Round($w[0], 1); $r.wakeP99us = [math]::Round($w[1], 1); $r.wakeP999us = [math]::Round($w[2], 1)
$sl = [Bench]::Sleep1Ms(500); $r.sleep1P50ms = [math]::Round($sl[0], 3); $r.sleep1P99ms = [math]::Round($sl[1], 3)
$r.cpuSingleMs = [math]::Round((Median (1..3 | ForEach-Object { [Bench]::SingleMs() })), 0)
$r.cpuMultiMs = [math]::Round((Median (1..3 | ForEach-Object { [Bench]::MultiMs() })), 0)
$r.memCopyGBs = [math]::Round((Median (1..3 | ForEach-Object { [Bench]::CopyGBs() })), 2)
$r.memLatencyNs = [math]::Round((Median (1..3 | ForEach-Object { [Bench]::ChaseNs() })), 1)
$r.touch1GiBMs = [math]::Round((Median (1..3 | ForEach-Object { [Bench]::TouchGiBMs() })), 0)
[GC]::Collect()

$file = Join-Path $out ("{0}-{1:yyyyMMdd-HHmmss}.json" -f $Label, (Get-Date))
$r | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 $file
$r.GetEnumerator() | ForEach-Object { '{0,-22} {1}' -f $_.Key, (($_.Value | ForEach-Object { $_ }) -join ', ') }
"-> $file"
