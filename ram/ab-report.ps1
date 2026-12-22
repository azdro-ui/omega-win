# A/B between game sessions (read-only). Every session the stutter detective records (%USERPROFILE%\.omega\ram\stutter-*.txt)
# carries its stutters, minutes and, since the Rust engine of 2026-12-04, the average FPS, 1% and 0.1% lows and the policies that
# were on. This groups sessions per game and per policy set, so turning a policy on/off between matches is the experiment:
#   .\ab-report.ps1                 every game
#   .\ab-report.ps1 -Game VALORANT  one game (part of the name)
#   .\ab-report.ps1 -Antigas       also the sessions from before 2026-12-22, whose counts are WRONG: they include frames with the
#                                  game out of focus (Valorant's background cap read as stutters)
# Sessions under 5 minutes are left out (a quick look is not a match).
param([string]$Game = '', [int]$MinMinutes = 5, [switch]$Antigas)
$dir = Join-Path $env:USERPROFILE '.omega\ram'
$num = { param($s) [double]::Parse(($s -replace ',', ''), [Globalization.CultureInfo]::InvariantCulture) }
$old = 0
$rows = foreach ($f in Get-ChildItem $dir -Filter 'stutter-*.txt') {
    $l = Get-Content $f.FullName -Encoding UTF8 -TotalCount 4
    if ($l.Count -lt 2) { continue }
    $g = ($l[0] -split ':')[0]
    if ($Game -and $g -notlike "*$Game*") { continue }
    $mins = if ($l[0] -match 'em ([\d,]+) min') { & $num $Matches[1] } elseif ($l[1] -match 'em ([\d,]+) min de jogo') { & $num $Matches[1] } else { 0 }
    if ($mins -lt $MinMinutes) { continue }
    if ($l[3] -notmatch '^medidor: ') { $old++; if (-not $Antigas) { continue } }
    $count = if ($l[0] -match ': ([\d,]+) travada') { & $num $Matches[1] } else { 0 }
    $fps = $null; $low1 = $null; $low01 = $null
    if ($l[1] -match '([\d,]+) FPS médio, 1% low ([\d,]+), 0\.1% low ([\d,]+)') { $fps = & $num $Matches[1]; $low1 = & $num $Matches[2]; $low01 = & $num $Matches[3] }
    $pol = if ($l.Count -ge 3 -and $l[2] -match '^políticas: (.*)$') { $Matches[1] } else { '(antes do registro)' }
    $top = if ($l[1] -match 'mais comum: ([^(]+)\(') { $Matches[1].Trim() } else { '-' }
    [pscustomobject]@{ Jogo = $g; Politicas = $pol; Min = $mins; Travadas = $count; Fps = $fps; Low1 = $low1; Low01 = $low01; Top = $top; Quando = $f.LastWriteTime }
}
if ($old) { if ($Antigas) { "atenção: $old sessões são do medidor antigo, que contava travadas com o jogo fora de foco; não compare com as novas" } else { "$old sessões do medidor antigo ficaram de fora (contavam travadas com o jogo fora de foco); -Antigas mostra" } }
if (-not $rows) { "nenhuma sessão de $MinMinutes+ min encontrada em $dir"; return }
$w = { param($set, $field) $x = @($set | Where-Object { $null -ne $_.$field }); if ($x.Count -eq 0) { '-' } else { '{0:N0}' -f (($x | ForEach-Object { $_.$field * $_.Min } | Measure-Object -Sum).Sum / ($x | Measure-Object Min -Sum).Sum) } }
foreach ($gg in $rows | Group-Object Jogo | Sort-Object Name) {
    "`n== $($gg.Name)"
    $gg.Group | Group-Object Politicas | ForEach-Object {
        $m = ($_.Group | Measure-Object Min -Sum).Sum; $t = ($_.Group | Measure-Object Travadas -Sum).Sum
        [pscustomobject]@{ 'Políticas' = $_.Name; 'Sessões' = $_.Count; 'Minutos' = [int]$m; 'Travadas/h' = '{0:N1}' -f ($t / $m * 60)
            'FPS médio' = & $w $_.Group 'Fps'; '1% low' = & $w $_.Group 'Low1'; '0.1% low' = & $w $_.Group 'Low01'
            'Causa mais comum' = ($_.Group | Group-Object Top | Sort-Object Count -Descending | Select-Object -First 1).Name }
    } | Format-Table -AutoSize | Out-String -Width 220
}
'FPS e lows: média ponderada pelos minutos, só sessões gravadas pelo motor em Rust (04/12/2026 em diante). Mesma partida, mesmo mapa e mesmas configurações gráficas dão a comparação mais justa.'
