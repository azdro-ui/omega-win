# Omega-Win perf: read-only inventory of hardware and system configuration (no admin needed, changes nothing).
$ErrorActionPreference = 'SilentlyContinue'
function H($t) { "`n== $t ==" }

H 'Sistema'
$os = Get-CimInstance Win32_OperatingSystem; $cs = Get-CimInstance Win32_ComputerSystem
$ver = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
"{0} {1} build {2}.{3}  | uptime {4:N1} h" -f $os.Caption, $ver.DisplayVersion, $ver.CurrentBuild, $ver.UBR, ((Get-Date) - $os.LastBootUpTime).TotalHours
"Placa: {0} {1}" -f $cs.Manufacturer, $cs.Model
$bios = Get-CimInstance Win32_BIOS; "BIOS: {0} ({1:yyyy-MM-dd})" -f $bios.SMBIOSBIOSVersion, $bios.ReleaseDate

H 'CPU'
Get-CimInstance Win32_Processor | ForEach-Object { "{0} | {1} núcleos / {2} threads | base {3} MHz | L2 {4} KB L3 {5} KB" -f $_.Name.Trim(), $_.NumberOfCores, $_.NumberOfLogicalProcessors, $_.MaxClockSpeed, $_.L2CacheSize, $_.L3CacheSize }

H 'Memória'
"Total {0:N1} GB" -f ($cs.TotalPhysicalMemory / 1GB)
Get-CimInstance Win32_PhysicalMemory | ForEach-Object { "  pente {0} {1:N0} GB @ {2} MT/s (configurado {3}) {4}" -f $_.DeviceLocator, ($_.Capacity / 1GB), $_.Speed, $_.ConfiguredClockSpeed, $_.PartNumber.Trim() }
$pf = Get-CimInstance Win32_PageFileUsage; $pf | ForEach-Object { "  pagefile {0}: alocado {1} MB, uso atual {2} MB, pico {3} MB" -f $_.Name, $_.AllocatedBaseSize, $_.CurrentUsage, $_.PeakUsage }
"  pagefile automático: {0}" -f $cs.AutomaticManagedPagefile
$mm = Get-MMAgent; "  MMAgent: compressão={0} prefetch app={1} pageCombining={2}" -f $mm.MemoryCompression, $mm.ApplicationPreLaunch, $mm.PageCombining

H 'GPU'
Get-CimInstance Win32_VideoController | ForEach-Object { "{0} | driver {1} ({2:yyyy-MM-dd}) | {3}x{4} @ {5} Hz" -f $_.Name, $_.DriverVersion, $_.DriverDate, $_.CurrentHorizontalResolution, $_.CurrentVerticalResolution, $_.CurrentRefreshRate }
$hags = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers').HwSchMode; "HAGS (HwSchMode): $hags  (2=ligado, 1=desligado, vazio=padrão)"
$gp = Get-ItemProperty 'HKCU:\Software\Microsoft\DirectX\UserGpuPreferences'; "Otimizações para jogos em janela: $($gp.DirectXUserGlobalSettings)"

H 'Discos'
Get-PhysicalDisk | ForEach-Object { "{0} | {1} {2} | {3:N0} GB | saúde {4}" -f $_.FriendlyName, $_.MediaType, $_.BusType, ($_.Size / 1GB), $_.HealthStatus }
Get-Volume | Where-Object DriveLetter | ForEach-Object { "  {0}: {1} {2:N0}/{3:N0} GB livres ({4:N0}%)" -f $_.DriveLetter, $_.FileSystem, ($_.SizeRemaining / 1GB), ($_.Size / 1GB), ($_.SizeRemaining / [math]::Max(1, $_.Size) * 100) }
"TRIM desativado? " + ((fsutil behavior query DisableDeleteNotify) -join ' ')

