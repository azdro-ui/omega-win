# Omega RAM: read-only x-ray of physical memory use right now (no admin, changes nothing).
$m = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
$os = Get-CimInstance Win32_OperatingSystem
$tot = $os.TotalVisibleMemorySize * 1KB
$gb = { param($b) '{0,6:N2} GB' -f ($b / 1GB) }
$mc = Get-Process -Name 'Memory Compression' -ErrorAction SilentlyContinue
$standby = $m.StandbyCacheCoreBytes + $m.StandbyCacheNormalPriorityBytes + $m.StandbyCacheReserveBytes
"== Memória física ({0:N1} GB) ==" -f ($tot / 1GB)
"  disponível (livre + standby)  " + (& $gb ($m.AvailableBytes))
"    livre/zerada                " + (& $gb ($m.FreeAndZeroPageListBytes))
"    standby (cache reaproveitável)" + (& $gb $standby) + "  [núcleo {0:N2} | normal {1:N2} | reserva {2:N2}]" -f ($m.StandbyCacheCoreBytes/1GB), ($m.StandbyCacheNormalPriorityBytes/1GB), ($m.StandbyCacheReserveBytes/1GB)
"  modificada (a gravar/comprimir)" + (& $gb $m.ModifiedPageListBytes)
"  em uso pelos processos e SO    " + (& $gb ($tot - $m.AvailableBytes - $m.ModifiedPageListBytes))
"  pool não paginado / paginado   {0:N2} / {1:N2} GB" -f ($m.PoolNonpagedBytes / 1GB), ($m.PoolPagedResidentBytes / 1GB)
"  cache do sistema (residente)   " + (& $gb $m.CacheBytes)
"  depósito comprimido (residente)" + $(if ($mc) { & $gb $mc.WorkingSet64 } else { '  (sem acesso)' })
"== Commit (memória prometida) =="
"  em uso {0:N2} GB de limite {1:N2} GB ({2:N0}%)" -f ($m.CommittedBytes / 1GB), ($m.CommitLimit / 1GB), $m.PercentCommittedBytesInUse
$pf = Get-CimInstance Win32_PageFileUsage; $pf | ForEach-Object { "  pagefile {0}: {1} MB alocado, {2} MB em uso, pico {3} MB" -f $_.Name, $_.AllocatedBaseSize, $_.CurrentUsage, $_.PeakUsage }
"== Atividade agora =="
"  page faults/s {0:N0} | leituras do disco por falta (hard) {1:N0}/s | páginas lidas {2:N0}/s | gravadas {3:N0}/s | transição {4:N0}/s" -f $m.PageFaultsPersec, $m.PageReadsPersec, $m.PagesInputPersec, $m.PagesOutputPersec, $m.TransitionFaultsPersec
"== Quem ocupa (privado | working set), agrupado =="
Get-Process | Group-Object ProcessName | ForEach-Object { [pscustomobject]@{ app = $_.Name; n = $_.Count; privMB = [int](($_.Group | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB); wsMB = [int](($_.Group | Measure-Object WorkingSet64 -Sum).Sum / 1MB) } } | Sort-Object privMB -Descending | Select-Object -First 14 | Format-Table -AutoSize | Out-String
"== GPU: memória por processo (dedicada = VRAM | compartilhada = RAM do sistema usada pela GPU) =="
$pn = @{}; Get-Process | ForEach-Object { $pn[$_.Id] = $_.ProcessName }
$g = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -ErrorAction SilentlyContinue | ForEach-Object { if ($_.Name -match 'pid_(\d+)_') { [pscustomobject]@{ app = $pn[[int]$matches[1]]; dedMB = [int]($_.DedicatedUsage / 1MB); shMB = [int]($_.SharedUsage / 1MB) } } } | Group-Object app | ForEach-Object { [pscustomobject]@{ app = $_.Name; vramMB = ($_.Group | Measure-Object dedMB -Sum).Sum; compartilhadaMB = ($_.Group | Measure-Object shMB -Sum).Sum } }
$g | Sort-Object { $_.vramMB + $_.compartilhadaMB } -Descending | Select-Object -First 8 | Format-Table -AutoSize | Out-String
"  total compartilhada (RAM usada pela GPU): {0:N0} MB" -f ($g | Measure-Object compartilhadaMB -Sum).Sum
$mm = try { Get-MMAgent -ErrorAction Stop } catch { $null }; if ($mm) { "MMAgent: compressão={0} combinação de páginas={1} prefetch={2}" -f $mm.MemoryCompression, $mm.PageCombining, $mm.ApplicationLaunchPrefetching }
