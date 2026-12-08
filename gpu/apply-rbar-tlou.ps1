# Admin, approved 2026-11-27: install the current GPU layer build, then turn Resizable BAR on for The Last of Us Part I
# (journaled experiment; undo with: "C:\Program Files\Omega-Win\omega-gpu.exe" --exp rbar tlou-i.exe off, elevated).
& (Join-Path $PSScriptRoot 'install-gpu-layer.ps1')
$log = Join-Path $PSScriptRoot 'results\apply-rbar-tlou.txt'
& "$env:ProgramFiles\Omega-Win\omega-gpu.exe" --exp rbar tlou-i.exe on *>&1 | Out-File -Encoding utf8 $log
