# A/B: current plan (Ultimate) vs Balanced, interleaved twice; always restores the original plan at the end.
$orig = (powercfg /getactivescheme) -replace '.*:\s*([0-9a-f-]{36}).*', '$1'
$balanced = '381b4222-f694-41f0-9685-ff5bb260df2e'
$m = Join-Path $PSScriptRoot 'measure.ps1'
try {
  foreach ($round in 1, 2) {
    foreach ($p in @(@($orig, 'ultimate'), @($balanced, 'balanced'))) {
      powercfg /setactive $p[0]; Start-Sleep 5
      & $m -Label ("ab-{0}-{1}" -f $p[1], $round) -Quick | Select-String 'procCreateMs|fs1500Ms|wakeP|cpuSingleMs|cpuMultiMs|memCopyGBs|memLatencyNs|touch1GiBMs' | ForEach-Object { "{0,-9} r{1} {2}" -f $p[1], $round, $_.Line }
    }
  }
} finally { powercfg /setactive $orig; "plano restaurado: $orig" }
