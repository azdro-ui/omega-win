param([string]$turbo, [string]$out, [string]$only = '', [string]$extra = '')
# Turbo stress scenarios: the test target (the newest build: it has the 3D scene and the GPU load) plus the Turbo under
# test in sim mode; each report goes to $out\<scenario>.txt. The panel's Turbo switch is turned on for the run and the
# user's settings.json is put back afterwards, whatever happens. The test target's saved learning is forgotten before
# each scenario, so every run learns from scratch.
$target = "$env:USERPROFILE\.omega\build\turbo\release\omega-turbo.exe"
$settings = "$env:USERPROFILE\.omega\settings.json"
$backup = "$env:TEMP\omega-settings-before-stress.json"
Copy-Item $settings $backup -Force
New-Item -ItemType Directory -Force $out | Out-Null
$scen = [ordered]@{
  's1-giro-30'      = @('--sim --fps 30', '--sim')
  's2-gpu-presa'    = @('--sim --fps 1000 --load 9000', '--sim')
  's3-andar-objeto' = @('--sim --walk --objects --fps 30', '--sim --walk --objects')
  's4-giro-60'      = @('--sim --fps 60', '--sim')
  's5-giro-144'     = @('--sim --fps 144', '--sim')
  's6-arrancos-60'  = @('--sim --fps 60', '--sim')   # flicks that stop short (OMEGA_SIM_FLICKS)
}
try {
  python "$PSScriptRoot\helpers.py" on
  foreach ($k in $scen.Keys) {
    if ($only -and $k -notlike "*$only*") { continue }
    $tg, $ps = $scen[$k]
    python "$PSScriptRoot\helpers.py" forget
    if ($k -like '*arrancos*') { $env:OMEGA_SIM_FLICKS = '1' } else { Remove-Item Env:OMEGA_SIM_FLICKS -ErrorAction SilentlyContinue }
    $g = Start-Process $target -ArgumentList "--testgame $tg --secs 24" -PassThru -WindowStyle Normal
    Start-Sleep -Milliseconds 1500
    $args2 = "--pass ""alvo de teste"" $ps --secs 20 --no-upscale $extra".Trim()
    $p = Start-Process $turbo -ArgumentList $args2 -PassThru -NoNewWindow -RedirectStandardOutput "$out\$k.txt" -RedirectStandardError "$out\$k.err"
    $p.WaitForExit(60000) | Out-Null; if (!$p.HasExited) { $p.Kill(); "$k TRAVOU (encerrado)" }
    $g.WaitForExit(30000) | Out-Null; if (!$g.HasExited) { $g.Kill() }
    "$k done"
  }
} finally { Remove-Item Env:OMEGA_SIM_FLICKS -ErrorAction SilentlyContinue; Copy-Item $backup $settings -Force; "settings restored" }
