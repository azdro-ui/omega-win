// The compression store's real numbers + the real effect of each action (2026-12-04).
// Before this, P1/P5 reported the working set they trimmed as "MB comprimidos": the lab measured 4.9 GB claimed vs +2.9 GB of
// available RAM, and ~77 % of the store sitting in the pagefile at low memory. SystemStoreInformation / MemCompressionInfoRequest
// is the read-only query System Informer uses (ram\lab\CompressLab.cs); it works unelevated and its fields are bytes.
// Every action now leaves a note; 30 s later the log gets what actually changed: available RAM and the store (logical,
// physical, how much of it went to the pagefile). Available RAM also moves with whatever else the PC does: approximate.
using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;

static partial class OmegaRam
{
    [StructLayout(LayoutKind.Sequential)] struct SSI { public uint Version, Class; public IntPtr Data; public uint Length; }
    [StructLayout(LayoutKind.Sequential)] struct MCI { public uint Ver, Pid, WsBytes; public ulong Data, Compressed, Unique; }
    [DllImport("ntdll.dll", EntryPoint = "NtQuerySystemInformation")] static extern int NtQsiStore(int cls, ref SSI info, int len, out int ret);
    static bool dryRun; static int policyRuns;

    static void ReadStore(S s)
    {
        var buf = Marshal.AllocHGlobal(64);
        try
        {
            Marshal.StructureToPtr(new MCI { Ver = 3 }, buf, false);
            var q = new SSI { Version = 1, Class = 22, Data = buf, Length = (uint)Marshal.SizeOf(typeof(MCI)) }; int ret;
            if (NtQsiStore(109, ref q, Marshal.SizeOf(typeof(SSI)), out ret) != 0) return;   // SystemStoreInformation
            var m = (MCI)Marshal.PtrToStructure(buf, typeof(MCI));
            s.StoreLogical = m.Data; s.StoreBytes = m.Compressed; s.StoreResident = Math.Min(m.WsBytes, m.Compressed);
        }
        finally { Marshal.FreeHGlobal(buf); }
    }

    class Note { public string Label; public DateTime At; public double Avail, Logical, Bytes, Resident; }
    static readonly List<Note> notes = new List<Note>();
    static void NoteEffect(string label, S s)
    {
        lock (notes) notes.Add(new Note { Label = label, At = s.At, Avail = s.Avail, Logical = s.StoreLogical, Bytes = s.StoreBytes, Resident = s.StoreResident });
    }
    static string EffectLine(Note n, S s)
    {
        Func<double, string> gb = v => string.Format(Inv, "{0}{1:N2} GB", v >= 0 ? "+" : "−", Math.Abs(v) / 1073741824.0);
        return "efeito real de " + n.Label + " (" + (int)(s.At - n.At).TotalSeconds + " s depois, aproximado): disponível " + gb(s.Avail - n.Avail)
            + " · depósito " + gb(s.StoreLogical - n.Logical) + " lógicos ocupando " + gb(s.StoreBytes - n.Bytes)
            + ", " + gb((s.StoreBytes - s.StoreResident) - (n.Bytes - n.Resident)) + " no pagefile";
    }
    static void EffectTick(S s)
    {
        List<Note> due; lock (notes) { due = notes.Where(n => (s.At - n.At).TotalSeconds >= 30).ToList(); notes.RemoveAll(n => due.Contains(n)); }
        foreach (var n in due) Act(s, EffectLine(n, s));
    }

    static void StoreSelfTest(Action<bool, string> ok)
    {
        var n = new Note { Label = "P5", At = new DateTime(2026, 1, 1), Avail = 3e9, Logical = 1e9, Bytes = 0.4e9, Resident = 0.4e9 };
        var s = new S { At = n.At.AddSeconds(31), Avail = 5.9e9, StoreLogical = 4e9, StoreBytes = 1.5e9, StoreResident = 0.5e9 };
        var line = EffectLine(n, s);
        ok(line.Contains("31 s") && line.Contains("+2.70 GB") && line.Contains("+2.79 GB lógicos") && line.Contains("ocupando +1.02 GB") && line.Contains("+0.93 GB no pagefile"),
           "efeito real: disponível, depósito lógico/físico e quanto foi para o pagefile (" + line + ")");
    }
}
