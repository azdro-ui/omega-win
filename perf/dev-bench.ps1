# Developer-style file workload on a given folder: 6,000 small files in 300 nested folders (like node_modules / a repo):
# create, read back, enumerate recursively, delete. 3 rounds, median per phase. Run on NTFS vs Dev Drive to compare.
param([Parameter(Mandatory)][string]$Root, [int]$Rounds = 3)
$dir = Join-Path $Root 'omega-bench'
function Ms([scriptblock]$b) { $sw = [Diagnostics.Stopwatch]::StartNew(); & $b | Out-Null; $sw.Elapsed.TotalMilliseconds }
$res = @{ create = @(); read = @(); list = @(); delete = @() }
$buf = [byte[]]::new(2048); (New-Object Random 7).NextBytes($buf)
for ($r = 0; $r -lt $Rounds; $r++) {
  if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
  $res.create += Ms { for ($d = 0; $d -lt 300; $d++) { $p = [IO.Directory]::CreateDirectory("$dir\pkg$d\lib").FullName; for ($i = 0; $i -lt 20; $i++) { [IO.File]::WriteAllBytes("$p\m$i.js", $buf) } } }
  $res.read += Ms { foreach ($f in [IO.Directory]::EnumerateFiles($dir, '*', 'AllDirectories')) { [void][IO.File]::ReadAllBytes($f) } }
  $res.list += Ms { for ($k = 0; $k -lt 3; $k++) { [void]@([IO.Directory]::GetFiles($dir, '*.js', 'AllDirectories')).Count } }
  $res.delete += Ms { [IO.Directory]::Delete($dir, $true) }
}
$med = { param($a) ($a | Sort-Object)[[int][math]::Floor($a.Count / 2)] }
$fs = (Get-Volume -DriveLetter $Root.Substring(0, 1)).FileSystem
$t = 0; foreach ($k in 'create', 'read', 'list', 'delete') { $m = & $med $res[$k]; $t += $m; '{0,-7} {1,7:N0} ms' -f $k, $m }
'{0,-7} {1,7:N0} ms  ({2} em {3})' -f 'total', $t, $fs, $Root
