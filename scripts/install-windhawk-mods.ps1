# Installs + configures the Windhawk mods listed in windhawk/omega-mods.json, the same way the Windhawk app does:
#   compile windhawk/mods/<id>.wh.cpp with Windhawk's bundled clang -> %ProgramData%\Windhawk\Engine\Mods\64\<id>_<ver>_<n>.dll
#   then write HKLM\SOFTWARE\Windhawk\Engine\Mods\<id> (+ \Settings). Mods stay visible/manageable in the Windhawk app.
# Re-running only recompiles when a mod's version changes; settings are always rewritten.
# Self-elevates (one UAC prompt). Revert: uninstall.ps1 (or disable the mods in the Windhawk app).
param([switch]$Elevated)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot

if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  $log = Join-Path $env:TEMP 'omega-windhawk.log'
  $p = Start-Process powershell -Verb RunAs -Wait -PassThru -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', "& '$PSCommandPath' -Elevated *> '$log'; exit `$LASTEXITCODE"
  Get-Content $log
  exit $p.ExitCode
}

$wh = "$env:ProgramFiles\Windhawk"
$ini = Get-Content "$wh\windhawk.ini" -Raw
$enginePath = Join-Path $wh ([regex]::Match($ini, 'EnginePath=(.+)').Groups[1].Value.Trim())
$compiler = Join-Path $wh 'Compiler'
$modsDir = "$env:ProgramData\Windhawk\Engine\Mods\64"
$regBase = 'HKLM:\SOFTWARE\Windhawk\Engine\Mods'
$target = 'x86_64-w64-mingw32'
New-Item -ItemType Directory -Force $modsDir | Out-Null

# Runtime libs the compiled mods link against (same copy the Windhawk app performs).
foreach ($pair in @(@('libc++.dll', 'libc++.whl'), @('libunwind.dll', 'libunwind.whl'), @('windhawk-mod-shim.dll', 'windhawk-mod-shim.dll'))) {
  $from = Join-Path $compiler "$target\bin\$($pair[0])"; $to = Join-Path $modsDir $pair[1]
  if (-not (Test-Path $to) -or (Get-Item $from).LastWriteTime -ne (Get-Item $to).LastWriteTime) { Copy-Item $from $to -Force }
}

# {a:{b:[x,y]}} -> "a.b[0]"=x, "a.b[1]"=y   (the key format mods read with Wh_Get*Setting)
function Flatten($obj, $prefix, $out) {
  if ($obj -is [System.Management.Automation.PSCustomObject]) {
    foreach ($p in $obj.PSObject.Properties) { Flatten $p.Value ($(if ($prefix) { "$prefix.$($p.Name)" } else { $p.Name })) $out }
  } elseif ($obj -is [array]) {
    for ($i = 0; $i -lt $obj.Count; $i++) { Flatten $obj[$i] "$prefix[$i]" $out }
  } else { $out[$prefix] = $obj }
}

