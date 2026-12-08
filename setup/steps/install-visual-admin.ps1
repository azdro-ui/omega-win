# The installer's elevated half of "Visual do Windows" (run from %USERPROFILE%\.omega\app\steps, already elevated):
# installs what's missing of Windhawk and Nilesoft Shell (winget), puts the Omega context-menu theme in place (the stock one
# is kept once in ..\backup for scripts\uninstall.ps1) and installs + configures the Windhawk mods. The user half,
# scripts\apply-system.ps1 (dark mode, accent: HKCU), runs afterwards outside the elevation.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot

function Install-Tool($id, $exe) {
  if (Test-Path $exe) { Write-Host "${id}: já instalado"; return }
  Write-Host "${id}: baixando e instalando…"
  winget install --id $id --exact --silent --accept-package-agreements --accept-source-agreements --disable-interactivity | Out-Host
  if (-not (Test-Path $exe)) { throw "$id não foi instalado (winget terminou com $LASTEXITCODE)" }
  # installed by the Omega (it wasn't there before): the uninstaller removes only these
  $rec = Join-Path $root 'backup\tools-installed.txt'
  New-Item -ItemType Directory -Force (Split-Path $rec) | Out-Null
  Add-Content -LiteralPath $rec -Value $id
}
Install-Tool 'RamenSoftware.Windhawk' "$env:ProgramFiles\Windhawk\windhawk.exe"
Install-Tool 'Nilesoft.Shell' "$env:ProgramFiles\Nilesoft Shell\shell.exe"

$dst = "$env:ProgramFiles\Nilesoft Shell\imports\theme.nss"
$bak = Join-Path $root 'backup\nilesoft-theme.nss'
New-Item -ItemType Directory -Force (Split-Path $bak) | Out-Null
if (-not (Test-Path $bak) -and (Test-Path $dst)) { Copy-Item -LiteralPath $dst -Destination $bak }
Copy-Item -LiteralPath (Join-Path $root 'shell\theme.nss') -Destination $dst -Force

& (Join-Path $root 'scripts\install-windhawk-mods.ps1')
