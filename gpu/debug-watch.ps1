# Debug (admin): stop the task's instance, run --watch elevated for 10 s with output captured, then restart the task.
$out = Join-Path $PSScriptRoot 'results\debug-watch.txt'
$exe = Join-Path $env:ProgramFiles 'Omega-Win\omega-gpu.exe'
& {
  "LOCALAPPDATA (elevado): $env:LOCALAPPDATA | usuário: $env:USERNAME"
  Stop-ScheduledTask -TaskName 'Omega-Win GPU' -ErrorAction SilentlyContinue; Get-Process omega-gpu -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  $p = Start-Process $exe -ArgumentList '--watch' -PassThru -RedirectStandardOutput "$env:TEMP\og-out.txt" -RedirectStandardError "$env:TEMP\og-err.txt" -WindowStyle Hidden
  Start-Sleep 10
  "vivo após 10 s: " + (-not $p.HasExited) + $(if ($p.HasExited) { " (código $($p.ExitCode))" } else { '' })
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  "stdout: " + (Get-Content "$env:TEMP\og-out.txt" -Raw); "stderr: " + (Get-Content "$env:TEMP\og-err.txt" -Raw)
  "log (fim):"; Get-Content (Join-Path $env:LOCALAPPDATA 'Omega\gpu\log.txt') -Tail 5
  Start-ScheduledTask -TaskName 'Omega-Win GPU'
} *>&1 | Out-File -Encoding utf8 $out
