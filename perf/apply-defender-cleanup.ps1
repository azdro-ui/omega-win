# Removes Defender exclusions that point to folders that no longer exist (OInstall leftovers). Tightens security only.
# Backup of the full exclusion list: perf\backup\defender-exclusions.txt (re-add with Add-MpPreference -ExclusionPath).
$bak = Join-Path $PSScriptRoot 'backup'; New-Item -ItemType Directory -Force $bak | Out-Null
$log = Join-Path $PSScriptRoot 'results\apply-defender-cleanup.txt'
& {
  $p = Get-MpPreference
  if (-not (Test-Path "$bak\defender-exclusions.txt")) { $p.ExclusionPath | Set-Content -Encoding utf8 "$bak\defender-exclusions.txt" }
  foreach ($x in $p.ExclusionPath) {
    if ($x -match 'OInstall|oinstall_tmp|Office 2013-2024 C2R' -and -not (Test-Path -LiteralPath $x)) { Remove-MpPreference -ExclusionPath $x; "removida: $x" }
    else { "mantida: $x" }
  }
  "agora: " + ((Get-MpPreference).ExclusionPath -join ' | ')
} *>&1 | Out-File -Encoding utf8 $log
