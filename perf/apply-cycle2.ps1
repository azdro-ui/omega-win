# Omega-Win perf cycle 2 (admin): startup trimming approved by the user on 2026-11-27. Undo: revert-cycle2.ps1.
#  1. Adobe Creative Cloud + CCXProcess out of autostart (HKLM Run values backed up), AdobeGCInvokerLogon task disabled.
#  2. Radmin VPN: service RvControlSvc Automatic -> Manual (it holds the system timer at 1 ms), GUI out of autostart,
#     Start-menu shortcut "Radmin VPN (ligar)" starts the service (UAC) and opens the app.
#  3. Flixmate uninstalled with its own MSI (msiexec /x, quiet).
$bak = Join-Path $PSScriptRoot 'backup'; New-Item -ItemType Directory -Force $bak | Out-Null
$log = Join-Path $PSScriptRoot 'results\apply-cycle2.txt'
& {
  $run = 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run'
  $state = [ordered]@{}
  foreach ($n in 'Adobe CCXProcess', 'Adobe Creative Cloud', 'RadminVPN') {
    $v = (Get-ItemProperty $run -Name $n -ErrorAction SilentlyContinue).$n
    if ($v) { $state["run:$n"] = $v; Remove-ItemProperty $run -Name $n; "autostart removido: $n" } else { "autostart já ausente: $n" }
  }
  $t = Get-ScheduledTask -TaskName 'AdobeGCInvokerLogon' -ErrorAction SilentlyContinue
  if ($t) { $state['task:AdobeGCInvokerLogon'] = "$($t.State)"; Disable-ScheduledTask -InputObject $t | Out-Null; "tarefa desativada: AdobeGCInvokerLogon" }
  $svc = Get-CimInstance Win32_Service -Filter "Name='RvControlSvc'"
  if ($svc) { $state['svc:RvControlSvc'] = $svc.StartMode; Set-Service RvControlSvc -StartupType Manual; Stop-Service RvControlSvc -Force -ErrorAction SilentlyContinue; "Radmin: serviço $($svc.StartMode) -> Manual, parado" }
  # shortcut for all users' Start menu: start the service elevated, then the GUI
  $lnk = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Radmin VPN (ligar).lnk"
  $sh = New-Object -ComObject WScript.Shell; $s = $sh.CreateShortcut($lnk)
  $s.TargetPath = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
  $s.Arguments = '-NoProfile -WindowStyle Hidden -Command "Start-Process sc.exe -ArgumentList ''start RvControlSvc'' -Verb RunAs -WindowStyle Hidden -Wait; Start-Process ''C:\Program Files (x86)\Radmin VPN\RvRvpnGui.exe''"'
  $s.IconLocation = 'C:\Program Files (x86)\Radmin VPN\RvRvpnGui.exe,0'; $s.Description = 'Liga o serviço do Radmin VPN e abre o app'; $s.Save()
  $state['shortcut'] = $lnk; "atalho criado: $lnk"
  if (-not (Test-Path "$bak\cycle2.json")) { $state | ConvertTo-Json | Set-Content -Encoding utf8 "$bak\cycle2.json" }
  # Flixmate (PUP) — official MSI uninstall
  $fx = Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue | Where-Object DisplayName -eq 'Flixmate' | Select-Object -First 1
  if ($fx -and $fx.UninstallString -match '\{[0-9A-F-]+\}') {
    $p = Start-Process msiexec.exe -ArgumentList "/x $($matches[0]) /qn /norestart" -Wait -PassThru; "Flixmate: msiexec terminou com código $($p.ExitCode)"
  } else { "Flixmate: desinstalador não encontrado" }
  "serviços Flixmate restantes: " + ((Get-Service *flixmate* -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', ')
} *>&1 | Out-File -Encoding utf8 $log
