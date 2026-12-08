# Builds omega-gpu.exe with the C# compiler bundled in Windows (.NET Framework 4.x). No SDK needed.
$ErrorActionPreference = 'Stop'
$fw = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$out = Join-Path $PSScriptRoot '..\bin\omega-gpu.exe'
New-Item -ItemType Directory -Force (Split-Path $out) | Out-Null
# winexe: a console exe started by the Task Scheduler opens a window; closing it killed the agent (0xC000013A).
# Without a console its output only reaches a pipe, hence the '| Out-Host' wherever it is run.
& "$fw\csc.exe" /nologo /optimize+ /platform:x64 /target:winexe "/out:$out" /r:System.Core.dll (Join-Path $PSScriptRoot 'OmegaGpu.cs')
if ($LASTEXITCODE -ne 0) { throw 'build failed' }
& $out --selftest | Out-Host
