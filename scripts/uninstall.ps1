# Reverts Omega-Win. Default: restores the original look but keeps the tools installed.
#   -RemoveTools  also uninstalls Windhawk, Zebar and Nilesoft Shell (winget).
# One UAC prompt (Windhawk mods live in HKLM / ProgramData, the menu theme in Program Files).
param([switch]$RemoveTools)
$ErrorActionPreference = 'Continue'
$root = Split-Path $PSScriptRoot
$backup = Join-Path $root 'backup'

# 0. Native layers (2026-12): the Rust dock (a polite close lets it restore performance-mode settings), then the RAM engine
#    (P2 priorities back, P5 frozen apps and P7 caps released by --thaw), the GPU layer and the Modo Console tasks.
Unregister-ScheduledTask -TaskName 'Omega-Win Dock' -Confirm:$false -ErrorAction SilentlyContinue
Get-Process omega-dock -ErrorAction SilentlyContinue | ForEach-Object { $_.CloseMainWindow() | Out-Null; if (-not $_.WaitForExit(3000)) { $_ | Stop-Process -Force } }
Get-Process omega-turbo -ErrorAction SilentlyContinue | Stop-Process -Force   # the Omega Turbo (started by the dock for games)
foreach ($step in { & (Join-Path $root 'ram\uninstall-ram-engine.ps1') }, { & (Join-Path $root 'gpu\uninstall-gpu-layer.ps1') },
                   { & (Join-Path $root 'ram\install-console.ps1') -Uninstall }) {
  try { & $step } catch { Write-Warning $_ }   # one layer failing must not stop the rest of the revert
}

# 1. Widgets. Stop Zebar first and give the agent time to exit by itself: on stdin EOF it restores whatever
#    performance mode changed (transparency, window animations). Killing both at once skipped that.
Get-Process zebar -ErrorAction SilentlyContinue | Stop-Process -Force
Get-Process omega-battery -ErrorAction SilentlyContinue | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
Get-Process omega-battery -ErrorAction SilentlyContinue | Stop-Process -Force
$perfFile = Join-Path $env:LOCALAPPDATA 'Omega\perf-restore.txt'
if (Test-Path $perfFile) {  # agent died mid-game: put transparency back from its saved value
  $v = (Get-Content $perfFile -Raw) -split "`n"
  $pk = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
  if ($v.Count -gt 2 -and $v[2].Trim()) { Set-ItemProperty $pk EnableTransparency ([int]$v[2]) -Type DWord }
  else { Remove-ItemProperty $pk EnableTransparency -ErrorAction SilentlyContinue }
}
Remove-Item (Join-Path $env:LOCALAPPDATA 'Omega') -Recurse -Force -ErrorAction SilentlyContinue
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' OmegaIsland -ErrorAction SilentlyContinue
Unregister-ScheduledTask -TaskName 'Omega-Win Zebar' -Confirm:$false -ErrorAction SilentlyContinue
$zebarDir = Join-Path $env:USERPROFILE '.glzr\zebar'
Remove-Item (Join-Path $zebarDir 'omega') -Recurse -Force -ErrorAction SilentlyContinue
$settings = Join-Path $zebarDir 'settings.json'
if (Test-Path "$settings.omega-backup") { Move-Item "$settings.omega-backup" $settings -Force }
else { Remove-Item $settings -ErrorAction SilentlyContinue }  # created by Omega: it would point at the deleted pack

