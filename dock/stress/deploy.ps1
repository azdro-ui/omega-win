# Builds the dock and swaps the running one: stop the task, copy (retried: the Claude Code hook also runs this exe for a
# moment on every tool call), start the task again.
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.omega\build\dock"
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Push-Location "$PSScriptRoot\.."
cmd /c "cargo build --release --quiet 2>&1"; $rc = $LASTEXITCODE
Pop-Location
if ($rc) { "BUILD FAILED"; exit 1 }
$exe = "$env:CARGO_TARGET_DIR\release\omega-dock.exe"
Stop-ScheduledTask -TaskName 'Omega-Win Dock' -ErrorAction SilentlyContinue
for ($i = 0; $i -lt 20; $i++) {
  Get-Process omega-dock -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep -Milliseconds 300
  try { Copy-Item $exe "$PSScriptRoot\..\bin\omega-dock.exe" -Force -ErrorAction Stop; break } catch { if ($i -eq 19) { "COPY FAILED"; exit 1 } }
}
Start-ScheduledTask -TaskName 'Omega-Win Dock'
Start-Sleep -Seconds 3
$p = Get-Process omega-dock -ErrorAction SilentlyContinue
if ($p) { "running pid $($p.Id)" } else { "NOT RUNNING" }
