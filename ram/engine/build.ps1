# Builds omega-ram.exe with the C# compiler bundled in Windows (.NET Framework 4.x) and runs its self-test.
$ErrorActionPreference = 'Stop'
# winexe: a console exe started by the Task Scheduler opens a window; closing it killed the agent (0xC000013A).
# Without a console its output only reaches a pipe, hence the '| Out-Host' wherever it is run.
$fw = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$bin = Join-Path $PSScriptRoot '..\bin'; New-Item -ItemType Directory -Force $bin | Out-Null
$out = Join-Path $bin 'omega-ram.exe'
& "$fw\csc.exe" /nologo /optimize+ /platform:x64 /target:winexe "/out:$out" /r:System.Core.dll /r:System.Management.dll /r:System.Web.Extensions.dll (Join-Path $PSScriptRoot 'OmegaRam.cs') (Join-Path $PSScriptRoot 'Perito.cs') (Join-Path $PSScriptRoot 'Brain.cs') (Join-Path $PSScriptRoot 'Rehydrate.cs') (Join-Path $PSScriptRoot 'Console.cs') (Join-Path $PSScriptRoot 'Senpai.cs') (Join-Path $PSScriptRoot 'Store.cs')
if ($LASTEXITCODE -ne 0) { throw 'build failed' }
Copy-Item (Join-Path $PSScriptRoot '..\dashboard.html') $bin -Force -ErrorAction SilentlyContinue
& $out --selftest | Out-Host
