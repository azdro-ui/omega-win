# Deploys the Omega dock widget pack into Zebar and makes it the only startup widget.
# Reversible: the previous settings.json is kept as settings.json.omega-backup (see uninstall.ps1).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$zebarDir = Join-Path $env:USERPROFILE '.glzr\zebar'
$dest = Join-Path $zebarDir 'omega'
$exe = Join-Path $dest 'omega-battery.exe'

& (Join-Path $root 'battery\build.ps1')

Get-Process zebar -ErrorAction SilentlyContinue | Stop-Process -Force
# the agent exits on its own once Zebar's pipe closes (restoring performance mode first); its exe must be unlocked to copy
try { Get-Process omega-battery -ErrorAction SilentlyContinue | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue } catch { } # it may exit between the two calls
Get-Process omega-battery -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300
Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue  # no stale files from older versions
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item (Join-Path $root 'zebar\omega\*') $dest -Recurse -Force

# Fill the shell privilege with this machine's absolute helper path (JSON-escaped).
$zpack = Join-Path $dest 'zpack.json'
$utf8 = New-Object System.Text.UTF8Encoding $false  # Zebar's JSON parser rejects a BOM (PS 5.1 'utf8' adds one)
[IO.File]::WriteAllText($zpack, (Get-Content $zpack -Raw).Replace('__OMEGA_BATTERY_EXE__', $exe.Replace('\', '\\')), $utf8)

$settings = Join-Path $zebarDir 'settings.json'
if ((Test-Path $settings) -and -not (Test-Path "$settings.omega-backup")) { Copy-Item $settings "$settings.omega-backup" }
$json = @{
  '$schema' = 'https://github.com/glzr-io/zebar/raw/v3.3.1/resources/settings-schema.json'
  startupConfigs = @(@{ pack = 'omega'; widget = 'tray'; preset = 'default' })
} | ConvertTo-Json -Depth 5
[IO.File]::WriteAllText($settings, $json, $utf8)

$zebarExe = "$env:ProgramFiles\glzr.io\Zebar\zebar.exe"
# Start with Windows through a logon task, 20 s after logon: on 2026-11-25 the plain Run entry fired while the WebView2
# runtime was updating itself at logon and Zebar never came up. The task also retries if Zebar fails to start.
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' OmegaIsland -ErrorAction SilentlyContinue
$trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
$trigger.Delay = 'PT20S'
# keep-alive: every 2 min the task runs again; with IgnoreNew it does nothing while Zebar (the task's process) is running,
# and brings it back if it exited for any reason (2026-11-25: Zebar disappeared mid-session, nothing restarted it)
$trigger.Repetition = (New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 2)).Repetition
$taskSettings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -MultipleInstances IgnoreNew
$principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName 'Omega-Win Zebar' -Action (New-ScheduledTaskAction -Execute $zebarExe) -Trigger $trigger -Settings $taskSettings -Principal $principal -Force | Out-Null
Start-ScheduledTask -TaskName 'Omega-Win Zebar'  # started by Task Scheduler, not as a child of this shell
Write-Host "Omega dock deployed to $dest"
