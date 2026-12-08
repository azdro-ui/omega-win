# Admin: 1) record this boot's Diagnostics-Performance data (waits up to 3 min for event 100), 2) apply cycle 2.
$res = Join-Path $PSScriptRoot 'results'
$boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime
function Read-Boot([string]$file) {
  & {
    $e = Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 100; StartTime = $boot } -MaxEvents 1 -ErrorAction SilentlyContinue
    if (-not $e) { 'evento 100 ainda não gravado'; return }
    $x = [xml]$e.ToXml(); $v = @{}; $x.Event.EventData.Data | ForEach-Object { $v[$_.Name] = $_.'#text' }
    "boot total {0} ms | caminho principal {1} ms | pós-boot {2} ms" -f $v.BootTime, $v.MainPathBootTime, $v.BootPostBootTime
    "detalhes: kernel {0} | drivers {1} | serviços {2} | logon usuário {3} | explorer {4} | apps de inicialização (pós-boot) {5}" -f $v.BootKernelInitTime, $v.BootDriverInitTime, $v.BootDevicesInitTime, $v.BootUserProfileProcessingTime, $v.BootExplorerInitTime, $v.BootPostBootTime
    "atrasos registrados neste boot:"
    Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 101..110; StartTime = $boot } -ErrorAction SilentlyContinue | ForEach-Object {
      $y = [xml]$_.ToXml(); $w = @{}; $y.Event.EventData.Data | ForEach-Object { $w[$_.Name] = $_.'#text' }
      "  id{0} {1} | {2} ms (degradação {3} ms)" -f $_.Id, (@($w.FriendlyName, $w.Name, $w.FileName) | Where-Object { $_ } | Select-Object -First 1), $w.TotalTime, $w.DegradationTime }
  } *>&1 | Out-File -Encoding utf8 $file
}
for ($i = 0; $i -lt 18; $i++) {
  if (Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 100; StartTime = $boot } -MaxEvents 1 -ErrorAction SilentlyContinue) { break }
  Start-Sleep 10
}
Read-Boot (Join-Path $res 'boot-before.txt')
& (Join-Path $PSScriptRoot 'apply-cycle2.ps1')
