# Omega-Win perf: what the logon of THIS boot started (processes born within N s after the user's logon), from process
# start times — no admin, no tracing. Run any time after boot: .\boot-footprint.ps1 -Label before|after
param([string]$Label = 'now', [int]$Window = 240)
$boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime
$logon = (Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'Microsoft-Windows-Winlogon'; Id = 7001; StartTime = $boot } -MaxEvents 5 -ErrorAction SilentlyContinue | Sort-Object TimeCreated | Select-Object -First 1).TimeCreated
if (-not $logon) { $logon = (Get-Process explorer | Sort-Object StartTime | Select-Object -First 1).StartTime }
$born = Get-Process | Where-Object { $_.StartTime -and $_.StartTime -ge $logon -and $_.StartTime -le $logon.AddSeconds($Window) -and $_.SessionId -ne 0 }
$svcBorn = Get-Process | Where-Object { $_.StartTime -and $_.StartTime -ge $boot -and $_.StartTime -le $logon.AddSeconds($Window) -and $_.SessionId -eq 0 }
$r = [ordered]@{
  label = $Label; at = (Get-Date).ToString('s')
  bootToLogonS = [math]::Round(($logon - $boot).TotalSeconds, 1)
  logonProcs = $born.Count
  logonPrivateMB = [int](($born | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)
  lastLogonProcS = [math]::Round((($born | Measure-Object StartTime -Maximum).Maximum - $logon).TotalSeconds, 1)
  serviceProcs = $svcBorn.Count
  servicePrivateMB = [int](($svcBorn | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)
  apps = @($born | Group-Object ProcessName | ForEach-Object { '{0}x{1} +{2:N0}s {3}MB' -f $_.Count, $_.Name, (($_.Group | Measure-Object StartTime -Minimum).Minimum - $logon).TotalSeconds, [int](($_.Group | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB) } | Sort-Object)
}
$f = Join-Path $PSScriptRoot ("results\boot-footprint-{0}.json" -f $Label); $r | ConvertTo-Json -Depth 3 | Set-Content -Encoding utf8 $f
$r.GetEnumerator() | ForEach-Object { '{0,-18} {1}' -f $_.Key, (($_.Value | ForEach-Object { $_ }) -join ' | ') }
