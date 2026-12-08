# Omega GPU: read-only VRR state of every connected display (public NVAPI: EnumPhysicalGPUs, GPU_GetConnectedDisplayIds,
# Disp_GetVRRInfo; ids/structs from github.com/NVIDIA/nvapi). Plus the Windows-side cable type and VRR toggle.
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Vrr {
  [DllImport("nvapi64.dll", EntryPoint = "nvapi_QueryInterface")] static extern IntPtr Q(uint id);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int D0();
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DEnum([Out] IntPtr[] h, out uint n);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DIds(IntPtr gpu, byte[] ids, ref uint n, uint flags);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int DVrr(uint displayId, byte[] info);
  static T F<T>(uint id) where T : class { return (T)(object)Marshal.GetDelegateForFunctionPointer(Q(id), typeof(T)); }
  public static string Probe() {
    var sb = new StringBuilder();
    F<D0>(0x0150e828)();
    var h = new IntPtr[64]; uint ng; int rc = F<DEnum>(0xe5ac921f)(h, out ng); if (rc != 0) return "EnumPhysicalGPUs " + rc;
    const int Sz = 16; uint n = 8; var ids = new byte[Sz * 8];
    for (int i = 0; i < 8; i++) BitConverter.GetBytes((uint)(Sz | (3 << 16))).CopyTo(ids, i * Sz);
    rc = F<DIds>(0x0078dba2)(h[0], ids, ref n, 0); if (rc != 0) return "GetConnectedDisplayIds " + rc;
    for (int i = 0; i < n; i++) {
      int o = i * Sz; int conn = BitConverter.ToInt32(ids, o + 4); uint did = BitConverter.ToUInt32(ids, o + 8); uint bits = BitConverter.ToUInt32(ids, o + 12);
      var v = new byte[24]; BitConverter.GetBytes((uint)(24 | (1 << 16))).CopyTo(v, 0);
      int vr = F<DVrr>(0xdf8fda57)(did, v); uint vb = BitConverter.ToUInt32(v, 4);
      sb.AppendFormat("display 0x{0:X8} conector={1} ativo={2} | VRR rc={3} ligado={4} possível={5} pedido={6} emModoVRR={7}\n", did, conn, (bits >> 2) & 1, vr, vb & 1, (vb >> 1) & 1, (vb >> 2) & 1, (vb >> 4) & 1);
    }
    return sb.ToString();
  }
}
'@
[Vrr]::Probe()
"cabo (Windows, VideoOutputTechnology: 5=HDMI, 10=DisplayPort externo, 11=DP embutido):"
Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorConnectionParams -ErrorAction SilentlyContinue | ForEach-Object { "  {0} -> {1}" -f ($_.InstanceName -replace '\\.*$', '' -replace '^DISPLAY\\', ''), $_.VideoOutputTechnology }
"VRR do Windows (Configurações > Gráficos): " + ((Get-ItemProperty 'HKCU:\Software\Microsoft\DirectX\UserGpuPreferences' -ErrorAction SilentlyContinue).DirectXUserGlobalSettings)
