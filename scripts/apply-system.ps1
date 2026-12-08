# Omega system layer: dark mode, transparency, compact taskbar search, Omega context-menu theme.
# Everything here is reverted by uninstall.ps1 (registry backups in /backup, theme.nss.omega-backup).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$backup = Join-Path $root 'backup'

# Registry backups (only the first time, so a re-run never overwrites the original state).
New-Item -ItemType Directory -Force $backup | Out-Null
$keys = @{
  'accent'            = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent'
  'desktop-colors'    = 'HKCU\Control Panel\Desktop'
  'personalize'       = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
  'dwm'               = 'HKCU\Software\Microsoft\Windows\DWM'
  'explorer-advanced' = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
  'search'            = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Search'
}
foreach ($k in $keys.GetEnumerator()) {
  $f = Join-Path $backup "$($k.Key).reg"
  if (-not (Test-Path $f)) { reg export $k.Value $f /y | Out-Null }
}

# Apple blue (#0A84FF, macOS/iOS dark-mode accent) as the Windows accent: full 7-shade palette like Settings generates
# (Light3..Dark3), RGBA each. Was Omega mint until 2026-11-30 (user: too loud; wanted something soft, Apple-like).
function Set-OmegaAccent {
  # Windows' own accent preference first (what Settings > Personalization > Colors writes): written straight to the
  # registry only, the accent was regenerated in blue from the stored preference when Explorer restarted.
  Add-Type -Namespace Omega -Name Accent -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct PREF { public uint crStartColor; public uint crAccentColor; }
[DllImport("uxtheme.dll", EntryPoint = "#122")] public static extern int SetUserColorPreference(ref PREF p, bool forceCommit);
'@ -ErrorAction SilentlyContinue
  $pref = New-Object Omega.Accent+PREF
  $pref.crStartColor = [uint32]'0xFFB85E00'; $pref.crAccentColor = [uint32]'0xFFDB7100'  # ABGR of Dark2 / Dark1
  [Omega.Accent]::SetUserColorPreference([ref]$pref, $true) | Out-Null
  $shades = '70B6FF', '4AA3FF', '2B93FF', '0A84FF', '0071DB', '005EB8', '004A94', '004A94'
  $bytes = foreach ($h in $shades) { [Convert]::ToByte($h.Substring(0, 2), 16); [Convert]::ToByte($h.Substring(2, 2), 16); [Convert]::ToByte($h.Substring(4, 2), 16); 0 }
  $a = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent'
  New-Item $a -Force | Out-Null
  Set-ItemProperty $a AccentPalette ([byte[]]$bytes) -Type Binary
  Set-ItemProperty $a AccentColorMenu 0xFFDB7100 -Type DWord   # ABGR of Dark1
  Set-ItemProperty $a StartColorMenu 0xFFB85E00 -Type DWord    # ABGR of Dark2
  Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\DWM' AccentColor 0xFFDB7100 -Type DWord
  Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\DWM' ColorizationColor 0xC40071DB -Type DWord
  Set-ItemProperty 'HKCU:\Control Panel\Desktop' AutoColorization 0 -Type DWord      # don't let the wallpaper override it
  Add-Type -Namespace Omega -Name Native -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, UIntPtr w, string l, uint f, uint t, out UIntPtr r);' -ErrorAction SilentlyContinue
  $r = [UIntPtr]::Zero
  # Windows regenerates the accent palette from the active .theme file whenever it re-applies the theme (seen on
  # 2026-11-24: the palette went back to blue). Store the accent there too; the original file is kept once for uninstall.
  $themeFile = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes' -ErrorAction SilentlyContinue).CurrentTheme
  # only the user's own theme file (built-in themes live under C:\Windows and must never be edited)
  if ($themeFile -and (Test-Path $themeFile) -and $themeFile.StartsWith($env:LOCALAPPDATA, [StringComparison]::OrdinalIgnoreCase)) { try {
    $bak = Join-Path $root 'backup\current.theme'
    if (-not (Test-Path $bak)) { Copy-Item $themeFile $bak; Set-Content (Join-Path $root 'backup\current.theme.path') $themeFile }
    $t = [IO.File]::ReadAllText($themeFile, [Text.Encoding]::Default)  # .theme files are ANSI
    $t2 = [regex]::Replace($t, '(?im)^ColorizationColor=[^\r\n]*', 'ColorizationColor=0XC40071DB')
    $t2 = [regex]::Replace($t2, '(?im)^AutoColorization=[^\r\n]*', 'AutoColorization=0')
    if ($t2 -ne $t) { [IO.File]::WriteAllText($themeFile, $t2, [Text.Encoding]::Default) }
  } catch { Write-Warning "Theme file not updated ($themeFile): $_" } }
  [Omega.Native]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, 'ImmersiveColorSet', 2, 3000, [ref]$r) | Out-Null
}

$p = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
Set-ItemProperty $p AppsUseLightTheme 0 -Type DWord
Set-ItemProperty $p SystemUsesLightTheme 0 -Type DWord
Set-ItemProperty $p EnableTransparency 1 -Type DWord   # acrylic needs it
Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search' SearchboxTaskbarMode 1 -Type DWord  # icon only: compact dock
Set-OmegaAccent
try { Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' TaskbarDa 0 -Type DWord }
catch { Write-Warning 'Widgets button is protected on this build: turn it off in Settings > Personalization > Taskbar.' }

# Context-menu theme (Program Files needs elevation: one UAC prompt).
# The stock theme is kept in backup\nilesoft-theme.nss for uninstall.ps1.
$nss = Join-Path $root 'shell\theme.nss'
$dst = 'C:\Program Files\Nilesoft Shell\imports\theme.nss'
$bak = Join-Path $backup 'nilesoft-theme.nss'
# keep the stock theme once (uninstall.ps1 puts it back), then install Omega's
$cmd = "if (-not (Test-Path '$bak')) { Copy-Item -LiteralPath '$dst' -Destination '$bak' }; Copy-Item -LiteralPath '$nss' -Destination '$dst' -Force"
if ((Get-FileHash $nss).Hash -ne (Get-FileHash $dst -ErrorAction SilentlyContinue).Hash) { Start-Process powershell -Verb RunAs -Wait -ArgumentList '-NoProfile', '-EncodedCommand', [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd)) }

# Let Explorer pick up theme + taskbar changes.
Stop-Process -Name explorer -Force
Write-Host 'System layer applied.'
