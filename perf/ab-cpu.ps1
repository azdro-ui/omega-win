# Focused A/B on CPU only: 7 interleaved rounds per plan; restores the original plan.
. (Join-Path $PSScriptRoot 'bench-lib.ps1')
$orig = (powercfg /getactivescheme) -replace '.*:\s*([0-9a-f-]{36}).*', '$1'
$plans = @{ ultimate = $orig; balanced = '381b4222-f694-41f0-9685-ff5bb260df2e' }
$res = @{ ultimate = @{ s = @(); m = @(); w = @() }; balanced = @{ s = @(); m = @(); w = @() } }
try {
  for ($i = 0; $i -lt 7; $i++) {
    foreach ($k in 'ultimate', 'balanced') {
      powercfg /setactive $plans[$k]; Start-Sleep 3
      $res[$k].s += [Bench]::SingleMs(); $res[$k].m += [Bench]::MultiMs(); $res[$k].w += ([Bench]::WakeLatencyUs(1500))[1]
    }
  }
} finally { powercfg /setactive $orig }
foreach ($k in 'ultimate', 'balanced') {
  $f = { param($a) $s = $a | Sort-Object; '{0,6:N0} (min {1:N0} max {2:N0})' -f $s[3], $s[0], $s[6] }
  "{0,-9} single {1} | multi {2} | wake p99 µs {3}" -f $k, (& $f $res[$k].s), (& $f $res[$k].m), (& $f $res[$k].w)
}
"plano restaurado: $orig"
