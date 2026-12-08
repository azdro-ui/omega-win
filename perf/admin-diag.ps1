# Omega-Win perf: read-only diagnostics that need admin. Writes perf\results\admin-diag.txt. Changes nothing.
$out = Join-Path $PSScriptRoot 'results\admin-diag.txt'
& {
  "== Boot (Diagnostics-Performance, últimos 10) =="
  Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 100 } -MaxEvents 10 -ErrorAction SilentlyContinue | ForEach-Object {
    $x = [xml]$_.ToXml(); $v = @{}; $x.Event.EventData.Data | ForEach-Object { $v[$_.Name] = $_.'#text' }
    "{0:yyyy-MM-dd HH:mm}  total {1,6} ms | caminho principal {2,6} ms | pós-boot {3,6} ms | degradação: {4}" -f $_.TimeCreated, $v.BootTime, $v.MainPathBootTime, $v.BootPostBootTime, $v.IsDegradation }
  "`n== O que atrasou o boot (eventos 101-110, últimos 60) =="
  Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 101..110 } -MaxEvents 60 -ErrorAction SilentlyContinue | ForEach-Object {
    $x = [xml]$_.ToXml(); $v = @{}; $x.Event.EventData.Data | ForEach-Object { $v[$_.Name] = $_.'#text' }
    $name = @($v.FriendlyName, $v.Name, $v.FileName) | Where-Object { $_ } | Select-Object -First 1
    "{0:yyyy-MM-dd} id{1} {2} | {3} ms (degradação {4} ms)" -f $_.TimeCreated, $_.Id, $name, $v.TotalTime, $v.DegradationTime } | Sort-Object -Unique
  "`n== Desligamento (eventos 200, últimos 5) =="
  Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 200 } -MaxEvents 5 -ErrorAction SilentlyContinue | ForEach-Object {
    $x = [xml]$_.ToXml(); $v = @{}; $x.Event.EventData.Data | ForEach-Object { $v[$_.Name] = $_.'#text' }; "{0:yyyy-MM-dd HH:mm} desligamento {1} ms" -f $_.TimeCreated, $v.ShutdownTime }
  "`n== MMAgent =="; Get-MMAgent | Format-List | Out-String
  "== Exclusões do Defender (só nomes) =="; $p = Get-MpPreference; "pastas: " + ($p.ExclusionPath -join ' | '); "processos: " + ($p.ExclusionProcess -join ' | ')
  "`n== Prefetch/SysMain =="; Get-Service SysMain | Format-Table Name, Status, StartType -AutoSize | Out-String
  "== Erros de driver/hardware nos últimos 7 dias (System, nível crítico/erro) =="
  Get-WinEvent -FilterHashtable @{ LogName = 'System'; Level = 1, 2; StartTime = (Get-Date).AddDays(-7) } -ErrorAction SilentlyContinue | Group-Object ProviderName, Id | Sort-Object Count -Descending | Select-Object -First 15 | ForEach-Object { "{0,4}x {1}" -f $_.Count, $_.Name }
  "`n== WHEA (erros de hardware corrigidos, 30 dias) =="
  @(Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'Microsoft-Windows-WHEA-Logger'; StartTime = (Get-Date).AddDays(-30) } -ErrorAction SilentlyContinue).Count
} *>&1 | Out-File -Encoding utf8 $out
