# The dock called up in the middle of a big extraction, after a while hidden (2026-12-18: "o deck demora pra subir").
# Hidden `wait` s, then UnRAR extracts; 6 s in, the dock is called (probe 8: the tray stretch) and closed again. Shows the
# dock's working set, its hard faults (pages read back from disk) and its UI thread's answer time around the call.
# python reveal_under_load.py <archive.rar> <out dir> [wait s]
import ctypes, ctypes.wintypes as W, os, shutil, subprocess, sys, time
u, k, psapi = ctypes.windll.user32, ctypes.windll.kernel32, ctypes.windll.psapi
class PMC(ctypes.Structure):
    _fields_ = [("cb", W.DWORD), ("PageFaultCount", W.DWORD), ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t)] + [(f"x{i}", ctypes.c_size_t) for i in range(6)]
h = u.FindWindowW("OmegaDock", None); pid = W.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(pid))
hp = k.OpenProcess(0x0410, False, pid.value)
def mem(): m = PMC(); m.cb = ctypes.sizeof(PMC); psapi.GetProcessMemoryInfo(hp, ctypes.byref(m), m.cb); return m.WorkingSetSize >> 20, m.PageFaultCount
def ping():
    r = ctypes.c_size_t(); t = time.perf_counter(); u.SendMessageTimeoutW(h, 0, 0, 0, 2, 20000, ctypes.byref(r)); return (time.perf_counter() - t) * 1000
mn, mx, fl = ctypes.c_size_t(), ctypes.c_size_t(), W.DWORD(); k.GetProcessWorkingSetSizeEx(hp, ctypes.byref(mn), ctypes.byref(mx), ctypes.byref(fl))
print(f"limites de memoria: min {mn.value >> 20} MB  flags {fl.value:#x} (1 = minimo garantido)")
arc, out, wait = sys.argv[1], sys.argv[2], float(sys.argv[3]) if len(sys.argv) > 3 else 40
time.sleep(wait); ws, pf = mem(); print(f"depois de {wait:.0f} s escondido: WS {ws} MB")
shutil.rmtree(out, ignore_errors=True); os.makedirs(out)
p = subprocess.Popen([r"C:\Program Files\WinRAR\UnRAR.exe", "x", "-o+", "-idq", "-y", arc, out + "\\"])
time.sleep(6); ws, pf0 = mem()
t0 = time.perf_counter(); u.PostMessageW(h, 0x8000 + 8, 8, 0); first = ping()
lat = [first] + [ping() for _ in range(60) if time.sleep(0.01) is None]
ws1, pf1 = mem()
print(f"chamado no meio da extracao: 1a resposta {first:.1f} ms  pior em 0,7 s {max(lat):.1f} ms  WS {ws}->{ws1} MB  faltas de pagina +{pf1 - pf0}")
time.sleep(1); u.PostMessageW(h, 0x8000 + 8, 8, 0)
p.wait(); shutil.rmtree(out, ignore_errors=True)
