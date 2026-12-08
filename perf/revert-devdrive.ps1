# Removes the Dev Drive (admin): boot task, dismount, delete the VHDX. Refuses while it holds files unless -Force
# (deleting the image deletes everything inside it).
param([string]$Letter = 'X', [string]$Vhd = 'D:\DevDrive\DevDrive.vhdx', [switch]$Force)
$items = @(Get-ChildItem "${Letter}:\" -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -notin 'System Volume Information', '$RECYCLE.BIN', 'omega-bench' })
if ($items.Count -and -not $Force) { "o Dev Drive tem $($items.Count) item(ns); mova-os antes ou use -Force (apaga tudo)"; return }
Unregister-ScheduledTask -TaskName 'Omega-Win Dev Drive' -Confirm:$false -ErrorAction SilentlyContinue
Dismount-DiskImage -ImagePath $Vhd -ErrorAction SilentlyContinue | Out-Null
Remove-Item $Vhd -Force -ErrorAction SilentlyContinue
Remove-Item (Split-Path $Vhd) -Force -ErrorAction SilentlyContinue
'Dev Drive removido'
