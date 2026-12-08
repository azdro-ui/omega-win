# Victorian look for the Windows 11 Notepad: installs Pinyon Script (copperplate script, SIL OFL, fonts/) for the current
# user and sets it as Notepad's editor font by writing Notepad's own settings hive (settings.dat) with offreg.dll — no admin.
# Notepad must be closed. Notepad only accepts the font when the whole set is present: FontFamily, FontStyle, FontSize and
# the LocalizedFontFamily/LocalizedFontStyle pair (FontFamily + FontSize alone were ignored).
# Emoji stay Windows' own: Notepad's RichEdit binds Segoe UI Emoji itself, a font-fallback mod cannot change them.
# Revert: -Revert restores backup\notepad-settings.dat and removes the font.
param([switch]$Revert, [string]$Font = 'Pinyon Script', [string]$Style = 'Regular', [int]$Size = 18)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$settings = "$env:LOCALAPPDATA\Packages\Microsoft.WindowsNotepad_8wekyb3d8bbwe\Settings\settings.dat"
$backup = Join-Path $root 'backup\notepad-settings.dat'
$file = 'PinyonScript-Regular.ttf'; $name = 'Pinyon Script Regular (TrueType)'
$dst = "$env:LOCALAPPDATA\Microsoft\Windows\Fonts"
$reg = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Fonts'
if (Get-Process Notepad -ErrorAction SilentlyContinue) { throw 'Close Notepad first (its settings file is in use).' }
Add-Type -Namespace Omega -Name Fonts -MemberDefinition '[DllImport("gdi32.dll", CharSet=CharSet.Unicode)] public static extern int AddFontResource(string f); [DllImport("gdi32.dll", CharSet=CharSet.Unicode)] public static extern bool RemoveFontResource(string f);' -ErrorAction SilentlyContinue

if ($Revert) {
  if (Test-Path $backup) { Copy-Item $backup $settings -Force }
  Remove-ItemProperty $reg $name -ErrorAction SilentlyContinue
  [Omega.Fonts]::RemoveFontResource("$dst\$file") | Out-Null
  Remove-Item "$dst\$file" -ErrorAction SilentlyContinue   # may stay until sign-out if an app still holds it
  return
}

# 1. font, per user
New-Item -ItemType Directory -Force $dst | Out-Null
if (-not (Test-Path "$dst\$file")) { Copy-Item (Join-Path $root "fonts\$file") "$dst\$file" }  # installed fonts are locked while in use
Set-ItemProperty $reg $name "$dst\$file"
[Omega.Fonts]::AddFontResource("$dst\$file") | Out-Null

# 2. Notepad's settings hive: UWP values = data + 8-byte FILETIME; types 0x5F5E10C (string), 0x5F5E104 (int32)
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class NpHive {
  [DllImport("offreg.dll", CharSet=CharSet.Unicode)] static extern int OROpenHive(string path, out IntPtr h);
  [DllImport("offreg.dll", CharSet=CharSet.Unicode)] static extern int OROpenKey(IntPtr h, string sub, out IntPtr k);
  [DllImport("offreg.dll", CharSet=CharSet.Unicode)] static extern int ORSetValue(IntPtr k, string name, uint type, byte[] data, uint len);
  [DllImport("offreg.dll", CharSet=CharSet.Unicode)] static extern int ORSaveHive(IntPtr h, string path, uint major, uint minor);
  [DllImport("offreg.dll")] static extern int ORCloseKey(IntPtr k);
  [DllImport("offreg.dll")] static extern int ORCloseHive(IntPtr h);
  static byte[] Stamp(byte[] v) { var t = BitConverter.GetBytes(DateTime.UtcNow.ToFileTimeUtc()); var r = new byte[v.Length + 8]; v.CopyTo(r, 0); t.CopyTo(r, v.Length); return r; }
  static void Str(IntPtr k, string n, string v) { var d = Stamp(Encoding.Unicode.GetBytes(v + "\0")); Check(ORSetValue(k, n, 0x5F5E10C, d, (uint)d.Length), n); }
  public static void Write(string src, string dst, string font, string style, int size) {
    IntPtr h, k; Check(OROpenHive(src, out h), "open");
    try {
      Check(OROpenKey(h, "LocalState", out k), "LocalState");
      Str(k, "FontFamily", font); Str(k, "LocalizedFontFamily", font);
      Str(k, "FontStyle", style); Str(k, "LocalizedFontStyle", style);
      var n = Stamp(BitConverter.GetBytes(size)); Check(ORSetValue(k, "FontSize", 0x5F5E104, n, (uint)n.Length), "FontSize");
      ORCloseKey(k);
      Check(ORSaveHive(h, dst, 10, 0), "save");
    } finally { ORCloseHive(h); }
  }
  static void Check(int r, string what) { if (r != 0) throw new Exception("offreg " + what + " failed: " + r); }
}
'@
if (-not (Test-Path $backup)) { Copy-Item $settings $backup }   # original kept once, for -Revert
$tmp = "$settings.omega-new"
Remove-Item $tmp -ErrorAction SilentlyContinue
[NpHive]::Write($settings, $tmp, $Font, $Style, $Size)
Move-Item $tmp $settings -Force
Write-Host "Notepad font = $Font $Style $Size"
