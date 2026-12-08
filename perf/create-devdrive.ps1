# Creates a Dev Drive (admin): 60 GB dynamic VHDX on D:, ReFS formatted as Dev Drive, trusted (Defender performance mode:
# files are still scanned, asynchronously), letter X:, mounted at every boot by a SYSTEM startup task.
# The VHDX itself is admin/SYSTEM-only (users can't swap the image SYSTEM mounts); the user writes inside X: normally.
# Undo: revert-devdrive.ps1
param([string]$Letter = 'X', [string]$Vhd = 'D:\DevDrive\DevDrive.vhdx', [int]$SizeGB = 60)
$ErrorActionPreference = 'Stop'
$log = Join-Path $PSScriptRoot 'results\create-devdrive.txt'
& {
  if (Test-Path $Vhd) { throw "já existe: $Vhd" }
  if (Test-Path "${Letter}:\") { throw "letra $Letter em uso" }
  New-Item -ItemType Directory -Force (Split-Path $Vhd) | Out-Null
  $dp = Join-Path $env:TEMP 'omega-devdrive.txt'
  "create vdisk file=`"$Vhd`" maximum=$($SizeGB * 1024) type=expandable`nselect vdisk file=`"$Vhd`"`nattach vdisk`nconvert gpt`ncreate partition primary`nassign letter=$Letter" | Set-Content -Encoding ascii $dp
  diskpart /s $dp | Out-String
  Remove-Item $dp
  Format-Volume -DriveLetter $Letter -DevDrive -FileSystem ReFS -NewFileSystemLabel 'Dev Drive' -Confirm:$false -Force | Format-List DriveLetter, FileSystem, FileSystemLabel, Size | Out-String
  fsutil devdrv trust "${Letter}:" | Out-String
  fsutil devdrv query "${Letter}:" | Out-String
  # the image: only Administrators/SYSTEM may write it; users can read (the drive's contents stay fully the user's)
  icacls (Split-Path $Vhd) /inheritance:r /grant:r "*S-1-5-32-544:(OI)(CI)F" "*S-1-5-18:(OI)(CI)F" "*S-1-5-32-545:(OI)(CI)RX" | Out-String
  # the volume root: full control for the signed-in user
  icacls "${Letter}:\" /grant "${env:USERDOMAIN}\${env:USERNAME}:(OI)(CI)F" | Out-String
  $act = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -WindowStyle Hidden -Command `"Mount-DiskImage -ImagePath '$Vhd' -ErrorAction SilentlyContinue`""
  Register-ScheduledTask -TaskName 'Omega-Win Dev Drive' -Action $act -Trigger (New-ScheduledTaskTrigger -AtStartup) -Principal (New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest) -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 5)) -Force | Out-Null
  "tarefa de montagem no boot: " + (Get-ScheduledTask -TaskName 'Omega-Win Dev Drive').State
  Get-Volume -DriveLetter $Letter | Format-List DriveLetter, FileSystem, FileSystemLabel, SizeRemaining, Size | Out-String
} *>&1 | Out-File -Encoding utf8 $log