$config = Get-Content (Join-Path $root 'windhawk\omega-mods.json') -Raw -Encoding UTF8 | ConvertFrom-Json
foreach ($mod in $config.mods) {
  $id = $mod.id
  $src = Join-Path $root "windhawk\mods\$id.wh.cpp"
  $text = Get-Content $src -Raw -Encoding UTF8
  $meta = [regex]::Match($text, '==WindhawkMod==([\s\S]*?)==/WindhawkMod==').Groups[1].Value
  $tag = { param($n) [regex]::Matches($meta, "//\s*@$n\s+(.+)") | ForEach-Object { $_.Groups[1].Value.Trim() } }
  $version = & $tag 'version' | Select-Object -First 1
  $key = Join-Path $regBase $id
  $current = Get-ItemProperty $key -ErrorAction SilentlyContinue

  if (-not $current -or $current.Version -ne $version -or -not (Test-Path (Join-Path $modsDir $current.LibraryFileName))) {
    $dll = '{0}_{1}_{2}.dll' -f $id, $version, (Get-Random -Minimum 100000 -Maximum 999999)
    $opts = (& $tag 'compilerOptions' | Select-Object -First 1) -split '\s+' | Where-Object { $_ }
    $clangArgs = @('-std=c++23', '-O2', '-shared', '-DUNICODE', '-D_UNICODE', '-DWINVER=0x0A00', '-D_WIN32_WINNT=0x0A00', '-D_WIN32_IE=0x0A00',
      '-DNTDDI_VERSION=0x0A000008', '-D__USE_MINGW_ANSI_STDIO=0', '-DWH_MOD',
      # \" : Windows PowerShell 5.1 strips bare quotes from native-exe arguments
      ('-DWH_MOD_ID=L\"' + $id + '\"'), ('-DWH_MOD_VERSION=L\"' + $version + '\"'),
      (Join-Path $enginePath '64\windhawk.lib'), '-x', 'c++', $src, '-include', 'windhawk_api.h', '-target', $target,
      '-Wl,--export-all-symbols', '-o', (Join-Path $modsDir $dll)) + $opts
    Write-Host "Compiling $id $version ..."
    Push-Location $compiler
    $ErrorActionPreference = 'Continue'  # clang warnings on stderr must not abort the script
    try { & "$compiler\bin\clang++.exe" @clangArgs 2>&1 | Where-Object { "$_" -match 'error' } | ForEach-Object { Write-Host "  $_" } }
    finally { Pop-Location; $ErrorActionPreference = 'Stop' }
    if ($LASTEXITCODE -or -not (Test-Path (Join-Path $modsDir $dll))) { throw "Compilation failed for $id" }

    New-Item $key -Force | Out-Null
    $vals = [ordered]@{ LibraryFileName = $dll; Version = $version; Architecture = $(if ($mod.architecture) { $mod.architecture } else { (& $tag 'architecture') -join '|' })
      Include = $(if ($mod.include) { [string]$mod.include } else { (& $tag 'include') -join '|' });  # "include" in omega-mods.json narrows a mod (e.g. one that targets *)
      Exclude = ((& $tag 'exclude') -join '|'); IncludeCustom = ''; ExcludeCustom = '' }
    foreach ($v in $vals.GetEnumerator()) { Set-ItemProperty $key $v.Key $v.Value -Type String }
    foreach ($n in 'Disabled', 'LoggingEnabled', 'DebugLoggingEnabled', 'IncludeExcludeCustomOnly', 'PatternsMatchCriticalSystemProcesses') { Set-ItemProperty $key $n 0 -Type DWord }
    if ($current -and $current.LibraryFileName -and $current.LibraryFileName -ne $dll) { Remove-Item (Join-Path $modsDir $current.LibraryFileName) -ErrorAction SilentlyContinue }
  } else { Write-Host "$id $version already installed" }

  # Settings: replace wholesale, then bump SettingsChangeTime so running processes reload them.
  $flat = @{}; Flatten $mod.settings '' $flat
  Remove-Item "$key\Settings" -Recurse -Force -ErrorAction SilentlyContinue
  New-Item "$key\Settings" -Force | Out-Null
  foreach ($kv in $flat.GetEnumerator()) {
    if ($kv.Value -is [bool]) { Set-ItemProperty "$key\Settings" $kv.Key ([int]$kv.Value) -Type DWord }
    elseif ($kv.Value -is [int] -or $kv.Value -is [long]) { Set-ItemProperty "$key\Settings" $kv.Key $kv.Value -Type DWord }
    else { Set-ItemProperty "$key\Settings" $kv.Key ([string]$kv.Value) -Type String }
  }
  Set-ItemProperty $key Disabled ([int][bool]$mod.disabled) -Type DWord  # "disabled": true in omega-mods.json = installed but off
  Set-ItemProperty $key SettingsChangeTime ([int]([DateTimeOffset]::UtcNow.ToUnixTimeSeconds() -band 0x7FFFFFFF)) -Type DWord
  Write-Host "  $id configured ($($flat.Count) settings)"
}
# Mods an earlier Omega version installed but this one dropped: unload (registry key gone) and delete their DLL.
foreach ($id in @($config.removedMods)) {
  if (-not $id) { continue }
  $key = Join-Path $regBase $id
  $dll = (Get-ItemProperty $key -ErrorAction SilentlyContinue).LibraryFileName
  if (Test-Path $key) {
    Remove-Item $key -Recurse -Force
    if ($dll) { Remove-Item (Join-Path $modsDir $dll) -Force -ErrorAction SilentlyContinue }
    Write-Host "Removed $id"
  }
}

# Engine process lists: extra processes to inject into (dwm.exe for the window-frame mods) and processes never to touch
# (anti-cheat protected games). Always appended to the user's own list, whose original value is kept in Omega*Backup for
# uninstall.ps1. Running processes only pick a change up after a service restart.
$engineSettings = 'HKLM:\SOFTWARE\Windhawk\Engine\Settings'
$restart = $false
foreach ($list in @(@('Include', [string]$config.engineInclude), @('Exclude', [string]$config.engineExclude))) {
  $name = $list[0]; $want = $list[1]
  if (-not $want) { continue }
  $es = Get-ItemProperty $engineSettings
  $have = @(([string]$es.$name).Split('|') | Where-Object { $_ })
  $missing = @($want.Split('|') | Where-Object { $_ -and ($have -notcontains $_) })
  if (-not $missing.Count) { continue }
  if ($null -eq $es."Omega${name}Backup") { Set-ItemProperty $engineSettings "Omega${name}Backup" ([string]$es.$name) -Type String }
  Set-ItemProperty $engineSettings $name (($have + $missing) -join '|') -Type String
  Write-Host "Engine $name += $($missing -join '|')"
  $restart = $true
}
if ($restart) { Write-Host 'Restarting the Windhawk service'; Restart-Service Windhawk -Force }
Write-Host 'Windhawk mods done.'
