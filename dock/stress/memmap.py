# Where the dock's memory goes (2026-12-18: "números mágicos" de RAM). Task Manager's "Memória" is the private working
# set; this prints it, then the committed private memory by kind of region and the biggest regions, with how much of
# each is resident. python memmap.py [process name]
import ctypes, ctypes.wintypes as W, sys, collections
k, psapi = ctypes.windll.kernel32, ctypes.windll.psapi
name = (sys.argv[1] if len(sys.argv) > 1 else "omega-dock").lower()
import subprocess
pid = int(subprocess.run(["powershell", "-NoProfile", "-c", f"(Get-Process {name}).Id"], capture_output=True, text=True).stdout.split()[0])
hp = k.OpenProcess(0x0410 | 0x0008, False, pid)
class PMC2(ctypes.Structure):
    _fields_ = [("cb", W.DWORD), ("pf", W.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak", "ws", "qppp", "qpp", "qpnp", "qnp", "pagefile", "peakpf", "private", "privws", "shcommit")]
m = PMC2(); m.cb = ctypes.sizeof(PMC2); psapi.GetProcessMemoryInfo(hp, ctypes.byref(m), m.cb)
MB = 1 << 20
print(f"{name} pid {pid}: WS {m.ws / MB:.1f} MB | private WS (Task Manager) {m.privws / MB:.1f} MB | private commit {m.private / MB:.1f} MB")
class MBI(ctypes.Structure):
    _fields_ = [("base", ctypes.c_void_p), ("abase", ctypes.c_void_p), ("aprot", W.DWORD), ("pidx", W.WORD), ("size", ctypes.c_size_t), ("state", W.DWORD), ("prot", W.DWORD), ("type", W.DWORD)]
class WSX(ctypes.Structure): _fields_ = [("va", ctypes.c_void_p), ("attr", ctypes.c_size_t)]
def resident(base, size):
    n = size // 4096
    arr = (WSX * n)(); [setattr(arr[i], "va", base + i * 4096) for i in range(n)]
    if not psapi.QueryWorkingSetEx(hp, arr, ctypes.sizeof(arr)): return 0, 0
    v = [a.attr for a in arr]; return sum(1 for a in v if a & 1 and not (a >> 15) & 1) * 4096, sum(1 for a in v if a & 1) * 4096
addr, kinds, regions = 0, collections.Counter(), []
mbi = MBI()
while k.VirtualQueryEx(hp, ctypes.c_void_p(addr), ctypes.byref(mbi), ctypes.sizeof(mbi)):
    if mbi.state == 0x1000:  # committed
        t = {0x20000: "private", 0x40000: "mapped", 0x1000000: "image"}.get(mbi.type, "?")
        if t == "private" or mbi.prot & 0x80 or mbi.prot & 0x08:  # private, or copy-on-write pages
            prv, res = resident(mbi.base, mbi.size) if mbi.size < 256 * MB else (0, 0)
            guard = "stack" if mbi.prot & 0x100 else ("rw" if mbi.prot in (4, 0x40) else f"p{mbi.prot:x}")
            kinds[(t, guard)] += prv; regions.append((prv, mbi.size, t, guard, mbi.abase or 0))
    addr = (mbi.base or 0) + mbi.size
    if addr >= 1 << 47: break
print("resident private by kind:", {f"{a}/{b}": f"{v / MB:.1f}" for (a, b), v in kinds.most_common()})
by_alloc = collections.defaultdict(lambda: [0, 0])
for prv, size, t, g, ab in regions: by_alloc[ab][0] += prv; by_alloc[ab][1] += size
print("biggest allocations (resident private MB / committed MB):")
for ab, (prv, size) in sorted(by_alloc.items(), key=lambda x: -x[1][0])[:14]: print(f"  {ab:#014x}  {prv / MB:6.2f} / {size / MB:6.2f}")
