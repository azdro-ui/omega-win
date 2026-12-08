# Omega-Win perf cycle 3 (admin), approved 2026-11-27: Windows Widgets off by the official policy; OneDrive's logon task
# disabled (the user had already turned OneDrive off in Startup apps; the task bypassed it). Undo: revert-cycle3.ps1.
$bak = Join-Path $PSScriptRoot 'backup'; New-Item -ItemType Directory -Force $bak | Out-Null
$log = Join-Path $PSScriptRoot 'results\apply-cycle3.txt'
& {
  $state = [ordered]@{}
  $k = 'HKLM:\SOFTWARE\Policies\Microsoft\Dsh'
  $state['dsh:AllowNewsAndInterests'] = (Get-ItemProperty $k -Name AllowNewsAndInterests -ErrorAction SilentlyContinue).AllowNewsAndInterests  # $null = not set
  # Windows 11 24H2+ protects this key against script writes (access denied even elevated): report it, never work around it
  try { New-Item $k -Force -ErrorAction Stop | Out-Null; New-ItemProperty $k -Name AllowNewsAndInterests -Value 0 -PropertyType DWord -Force -ErrorAction Stop | Out-Null; "Widgets: política AllowNewsAndInterests = 0" }
  catch { "Widgets: o Windows bloqueou a política (chave protegida) — desligar em Configurações > Personalização > Barra de tarefas > Widgets" }
  Get-Process WidgetBoard, WidgetService, MicrosoftStartFeedProvider -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  $t = Get-ScheduledTask | Where-Object TaskName -like 'OneDrive Startup Task*' | Select-Object -First 1
  if ($t) { $state['task:onedrive'] = "$($t.TaskPath)|$($t.TaskName)|$($t.State)"; Disable-ScheduledTask -InputObject $t | Out-Null; "OneDrive: tarefa de logon desativada ($($t.TaskName))" }
  if (-not (Test-Path "$bak\cycle3.json")) { $state | ConvertTo-Json | Set-Content -Encoding utf8 "$bak\cycle3.json" }
} *>&1 | Out-File -Encoding utf8 $log
