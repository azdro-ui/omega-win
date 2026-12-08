# Admin: boot-performance log state (re-enable if disabled: Windows default is enabled) + 30 s energy trace for timer requests.
$res = Join-Path $PSScriptRoot 'results'; $bak = Join-Path $PSScriptRoot 'backup'
$out = Join-Path $res 'admin-cycle3-diag.txt'
& {
  $log = 'Microsoft-Windows-Diagnostics-Performance/Operational'
  $before = (wevtutil gl $log) -join ' | '
  if (-not (Test-Path "$bak\diagperf-log.txt")) { $before | Set-Content "$bak\diagperf-log.txt" }
  "log antes: $before"
  if ($before -match 'enabled:\s*false') { wevtutil sl $log /e:true; "log reativado -> " + ((wevtutil gl $log | Select-String 'enabled') -join ' ') }
  "DPS: " + (Get-Service DPS).Status + " / " + (Get-CimInstance Win32_Service -Filter "Name='DPS'").StartMode
  $html = Join-Path $res 'energy-report-2.html'
  powercfg /energy /duration 30 /output $html | Out-Null
  $t = (Get-Content $html -Raw -Encoding utf8) -replace '<[^>]+>', ' ' -replace '&nbsp;', ' ' -replace '\s+', ' '
  "pedidos de timer:"
  [regex]::Matches($t, 'Período solicitado (\d+) .{0,80}?caminho do processo (\S+)') | ForEach-Object { "  {0} x100ns  {1}" -f $_.Groups[1].Value, $_.Groups[2].Value }
} *>&1 | Out-File -Encoding utf8 $out
