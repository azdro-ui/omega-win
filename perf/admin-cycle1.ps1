# Omega-Win perf, admin batch 1. Read-only except: DPS start type restored to Windows' default (Automatic), with backup.
$res = Join-Path $PSScriptRoot 'results'; $bak = Join-Path $PSScriptRoot 'backup'; New-Item -ItemType Directory -Force $res, $bak | Out-Null
$out = Join-Path $res 'admin-cycle1.txt'
& {
  "== DPS (backup + restaurar padrão Automático) =="
  $s = Get-CimInstance Win32_Service -Filter "Name='DPS'"
  if (-not (Test-Path "$bak\dps.txt")) { "$($s.StartMode)" | Set-Content "$bak\dps.txt" }   # original kept from the first run only
  Set-Service DPS -StartupType Automatic; Start-Service DPS
  "antes: $(Get-Content "$bak\dps.txt") | agora: $((Get-CimInstance Win32_Service -Filter "Name='DPS'").StartMode) / $((Get-Service DPS).Status)"
  "`n== TPM =="
  Get-Tpm | Format-List TpmPresent, TpmReady, TpmEnabled, TpmActivated, TpmOwned, LockedOut, LockoutCount, ManufacturerIdTxt, ManufacturerVersion, AutoProvisioning | Out-String
  try { (Get-CimInstance -Namespace root\cimv2\security\microsofttpm -ClassName Win32_Tpm) | Format-List SpecVersion, ManufacturerVersionInfo, PhysicalPresenceVersionInfo | Out-String } catch { }
  "== powercfg /energy (30 s, só leitura) =="
  $html = Join-Path $res 'energy-report.html'
  powercfg /energy /duration 30 /output $html | Out-String
} *>&1 | Out-File -Encoding utf8 $out
