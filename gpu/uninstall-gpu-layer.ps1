# Removes the Omega GPU layer (admin). Optional -RestoreDriverSettings loads the oldest backup (taken before the layer
# ever ran) back into the driver. Logs/backups in %USERPROFILE%\.omega\gpu are kept unless -Purge.
param([switch]$RestoreDriverSettings, [switch]$Purge)
$home2 = Join-Path $env:USERPROFILE '.omega\gpu'
Unregister-ScheduledTask -TaskName 'Omega-Win GPU' -Confirm:$false -ErrorAction SilentlyContinue
Get-Process omega-gpu -ErrorAction SilentlyContinue | Stop-Process -Force
if ($RestoreDriverSettings) {
  $first = Get-ChildItem (Join-Path $home2 'backups') -Filter 'drs-*.nvx' | Sort-Object LastWriteTime | Select-Object -First 1
  if ($first) { & (Join-Path $env:ProgramFiles 'Omega-Win\omega-gpu.exe') --restore $first.FullName | Out-Host }
}
Remove-Item (Join-Path $env:ProgramFiles 'Omega-Win\omega-gpu.exe') -Force -ErrorAction SilentlyContinue
if ($Purge) { Remove-Item $home2 -Recurse -Force -ErrorAction SilentlyContinue }
'camada GPU removida'
