# Installs the Omega GPU layer (admin): copies omega-gpu.exe to %ProgramFiles%\Omega-Win (admin-writable only: the task
# runs elevated, so its binary must not live in a user-writable folder), proves the recovery path
# (backup -> restore of that same backup = no-op), registers the logon task "Omega-Win GPU" and starts it.
# Default: the Rust build (gpu\core\bin, from gpu\core\build.ps1); -CSharp installs the C# one (gpu\bin) again: rollback.
# Undo: uninstall-gpu-layer.ps1
param([switch]$CSharp)
$ErrorActionPreference = 'Stop'
$src = if ($CSharp) { Join-Path $PSScriptRoot 'bin\omega-gpu.exe' } else { Join-Path $PSScriptRoot 'core\bin\omega-gpu.exe' }
$home2 = Join-Path $env:USERPROFILE '.omega\gpu'; New-Item -ItemType Directory -Force $home2 | Out-Null
$log = Join-Path $PSScriptRoot 'results\install-gpu-layer.txt'
& {
  $bin = Join-Path $env:ProgramFiles 'Omega-Win'; New-Item -ItemType Directory -Force $bin | Out-Null
  $exe = Join-Path $bin 'omega-gpu.exe'
  Get-Process omega-gpu -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  Copy-Item $src $exe -Force; "instalado: $src"
  & $exe --selftest | Out-Host
  # recovery path test: back up, then load that very backup into the driver (changes nothing, proves restore works)
  $b = (& $exe --backup | Out-String).Trim(); "backup: $b"   # winexe: output only arrives through a pipe
  if ($b -and (Test-Path $b)) { & $exe --restore $b | Out-Host }
  $action = New-ScheduledTaskAction -Execute $exe -Argument '--watch' -WorkingDirectory $bin
  $trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"; $trigger.Delay = 'PT30S'
  # -RestartCount does not revive a killed process (it was down during a whole Valorant match); this is a no-op while it runs
  $revive = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes 2)
  # least privilege: nothing the layer does continuously needs admin (only --restore does, and asks for it when used)
  $principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited
  $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -MultipleInstances IgnoreNew
  Register-ScheduledTask -TaskName 'Omega-Win GPU' -Action $action -Trigger $trigger, $revive -Principal $principal -Settings $settings -Force | Out-Null
  Start-ScheduledTask -TaskName 'Omega-Win GPU'; Start-Sleep 4
  "tarefa: " + (Get-ScheduledTask -TaskName 'Omega-Win GPU').State + " | processo: " + [bool](Get-Process omega-gpu -ErrorAction SilentlyContinue)
} *>&1 | Out-File -Encoding utf8 $log
