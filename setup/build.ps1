# Builds omega-setup.exe: one file with every component inside (it embeds the built dock, RAM engine, GPU layer, panels
# and install scripts, so build those first: dock\build.ps1, ram\core\build.ps1, gpu\core\build.ps1).
# Output outside the repo for cargo (the space in '05. Coding' trips GNU tools); the installer goes to setup\bin.
$ErrorActionPreference = 'Stop'
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.omega\build\setup"
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Push-Location $PSScriptRoot
# through cmd: Windows PowerShell 5.1 turns a compiler warning on stderr into a terminating error
try {
  cmd /c "cargo test --release --quiet 2>&1"; if ($LASTEXITCODE) { throw 'tests failed' }
  cmd /c "cargo build --release --quiet 2>&1"; if ($LASTEXITCODE) { throw 'build failed' }
} finally { Pop-Location }
$bin = Join-Path $PSScriptRoot 'bin'; New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$env:CARGO_TARGET_DIR\release\omega-setup.exe" $bin -Force
Get-Item (Join-Path $bin 'omega-setup.exe')