H 'Energia'
powercfg /getactivescheme
$sub = '54533251-82be-4824-96c1-47b60b740d00'
foreach ($s in @(@('893dee8e-2bef-41e0-89c6-b55d0929964c','Estado mín. processador'), @('bc5038f7-23e0-4960-96da-33abaf5935ec','Estado máx. processador'), @('0cc5b647-c1df-4637-891a-dec35c318583','Core parking mín. núcleos'), @('be337238-0d82-4146-a960-4f3749d470c7','Boost mode'))) {
  $q = powercfg /query SCHEME_CURRENT $sub $s[0] 2>$null | Select-String 'Current AC Power Setting Index|Índice de Configuração de Energia CA Atual'
  "  {0}: {1}" -f $s[1], (($q -replace '.*:\s*', '') -join ' ')
}
"Inicialização rápida (HiberbootEnabled): " + (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power').HiberbootEnabled
"Hibernação: " + ((powercfg /a 2>$null | Select-String -SimpleMatch 'Hibern') -join ' | ')

H 'Segurança (só leitura, nada será desativado)'
$mp = Get-MpComputerStatus; "Defender: tempo real={0} | assinaturas {1:yyyy-MM-dd}" -f $mp.RealTimeProtectionEnabled, $mp.AntivirusSignatureLastUpdated
$pref = Get-MpPreference; "Exclusões de pasta: {0} | de processo: {1}" -f (@($pref.ExclusionPath).Count), (@($pref.ExclusionProcess).Count)
"VBS/HVCI: " + ((Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -ClassName Win32_DeviceGuard).SecurityServicesRunning -join ',') + " (1=Credential Guard, 2=HVCI)"
"VBS status: " + (Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -ClassName Win32_DeviceGuard).VirtualizationBasedSecurityStatus + " (0=off,1=configurado,2=rodando)"

H 'Inicialização com o Windows'
foreach ($k in 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run', 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run', 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run') {
  $p = Get-ItemProperty $k; if ($p) { $p.PSObject.Properties | Where-Object { $_.Name -notmatch '^PS' } | ForEach-Object { "  [{0}] {1} = {2}" -f ($k -replace '.*\\(HK..).*\\', '$1 '), $_.Name, ($_.Value.ToString().Substring(0, [math]::Min(110, $_.Value.ToString().Length))) } }
}
$approved = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
"  (desativados pelo usuário no Gerenciador: " + (@($approved.PSObject.Properties | Where-Object { $_.Value -is [byte[]] -and $_.Value[0] -eq 3 } | ForEach-Object Name) -join ', ') + ")"
Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Startup", "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Startup" | ForEach-Object { "  [pasta Inicializar] $($_.Name)" }
"Tarefas agendadas no logon/boot (não-Microsoft):"
Get-ScheduledTask | Where-Object { $_.State -ne 'Disabled' -and $_.TaskPath -notlike '\Microsoft\*' -and ($_.Triggers | Where-Object { $_.CimClass.CimClassName -match 'Logon|Boot' }) } | ForEach-Object { "  {0}{1}" -f $_.TaskPath, $_.TaskName }

H 'Serviços'
$svc = Get-CimInstance Win32_Service
"Rodando: {0} | automáticos: {1}" -f @($svc | Where-Object State -eq 'Running').Count, @($svc | Where-Object StartMode -eq 'Auto').Count
"Não-Microsoft rodando:"
$svc | Where-Object { $_.State -eq 'Running' -and $_.PathName -and $_.PathName -notmatch '\\Windows\\(system32|SysWOW64)\\(svchost|lsass|services)' -and $_.PathName -notmatch 'Windows Defender|\\Microsoft\\' } | ForEach-Object { "  {0} ({1}) [{2}] {3}" -f $_.Name, $_.DisplayName, $_.StartMode, ($_.PathName.Substring(0, [math]::Min(90, $_.PathName.Length))) }

H 'Drivers com problema'
Get-PnpDevice -PresentOnly | Where-Object Status -ne 'OK' | ForEach-Object { "  {0} | {1} | {2}" -f $_.FriendlyName, $_.Class, $_.Status }

H 'Rede'
Get-NetAdapter | Where-Object Status -eq 'Up' | ForEach-Object { "{0} | {1} | {2}" -f $_.Name, $_.InterfaceDescription, $_.LinkSpeed }
