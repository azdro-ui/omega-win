# Undo cycle 2 (admin): restores the autostart values, the Adobe task and Radmin's service start mode from backup\cycle2.json.
# Flixmate is not reinstalled (it was a removal the user asked for).
$f = Join-Path $PSScriptRoot 'backup\cycle2.json'
if (-not (Test-Path $f)) { 'sem backup do ciclo 2'; return }
$s = Get-Content $f -Raw | ConvertFrom-Json
$run = 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run'
foreach ($p in $s.PSObject.Properties) {
  if ($p.Name -like 'run:*') { New-ItemProperty $run -Name $p.Name.Substring(4) -Value $p.Value -PropertyType String -Force | Out-Null; "autostart restaurado: $($p.Name.Substring(4))" }
  elseif ($p.Name -eq 'task:AdobeGCInvokerLogon' -and $p.Value -ne 'Disabled') { Enable-ScheduledTask -TaskName 'AdobeGCInvokerLogon' | Out-Null; 'tarefa reativada' }
  elseif ($p.Name -eq 'svc:RvControlSvc') { Set-Service RvControlSvc -StartupType ($(if ($p.Value -eq 'Auto') { 'Automatic' } else { $p.Value })); Start-Service RvControlSvc -ErrorAction SilentlyContinue; "Radmin: serviço -> $($p.Value)" }
  elseif ($p.Name -eq 'shortcut') { Remove-Item -LiteralPath $p.Value -ErrorAction SilentlyContinue; 'atalho removido' }
}
