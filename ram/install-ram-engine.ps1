# Installs the Omega RAM Engine (no admin needed): copies omega-ram.exe + dashboard to %USERPROFILE%\.omega\ram\bin and
# registers a logon task for the current user (standard privileges). Restarts itself after a crash; the new instance undoes
# any change the old one left behind (same journals for both builds). Undo everything: ram\uninstall-ram-engine.ps1
#   install-ram-engine.ps1            the Rust engine (ram\core, since 2026-12-04)
#   install-ram-engine.ps1 -CSharp    back to the C# engine (ram\engine): same files, journals and dashboard
param([switch]$CSharp)
$ErrorActionPreference = 'Stop'
$bin = Join-Path $env:USERPROFILE '.omega\ram\bin'; New-Item -ItemType Directory -Force $bin | Out-Null
$src = if ($CSharp) { Join-Path $PSScriptRoot 'bin\omega-ram.exe' } else { Join-Path $PSScriptRoot 'core\bin\omega-ram.exe' }
if (-not (Test-Path $src)) { throw "não encontrado: $src (compile com $(if ($CSharp) { 'ram\engine\build.ps1' } else { 'ram\core\build.ps1' }))" }
Get-Process omega-ram -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
Copy-Item $src, (Join-Path $PSScriptRoot 'dashboard.html') $bin -Force
Remove-Item (Join-Path $bin 'settings.html') -ErrorAction SilentlyContinue # the page moved into the dock (its Ajustes)
# stutter detective: PresentMon (MIT, Intel) streams the game's frames; ETW without admin for Performance Log Users
Copy-Item (Join-Path (Split-Path $PSScriptRoot) 'gpu\tools\presentmon\PresentMon-2.6.0-x64.exe') (Join-Path $bin 'PresentMon.exe') -Force
$exe = Join-Path $bin 'omega-ram.exe'
$action = New-ScheduledTaskAction -Execute $exe -Argument '--watch' -WorkingDirectory $bin
$trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"; $trigger.Delay = 'PT20S'
# -RestartCount only covers failing to START; a crashed/killed engine was not brought back (tested). This repeating trigger
# is a no-op while it runs (IgnoreNew + the engine's mutex) and revives it within 2 min otherwise.
$revive = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes 2)
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'Omega-Win RAM' -Action $action -Trigger $trigger, $revive -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName 'Omega-Win RAM'; Start-Sleep 4
"motor: " + $(if ($CSharp) { 'C#' } else { 'Rust' }) + " | tarefa: " + (Get-ScheduledTask -TaskName 'Omega-Win RAM').State + " | processo: " + [bool](Get-Process omega-ram -ErrorAction SilentlyContinue)
