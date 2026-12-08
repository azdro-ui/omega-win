# Builds the Rust engine (GNU toolchain from rustup, no Visual Studio) into ram\core\bin\omega-ram.exe and runs its self-test.
# Output outside the repo: the space in '05. Coding' trips GNU tools. The C# build (ram\engine\build.ps1 -> ram\bin) stays as is.
$ErrorActionPreference = 'Stop'
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.omega\build\ram"
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Push-Location $PSScriptRoot
# via cmd: PowerShell 5.1 turns cargo's stderr warnings into errors
try { cmd /c 'cargo build --release --quiet 2>&1'; if ($LASTEXITCODE) { throw 'build failed' } } finally { Pop-Location }
$bin = Join-Path $PSScriptRoot 'bin'; New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$env:CARGO_TARGET_DIR\release\omega-ram.exe" $bin -Force
Copy-Item (Join-Path $PSScriptRoot '..\dashboard.html'), (Join-Path $PSScriptRoot '..\settings.html') $bin -Force
& (Join-Path $bin 'omega-ram.exe') --selftest | Out-Host
