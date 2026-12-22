# The dock's UI thread with every core busy (an extraction, a compile): WM_NULL round trips every 10 ms, idle and then
# while one busy process per core runs at normal priority. python cpu_lag.py [seconds]
import ctypes, multiprocessing as mp, sys, time

def burn(stop):
    x = 0
    while not stop.is_set(): x = (x * 1103515245 + 12345) & 0xFFFFFFFF

def lag(secs, label):
    u = ctypes.windll.user32; h = u.FindWindowW("OmegaDock", None); r = ctypes.c_size_t(); lat = []
    t_end = time.time() + secs
    while time.time() < t_end:
        t = time.perf_counter(); u.SendMessageTimeoutW(h, 0, 0, 0, 2, 10000, ctypes.byref(r)); lat.append((time.perf_counter() - t) * 1000); time.sleep(0.01)
    lat.sort(); p = lambda q: lat[min(len(lat) - 1, int(len(lat) * q))]
    print(f"{label:28} mediana {p(.5):6.2f} ms  p95 {p(.95):6.2f} ms  p99 {p(.99):6.2f} ms  max {lat[-1]:7.2f} ms")

if __name__ == "__main__":
    secs = float(sys.argv[1]) if len(sys.argv) > 1 else 8
    lag(4, "parado")
    stop = mp.Event(); ps = [mp.Process(target=burn, args=(stop,)) for _ in range(mp.cpu_count())]
    for p in ps: p.start()
    time.sleep(0.5)
    lag(secs, f"{len(ps)} núcleos ocupados")
    stop.set()
    for p in ps: p.join()
