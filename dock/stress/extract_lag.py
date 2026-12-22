# How the dock answers while something heavy is extracted (2026-12-18: "quando estou extraindo, o deck demora pra subir").
# Every 10 ms a WM_NULL round trip to the dock's window (its UI thread's availability), and the dock's working set and
# page faults; first idle, then while UnRAR extracts the test archive. python extract_lag.py <archive.rar> <out dir> [rounds]
import ctypes, ctypes.wintypes as W, os, shutil, subprocess, sys, threading, time

u, k, psapi = ctypes.windll.user32, ctypes.windll.kernel32, ctypes.windll.psapi
class PMC(ctypes.Structure):
    _fields_ = [("cb", W.DWORD), ("PageFaultCount", W.DWORD), ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                ("a", ctypes.c_size_t), ("b", ctypes.c_size_t), ("c", ctypes.c_size_t), ("d", ctypes.c_size_t), ("PagefileUsage", ctypes.c_size_t), ("e", ctypes.c_size_t)]
hwnd = u.FindWindowW("OmegaDock", None)
pid = W.DWORD(); u.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
hp = k.OpenProcess(0x0410, False, pid.value)
class FT(ctypes.Structure): _fields_ = [("lo", W.DWORD), ("hi", W.DWORD)]
def cpu():
    a, b, kt, ut = FT(), FT(), FT(), FT(); k.GetProcessTimes(hp, ctypes.byref(a), ctypes.byref(b), ctypes.byref(kt), ctypes.byref(ut))
    return ((kt.hi << 32 | kt.lo) + (ut.hi << 32 | ut.lo)) / 1e7
def mem():
    m = PMC(); m.cb = ctypes.sizeof(PMC); psapi.GetProcessMemoryInfo(hp, ctypes.byref(m), m.cb); return m.WorkingSetSize >> 20, m.PageFaultCount
def ping():
    r = ctypes.c_size_t(); t = time.perf_counter()
    u.SendMessageTimeoutW(hwnd, 0, 0, 0, 0x0002, 10000, ctypes.byref(r))   # WM_NULL, SMTO_ABORTIFHUNG
    return (time.perf_counter() - t) * 1000

def sample(secs, label):
    lat, t_end = [], time.time() + secs
    ws0, pf0 = mem(); c0, w0 = cpu(), time.time()
    while time.time() < t_end:
        lat.append(ping()); time.sleep(0.01)
    ws1, pf1 = mem(); cp = (cpu() - c0) / max(1e-3, time.time() - w0) * 100
    lat.sort()
    p = lambda q: lat[min(len(lat) - 1, int(len(lat) * q))]
    print(f"{label:22} pings {len(lat):4}  mediana {p(.5):6.1f} ms  p99 {p(.99):7.1f} ms  max {lat[-1]:7.1f} ms   WS {ws0}->{ws1} MB  faltas +{pf1 - pf0}  CPU do dock {cp:4.1f}%")
    return lat

arc, out = sys.argv[1], sys.argv[2]
rounds = int(sys.argv[3]) if len(sys.argv) > 3 else 2
sample(8, "parado")
for r in range(rounds):
    shutil.rmtree(out, ignore_errors=True); os.makedirs(out, exist_ok=True)
    # the WinRAR window, as a person extracts (its progress title changes many times a second); --cli: UnRAR, no window
    gui = "--cli" not in sys.argv
    cmd = [r"C:\Program Files\WinRAR\WinRAR.exe", "x", "-o+", "-y", arc, out + "\\"] if gui else [r"C:\Program Files\WinRAR\UnRAR.exe", "x", "-o+", "-idq", "-y", arc, out + "\\"]
    p = subprocess.Popen(cmd)
    t0 = time.time(); lat = []
    while p.poll() is None: lat += sample(2, f"extraindo {r + 1} ({time.time() - t0:4.0f} s)")
shutil.rmtree(out, ignore_errors=True)
sample(5, "depois")
