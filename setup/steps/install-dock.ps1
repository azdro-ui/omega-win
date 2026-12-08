# The installer's dock step (omega-setup.exe): the native dock from the installer's payload (next to this script) into
# %USERPROFILE%\.omega\dock\bin, started with Windows by a user logon task. No UAC. Zebar's task, if any, is disabled (not
# deleted). The same task settings as dock\install.ps1 (which builds from source instead).
$ErrorActionPreference = 'Stop'
$bin = Join-Path $env:USERPROFILE '.omega\dock\bin'; New-Item -ItemType Directory -Force $bin | Out-Null
$exe = Join-Path $bin 'omega-dock.exe'
$dockTask = 'Omega-Win Dock'
Disable-ScheduledTask -TaskName $dockTask -ErrorAction SilentlyContinue | Out-Null
# a polite close first: the dock's agent restores the performance-mode settings
Get-Process omega-dock -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | ForEach-Object { $_.CloseMainWindow() | Out-Null; if (-not $_.WaitForExit(3000)) { $_ | Stop-Process -Force } }
Get-Process omega-dock -ErrorAction SilentlyContinue | Stop-Process -Force   # what is left (a Claude hook in flight: harmless)
Disable-ScheduledTask -TaskName 'Omega-Win Zebar' -ErrorAction SilentlyContinue | Out-Null
Get-Process zebar -ErrorAction SilentlyContinue | Stop-Process -Force
Get-Process omega-turbo -ErrorAction SilentlyContinue | Stop-Process -Force   # the Turbo, started by the dock for a game
Copy-Item (Join-Path $PSScriptRoot 'omega-dock.exe') $exe -Force
Copy-Item (Join-Path $PSScriptRoot 'omega-turbo.exe') $bin -Force
$trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
$trigger.Delay = 'PT5S'
# keep-alive: every 2 min it runs again; IgnoreNew + the dock's own single-instance mutex make that a no-op
$trigger.Repetition = (New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 2)).Repetition
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
$principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName $dockTask -Action (New-ScheduledTaskAction -Execute $exe) -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
Start-ScheduledTask -TaskName $dockTask
"dock instalado: $exe"
