# Builds omega-turbo.exe (Rust, GNU toolchain; windows 0.58 pinned like the dock, see dock\build.ps1 for why).
$ErrorActionPreference = 'Stop'
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.omega\build\turbo"
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Push-Location $PSScriptRoot
try {
  cmd /c "cargo build --release --quiet 2>&1"; if ($LASTEXITCODE) { throw 'build failed' }
} finally { Pop-Location }
$bin = Join-Path $PSScriptRoot 'bin'; New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$env:CARGO_TARGET_DIR\release\omega-turbo.exe" $bin -Force
Get-Item (Join-Path $bin 'omega-turbo.exe')
