# Compiles omega-battery.exe with the C# compiler bundled in Windows (.NET Framework 4.x). No SDK needed.
$ErrorActionPreference = 'Stop'
$out = Join-Path $PSScriptRoot '..\zebar\omega\omega-battery.exe'
New-Item -ItemType Directory -Force (Split-Path $out) | Out-Null
$fw = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
$wm = "$env:WINDIR\System32\WinMetadata"
# WinRT (album art via Windows' media session manager) through the .NET Framework interop facades — all ship with Windows.
& "$fw\csc.exe" /nologo /optimize+ /platform:x64 /target:exe "/out:$out" `
  /r:System.Drawing.dll /r:System.Windows.Forms.dll /r:Microsoft.VisualBasic.dll "/r:$fw\System.Runtime.dll" "/r:$fw\System.Runtime.InteropServices.WindowsRuntime.dll" `
  "/r:$wm\Windows.Foundation.winmd" "/r:$wm\Windows.Media.winmd" "/r:$wm\Windows.Storage.winmd" "/r:$wm\Windows.UI.winmd" "/r:$wm\Windows.Data.winmd" `
  (Join-Path $PSScriptRoot 'OmegaBattery.cs') (Join-Path $PSScriptRoot 'Dock.cs')
if ($LASTEXITCODE) { throw "csc failed" }
& $out --selftest
if ($LASTEXITCODE) { throw "selftest failed" }
