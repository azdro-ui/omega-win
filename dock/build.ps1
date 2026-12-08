# Builds omega-dock.exe (Rust, GNU toolchain from rustup: no Visual Studio needed) and runs its tests.
$ErrorActionPreference = 'Stop'
# windows 0.58 is pinned on purpose: later versions link through raw-dylib, whose dlltool needs an assembler the GNU
# toolchain doesn't ship. Output outside the repo: the space in '05. Coding' also trips GNU tools.
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.omega\build\dock"
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Push-Location $PSScriptRoot
try {
  # through cmd: Windows PowerShell 5.1 turns a compiler warning on stderr into a terminating error under 'Stop'
  # (2026-12-07: a warning aborted the build halfway through an install)
  cmd /c "cargo test --release --quiet 2>&1"; if ($LASTEXITCODE) { throw 'tests failed' }
  cmd /c "cargo build --release --quiet 2>&1"; if ($LASTEXITCODE) { throw 'build failed' }
} finally { Pop-Location }
$bin = Join-Path $PSScriptRoot 'bin'; New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$env:CARGO_TARGET_DIR\release\omega-dock.exe" $bin -Force
# the Omega Turbo lives next to the dock, which starts it when a game comes to the front (built by turbo\build.ps1)
$turbo = Join-Path $PSScriptRoot '..\turbo\bin\omega-turbo.exe'
if (Test-Path $turbo) { Get-Process omega-turbo -ErrorAction SilentlyContinue | Stop-Process -Force; Copy-Item $turbo $bin -Force }
# a dock installed by setup\omega-setup.exe runs from ~\.omega\dock\bin: keep that copy current too
$inst = "$env:USERPROFILE\.omega\dock\bin"; if (Test-Path $inst) { Copy-Item "$env:CARGO_TARGET_DIR\release\omega-dock.exe" $inst -Force; if (Test-Path $turbo) { Copy-Item $turbo $inst -Force } }
# the agent (apps, batteries, drives, performance mode...) is part of omega-dock.exe since 2026-12-07: no omega-battery.exe
Get-Item (Join-Path $bin 'omega-dock.exe')
