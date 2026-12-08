# Experiment (elevated): capture one run with the Omega widgets/agent and NVIDIA's background containers stopped,
# then ALWAYS restore them (finally). Nothing is uninstalled or reconfigured.
$root = $PSScriptRoot
$log = Join-Path $root 'results\exp-isolate-log.txt'
$svcs = 'NvContainerLocalSystem', 'NVDisplay.ContainerLocalSystem'
$was = @{}
& {
  try {
    schtasks /Change /TN 'Omega-Win Zebar' /DISABLE | Out-Null                 # its 2-min keep-alive would restart Zebar
    Get-Process zebar, omega-battery -ErrorAction SilentlyContinue | Stop-Process -Force
    foreach ($s in $svcs) { $x = Get-Service $s -ErrorAction SilentlyContinue; if ($x) { $was[$s] = $x.Status; Stop-Service $s -Force -ErrorAction SilentlyContinue } }
    "parados: zebar, omega-battery, " + ($svcs -join ', ') + " | " + (Get-Date -Format HH:mm:ss)
    & (Join-Path $root 'capture.ps1') -Exe tlou-i.exe -Label exp-isolado -Seconds 90 -TimeoutMin 40 -MinUtil 50
  } finally {
    foreach ($s in $svcs) { if ($was[$s] -eq 'Running') { Start-Service $s -ErrorAction SilentlyContinue } }
    schtasks /Change /TN 'Omega-Win Zebar' /ENABLE | Out-Null
    schtasks /Run /TN 'Omega-Win Zebar' | Out-Null
    "restaurado: " + (($svcs | ForEach-Object { "$_=" + (Get-Service $_).Status }) -join ', ') + " | Zebar reiniciado | " + (Get-Date -Format HH:mm:ss)
  }
} *>&1 | Out-File -Encoding utf8 $log
