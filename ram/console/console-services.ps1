# Omega-Win Modo Console (P5): pauses background services seen in the stutter logs while a game runs.
# Runs as SYSTEM from the tasks "Omega-Win Console ON/OFF" (installed to Program Files: an elevated script must not be user-writable).
# Startup types are never changed, so a reboot always restores everything.
param([ValidateSet('on', 'off')][string]$Mode = 'off')
$ErrorActionPreference = 'SilentlyContinue'
# Windows Update/delivery (downloads mid-game), search indexer (SearchProtocolHost/FilterHost in the logs), telemetry, print
# spooler (only PDF printers here), Adobe updaters
$names = 'wuauserv', 'UsoSvc', 'BITS', 'DoSvc', 'WSearch', 'DiagTrack', 'Spooler', 'AdobeARMservice', 'AdobeUpdateService'
$update = 'wuauserv', 'UsoSvc', 'BITS', 'DoSvc'
$dir = Join-Path $env:ProgramData 'Omega-Win'; $journal = Join-Path $dir 'console-services.txt'
New-Item -ItemType Directory -Force $dir | Out-Null
if ($Mode -eq 'on') {
    if (Test-Path $journal) { return }   # already paused
    $installing = [bool](Get-Process TiWorker, TrustedInstaller)   # an update is being installed: leave Windows Update alone
    $stop = @(Get-Service $names | Where-Object { $_.Status -eq 'Running' -and -not ($installing -and $_.Name -in $update) })
    Set-Content $journal ($stop | ForEach-Object Name) -Encoding ascii   # journal first: OFF and the engine's recovery read it
    foreach ($s in $stop) { Stop-Service -Name $s.Name -NoWait }       # no -Force: a service with running dependents stays up
} else {
    if (-not (Test-Path $journal)) { return }
    foreach ($n in Get-Content $journal) { if ($n -in $names) { Start-Service -Name $n } }   # only names from the fixed list
    Remove-Item $journal -Force
}