# 2. Registry: restore only the values Omega writes, from the .reg exports taken before any change. Importing the
#    whole keys would also roll back everything changed since (wallpaper, Explorer optionsâ€¦) and never removes values
#    Omega created. A value missing from its export did not exist: it is deleted.
function Get-RegBackupValue($file, $name) {
  if (-not (Test-Path $file)) { return @{ found = $false; known = $false } }
  $text = (Get-Content $file -Raw) -replace "\\\r?\n\s*", ''   # join continuation lines of hex: values
  $m = [regex]::Match($text, '(?m)^"' + [regex]::Escape($name) + '"=(dword:([0-9a-fA-F]{8})|hex:([0-9a-fA-F,]*))')
  if (-not $m.Success) { return @{ found = $false; known = $true } }
  if ($m.Groups[2].Success) { return @{ found = $true; known = $true; type = 'DWord'; value = [int64]('0x' + $m.Groups[2].Value) -band 0xFFFFFFFF } }
  $bytes = [byte[]]@($m.Groups[3].Value.Split(',') | Where-Object { $_ } | ForEach-Object { [Convert]::ToByte($_, 16) })
  return @{ found = $true; known = $true; type = 'Binary'; value = $bytes }
}
$omegaValues = @(
  @('personalize', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize', 'AppsUseLightTheme'),
  @('personalize', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize', 'SystemUsesLightTheme'),
  @('personalize', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize', 'EnableTransparency'),
  @('search', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search', 'SearchboxTaskbarMode'),
  @('explorer-advanced', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced', 'TaskbarDa'),
  @('accent', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent', 'AccentPalette'),
  @('accent', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent', 'AccentColorMenu'),
  @('accent', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent', 'StartColorMenu'),
  @('dwm', 'HKCU:\Software\Microsoft\Windows\DWM', 'AccentColor'),
  @('dwm', 'HKCU:\Software\Microsoft\Windows\DWM', 'ColorizationColor'),
  @('desktop-colors', 'HKCU:\Control Panel\Desktop', 'AutoColorization')
)
foreach ($v in $omegaValues) {
  $b = Get-RegBackupValue (Join-Path $backup "$($v[0]).reg") $v[2]
  if (-not $b.known) { continue }  # no export at all (key did not exist): nothing reliable to restore from
  if ($b.found) {
    if (-not (Test-Path $v[1])) { New-Item $v[1] -Force | Out-Null }
    if ($b.type -eq 'DWord') { $d = [int64]$b.value; if ($d -gt 2147483647) { $d -= 4294967296 }; Set-ItemProperty $v[1] $v[2] ([int]$d) -Type DWord -ErrorAction SilentlyContinue }
    else { Set-ItemProperty $v[1] $v[2] $b.value -Type Binary -ErrorAction SilentlyContinue }
  } else { Remove-ItemProperty $v[1] $v[2] -ErrorAction SilentlyContinue }
}
# The Accent key did not exist before Omega only if the other exports were taken but this one could not be
# (no backups at all = apply-system never ran here: leave the user's key alone).
if ((Test-Path (Join-Path $backup 'personalize.reg')) -and -not (Test-Path (Join-Path $backup 'accent.reg'))) {
  Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent' -Recurse -ErrorAction SilentlyContinue
}
# Windows regenerates the accent from its stored colour preference when Explorer restarts: restore that too
# (same uxtheme call apply-system uses), with the original colours from the export.
$origStart = Get-RegBackupValue (Join-Path $backup 'accent.reg') 'StartColorMenu'
$origAccent = Get-RegBackupValue (Join-Path $backup 'accent.reg') 'AccentColorMenu'
if ($origStart.found -and $origAccent.found) {
  Add-Type -Namespace Omega -Name AccentRestore -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct PREF { public uint crStartColor; public uint crAccentColor; }
[DllImport("uxtheme.dll", EntryPoint = "#122")] public static extern int SetUserColorPreference(ref PREF p, bool forceCommit);
'@ -ErrorAction SilentlyContinue
  $pref = New-Object Omega.AccentRestore+PREF
  $pref.crStartColor = [uint32]$origStart.value; $pref.crAccentColor = [uint32]$origAccent.value
  [Omega.AccentRestore]::SetUserColorPreference([ref]$pref, $true) | Out-Null
}

$themeBak = Join-Path $backup 'current.theme'; $themePath = Join-Path $backup 'current.theme.path'
if ((Test-Path $themeBak) -and (Test-Path $themePath)) { Copy-Item $themeBak (Get-Content $themePath -Raw).Trim() -Force }  # original accent in the theme file

# 3. Elevated part: remove the Windhawk mods Omega installed (current list + ones older versions installed),
#    restore Windhawk's engine include list and the stock context-menu theme.
$config = Get-Content (Join-Path $root 'windhawk\omega-mods.json') -Raw | ConvertFrom-Json
$ids = (@($config.mods.id) + @($config.removedMods) | Where-Object { $_ }) -join ','
$stock = Join-Path $backup 'nilesoft-theme.nss'
$cmd = @"
foreach (`$id in '$ids'.Split(',')) {
  `$k = "HKLM:\SOFTWARE\Windhawk\Engine\Mods\`$id"
  `$dll = (Get-ItemProperty `$k -ErrorAction SilentlyContinue).LibraryFileName
  Remove-Item `$k -Recurse -Force -ErrorAction SilentlyContinue
  if (`$dll) { Remove-Item "`$env:ProgramData\Windhawk\Engine\Mods\64\`$dll" -Force -ErrorAction SilentlyContinue }
}
`$es = 'HKLM:\SOFTWARE\Windhawk\Engine\Settings'
`$p = Get-ItemProperty `$es -ErrorAction SilentlyContinue
`$restart = `$false
foreach (`$n in 'Include', 'Exclude') {
  if (`$null -ne `$p."Omega`${n}Backup") {
    Set-ItemProperty `$es `$n ([string]`$p."Omega`${n}Backup") -Type String
    Remove-ItemProperty `$es "Omega`${n}Backup"
    `$restart = `$true
  }
}
if (-not `$restart -and `$p.Include -eq 'dwm.exe') { Set-ItemProperty `$es Include '' -Type String; `$restart = `$true }
if (`$restart) { Restart-Service Windhawk -Force }
if (Test-Path '$stock') { Copy-Item -LiteralPath '$stock' -Destination 'C:\Program Files\Nilesoft Shell\imports\theme.nss' -Force }
"@
Start-Process powershell -Verb RunAs -Wait -ArgumentList '-NoProfile', '-EncodedCommand', [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd))

if ($RemoveTools) {
  # only the tools the Omega installed itself (recorded since 2026-12-08); an older install has no record: all it may have brought
  $rec = Join-Path $backup 'tools-installed.txt'
  $ids = if (Test-Path $rec) { @(Get-Content $rec | Where-Object { $_ -match '\.' } | Sort-Object -Unique) } else { @('glzr-io.zebar', 'Nilesoft.Shell', 'RamenSoftware.Windhawk') }
  foreach ($id in $ids) { winget uninstall --id $id --exact --disable-interactivity }
}

# 4. The taskbar's pinned apps as they were before the Omega (saved by the installer on its first install). The dock reads
#    and edits the same pin folder, and Windows keeps its own list in the Taskband key: both go back, then Explorer
#    restarts below and reads them.
$pinsBak = Join-Path $backup 'taskbar-pins'
if (Test-Path $pinsBak) {
  $pinDir = Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar'
  New-Item -ItemType Directory -Force $pinDir | Out-Null
  Get-ChildItem -LiteralPath $pinDir -File -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
  Copy-Item (Join-Path $pinsBak '*') $pinDir -Force -ErrorAction SilentlyContinue
  $tb = Join-Path $backup 'taskband.reg'
  if (Test-Path $tb) {
    reg.exe delete 'HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband' /f 2>&1 | Out-Null
    reg.exe import $tb 2>&1 | Out-Null
  }
}

Stop-Process -Name explorer -Force  # Explorer restarts by itself, without the mods and with the original theme
Write-Host 'Omega-Win reverted. A full rollback is also available via the "Omega-Win: antes do redesign" restore point.'
