# Removes the Omega RAM Engine: stops it, puts back normal memory priority on anything P2 lowered, removes the logon task.
# Learned data (%USERPROFILE%\.omega\ram: apps.txt, logs) is kept; pass -Purge to delete it too. No admin needed.
param([switch]$Purge)
$ErrorActionPreference = 'Stop'
$home_ = Join-Path $env:USERPROFILE '.omega\ram'; $exe = Join-Path $home_ 'bin\omega-ram.exe'
Unregister-ScheduledTask -TaskName 'Omega-Win RAM' -Confirm:$false -ErrorAction SilentlyContinue
Get-Process omega-ram -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
if (Test-Path $exe) { & $exe --restore | Out-Host; & $exe --thaw | Out-Host }   # --thaw: apps P5 froze and P7 caps
if ($Purge) { Remove-Item $home_ -Recurse -Force } else { Remove-Item (Join-Path $home_ 'bin') -Recurse -Force -ErrorAction SilentlyContinue }
"Omega RAM Engine removido" + ($(if ($Purge) { ' (dados apagados)' } else { " (dados mantidos em $home_)" }))
