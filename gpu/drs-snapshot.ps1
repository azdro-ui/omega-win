# Omega GPU: full backup of the driver-settings database + readable snapshot of what matters (read-only on the driver).
#   gpu\backup\drs-<driver>-<time>.nvx  (official NvAPI_DRS_SaveSettingsToFile format; restore-drs.ps1 loads it back)
param([string]$Exe = 'tlou-i.exe')
. (Join-Path $PSScriptRoot 'nvlib.ps1')
$bak = Join-Path $PSScriptRoot 'backup'; New-Item -ItemType Directory -Force $bak | Out-Null
$drv = (& "$env:SystemRoot\System32\nvidia-smi.exe" --query-gpu=driver_version --format=csv,noheader).Trim()
$rc = [Drs]::Open(); if ($rc -ne 0) { throw "DRS open failed: $rc" }
try {
  $file = Join-Path $bak ("drs-{0}-{1:yyyyMMdd-HHmmss}.nvx" -f $drv, (Get-Date))
  "backup: rc={0} -> {1} ({2:N0} KB)" -f [Drs]::SaveToFile($file), $file, ((Get-Item $file -ErrorAction SilentlyContinue).Length / 1KB)
  $g = [Drs]::Global(); "perfil global atual: " + [Drs]::ProfileName($g)
  "configurações (global | $Exe):"
  $app = [Drs]::FindApp($Exe); $appName = if ($app -ne [IntPtr]::Zero) { [Drs]::ProfileName($app) } else { '(sem perfil)' }
  foreach ($k in $NvSettings.Keys) {
    $gv = [Drs]::Get($g, [uint32]$NvSettings[$k]); $av = if ($app -ne [IntPtr]::Zero) { [Drs]::Get($app, [uint32]$NvSettings[$k]) } else { '' }
    "  {0,-22} global[{1}]   jogo[{2}]" -f $k, $gv, $av
  }
  "perfil do jogo: $appName"
  if ($app -ne [IntPtr]::Zero) { [Drs]::Enum($app) | ForEach-Object { "    $_" } }
} finally { [Drs]::Close() }
