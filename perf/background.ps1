# Omega-Win perf: what lives in the background (read-only). Groups processes by product, private memory + CPU time.
$ErrorActionPreference = 'SilentlyContinue'
$groups = [ordered]@{
  'Adobe (fundo)' = 'CCXProcess|Creative Cloud|CoreSync|AdobeIPCBroker|Adobe Desktop Service|AdobeNotificationClient|AdobeGCClient|AdobeUpdateService|armsvc|CCLibrary|Adobe Crash|AGSService|AGMService|node$|AcrobatNotificationClient|AdobeCollabSync'
  'Riot / Vanguard' = 'Riot|vgtray|vgc|VALORANT'
  'Discord' = '^Discord'
  'Opera GX' = '^opera|browser_assistant'
  'Edge / WebView2' = '^msedge$|msedgewebview2'
  'OneDrive / Google Drive' = 'OneDrive|GoogleDrive|FileCoAuth'
  'VPNs' = 'Rv|Radmin|ovpn|OpenVPN'
  'NVIDIA' = '^NV|nvcontainer|nvsphelper'
  'Jogos (launchers/serviços)' = 'EpicGames|EADesktop|EABackground|Steam|GameInput|GamingServices|XboxService|Overwolf|Roblox'
  'Flixmate' = 'flixmate'
  'Claude / ChatGPT' = '^claude|cowork|Codex|ChatGPT'
  'Omega (widgets)' = 'zebar|omega-battery|windhawk'
  'Windows Search/Defender' = 'SearchIndexer|SearchHost|MsMpEng|NisSrv|MpDefenderCoreService|SecurityHealth'
}
$procs = Get-Process | Where-Object { $_.ProcessName -ne 'Adobe Premiere Pro' }
$rows = foreach ($g in $groups.Keys) {
  $m = $procs | Where-Object { $_.ProcessName -match $groups[$g] }
  if ($m) { [pscustomobject]@{ grupo = $g; processos = @($m).Count; privadoMB = [int](($m | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB); wsMB = [int](($m | Measure-Object WorkingSet64 -Sum).Sum / 1MB); cpuSegDesdeBoot = [int](($m | Measure-Object CPU -Sum).Sum); nomes = (($m.ProcessName | Sort-Object -Unique) -join ',') } }
}
$rows | Sort-Object privadoMB -Descending | Format-Table -AutoSize -Wrap
"Impressoras: " + ((Get-Printer | ForEach-Object Name) -join ' | ')
$c = Get-Partition -DriveLetter C | Get-Disk; "Disco do C: {0} ({1}, {2})" -f $c.FriendlyName, $c.BusType, (Get-PhysicalDisk | Where-Object FriendlyName -eq $c.FriendlyName).MediaType
foreach ($l in 'D', 'E', 'F', 'G') { $p = Get-Partition -DriveLetter $l; if ($p) { $d = $p | Get-Disk; $v = Get-Volume -DriveLetter $l; "Disco do {0}: {1} | {2:N0}/{3:N0} GB livres" -f $l, $d.FriendlyName, ($v.SizeRemaining / 1GB), ($v.Size / 1GB) } }
$v = Get-Volume -DriveLetter C; "C: {0:N0}/{1:N0} GB livres" -f ($v.SizeRemaining / 1GB), ($v.Size / 1GB)
