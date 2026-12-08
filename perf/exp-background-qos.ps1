# Experiment: does demoting a busy background process help the foreground app on this CPU?
# Background stand-in = a child PowerShell burning 8 threads (like a busy browser/Discord). Foreground = Bench multi-thread work.
# Configs: background normal | background BELOW_NORMAL priority | background EcoQoS (power throttling) | no background.
. (Join-Path $PSScriptRoot 'bench-lib.ps1')
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class Qos {
  [StructLayout(LayoutKind.Sequential)] struct PPT { public uint Version, ControlMask, StateMask; }
  [DllImport("kernel32.dll")] static extern bool SetProcessInformation(IntPtr h, int cls, ref PPT info, int size);
  public static bool Eco(IntPtr h, bool on) { var s = new PPT { Version = 1, ControlMask = 1, StateMask = on ? 1u : 0u }; return SetProcessInformation(h, 4, ref s, Marshal.SizeOf(typeof(PPT))); } // ProcessPowerThrottling, EXECUTION_SPEED
}
'@
$burn = @'
Add-Type -TypeDefinition 'public static class B { public static void Run() { for (int t = 0; t < 8; t++) new System.Threading.Thread(() => { ulong x = 1; while (true) { x = x * 6364136223846793005UL + 1442695040888963407UL; } }) { IsBackground = true }.Start(); System.Threading.Thread.Sleep(System.Threading.Timeout.Infinite); } }'
[B]::Run()
'@
$enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($burn))
$res = [ordered]@{}
foreach ($cfg in 'fundo-normal', 'fundo-prioridade-baixa', 'fundo-ecoqos', 'fundo-baixa+eco') {
  $bg = $null
  if ($cfg -ne 'sem-fundo') {
    $bg = Start-Process powershell.exe -ArgumentList "-NoProfile -WindowStyle Hidden -EncodedCommand $enc" -PassThru -WindowStyle Hidden
    Start-Sleep 3
    if ($cfg -match 'baixa') { $bg.PriorityClass = 'BelowNormal' }
    if ($cfg -match 'eco') { [void][Qos]::Eco($bg.Handle, $true) }
    Start-Sleep 1
  }
  try { $t = 1..5 | ForEach-Object { [Bench]::MultiMs() }; $w = ([Bench]::WakeLatencyUs(1500)) } finally { if ($bg) { Stop-Process -Id $bg.Id -Force -ErrorAction SilentlyContinue } }
  $s = $t | Sort-Object
  $res[$cfg] = '{0,5:N0} ms (min {1:N0}, max {2:N0}) | acordar p99 {3:N0} µs' -f $s[2], $s[0], $s[4], $w[1]
  Start-Sleep 2
}
$res.GetEnumerator() | ForEach-Object { '{0,-24} {1}' -f $_.Key, $_.Value }
