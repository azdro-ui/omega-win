# Switches the dock from Zebar (WebView2) to the native Omega dock, or back with -Uninstall. No UAC: user logon tasks.
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'bin\omega-dock.exe'
$zebarTask = 'Omega-Win Zebar'; $dockTask = 'Omega-Win Dock'

function Stop-Dock {
  # a polite close first: the dock shows Zebar's pill again and its agent restores performance-mode settings
  Get-Process omega-dock -ErrorAction SilentlyContinue | ForEach-Object { $_.CloseMainWindow() | Out-Null; if (-not $_.WaitForExit(3000)) { $_ | Stop-Process -Force } }
}

if ($Uninstall) {
  Unregister-ScheduledTask -TaskName $dockTask -Confirm:$false -ErrorAction SilentlyContinue
  Stop-Dock
  Enable-ScheduledTask -TaskName $zebarTask -ErrorAction SilentlyContinue | Out-Null
  Start-ScheduledTask -TaskName $zebarTask -ErrorAction SilentlyContinue
  Write-Host 'Zebar dock restored; native dock removed from startup.'
  return
}

& (Join-Path $PSScriptRoot 'build.ps1') | Out-Null
# Zebar off (its task disabled, not deleted: -Uninstall brings it back as it was)
Disable-ScheduledTask -TaskName $zebarTask -ErrorAction SilentlyContinue | Out-Null
Get-Process zebar -ErrorAction SilentlyContinue | Stop-Process -Force
Stop-Dock
$trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
$trigger.Delay = 'PT5S'
# keep-alive as the Zebar task: every 2 min it runs again; IgnoreNew + the dock's own single-instance mutex make that a no-op
$trigger.Repetition = (New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 2)).Repetition
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
$principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName $dockTask -Action (New-ScheduledTaskAction -Execute $exe) -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
Start-ScheduledTask -TaskName $dockTask
# listed in Windows' installed apps, to be uninstalled from there (setup\build.ps1 builds it)
$setup = Join-Path $PSScriptRoot '..\setup\bin\omega-setup.exe'
if (Test-Path $setup) { & $setup --register (Split-Path $PSScriptRoot) | Out-Null }
Write-Host "Native dock running and set to start with Windows. Back to Zebar: .\dock\install.ps1 -Uninstall"
