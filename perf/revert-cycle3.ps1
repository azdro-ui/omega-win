# Undo cycle 3 (admin): widgets policy back to its previous state, OneDrive logon task re-enabled.
$f = Join-Path $PSScriptRoot 'backup\cycle3.json'
if (-not (Test-Path $f)) { 'sem backup do ciclo 3'; return }
$s = Get-Content $f -Raw | ConvertFrom-Json
$k = 'HKLM:\SOFTWARE\Policies\Microsoft\Dsh'
if ($null -eq $s.'dsh:AllowNewsAndInterests') { Remove-ItemProperty $k -Name AllowNewsAndInterests -ErrorAction SilentlyContinue; 'Widgets: política removida (padrão)' }
else { New-ItemProperty $k -Name AllowNewsAndInterests -Value $s.'dsh:AllowNewsAndInterests' -PropertyType DWord -Force | Out-Null; 'Widgets: política restaurada' }
if ($s.'task:onedrive') { $p, $n, $st = $s.'task:onedrive' -split '\|'; if ($st -ne 'Disabled') { Enable-ScheduledTask -TaskPath $p -TaskName $n | Out-Null; 'OneDrive: tarefa de logon reativada' } }
