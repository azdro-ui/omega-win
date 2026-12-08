# Installs the Modo Console (P5) admin side — run elevated (one UAC). The freezing itself lives in omega-ram (ram\engine\Console.cs).
#  - console-services.ps1 -> C:\Program Files\Omega-Win\console (admin-only: it runs as SYSTEM)
#  - tasks "Omega-Win Console ON/OFF" run as SYSTEM (no window flashes over the game) and may be started by this user
#    without UAC (read + execute granted in the task's security descriptor)
#  - emergency exit: "Sair do Modo Console" in the Start menu (Ctrl+Alt+Shift+End, handled by Explorer) and on the desktop
# Undo: install-console.ps1 -Uninstall
param([switch]$Uninstall, [string]$User = "$env:USERDOMAIN\$env:USERNAME")
$ErrorActionPreference = 'Stop'
$dst = 'C:\Program Files\Omega-Win\console'
$startLnk = 'C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Sair do Modo Console.lnk'   # all-users Start menu: not virtualized
$userDir = (Get-CimInstance Win32_UserProfile | Where-Object { $_.SID -eq (New-Object Security.Principal.NTAccount $User).Translate([Security.Principal.SecurityIdentifier]).Value }).LocalPath
$desk = (Get-ItemProperty "Registry::HKEY_USERS\$((New-Object Security.Principal.NTAccount $User).Translate([Security.Principal.SecurityIdentifier]).Value)\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders").Desktop -replace '%USERPROFILE%', $userDir
$deskLnk = Join-Path $desk 'Sair do Modo Console.lnk'

if ($Uninstall) {
    & (Join-Path $dst 'console-services.ps1') -Mode off
    'Omega-Win Console ON', 'Omega-Win Console OFF' | ForEach-Object { Unregister-ScheduledTask -TaskName $_ -Confirm:$false -ErrorAction SilentlyContinue }
    Remove-Item $dst, $startLnk, $deskLnk -Recurse -Force -ErrorAction SilentlyContinue
    'Modo Console: parte administrativa removida (a P5 do motor desliga com: omega-ram.exe --policy p5 off)'; return
}

New-Item -ItemType Directory -Force $dst | Out-Null
Copy-Item (Join-Path $PSScriptRoot 'console\console-services.ps1') $dst -Force
$sid = (New-Object Security.Principal.NTAccount $User).Translate([Security.Principal.SecurityIdentifier]).Value
foreach ($mode in 'on', 'off') {
    $name = 'Omega-Win Console ' + $mode.ToUpper()
    $xml = @"
<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Omega-Win Modo Console: services $mode (started by omega-ram)</Description><SecurityDescriptor>D:(A;;FA;;;BA)(A;;FA;;;SY)(A;;GRGX;;;$sid)</SecurityDescriptor></RegistrationInfo>
  <Principals><Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings><MultipleInstancesPolicy>Queue</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowStartOnDemand>true</AllowStartOnDemand><ExecutionTimeLimit>PT5M</ExecutionTimeLimit><Enabled>true</Enabled></Settings>
  <Actions Context="Author"><Exec><Command>powershell.exe</Command><Arguments>-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$dst\console-services.ps1" -Mode $mode</Arguments></Exec></Actions>
</Task>
"@
    Register-ScheduledTask -TaskName $name -Xml $xml -Force | Out-Null
}

$exe = Join-Path $userDir '.omega\ram\bin\omega-ram.exe'
$sh = New-Object -ComObject WScript.Shell
foreach ($l in @(@($startLnk, 'Ctrl+Alt+Shift+End'), @($deskLnk, ''))) {
    $s = $sh.CreateShortcut($l[0]); $s.TargetPath = $exe; $s.Arguments = '--thaw'; $s.WorkingDirectory = Split-Path $exe
    $s.Description = 'Descongela tudo o que o Modo Console pausou e religa os servicos'; $s.IconLocation = "$env:SystemRoot\System32\imageres.dll,101"
    if ($l[1]) { $s.Hotkey = $l[1] }   # one shortcut only: two with the same hotkey cancel each other
    $s.Save()
}
'Modo Console instalado: tarefas ' + ((Get-ScheduledTask 'Omega-Win Console*' | ForEach-Object TaskName) -join ', ') + ' | atalhos: ' + (Test-Path $startLnk) + '/' + (Test-Path $deskLnk)
