# Who takes the screen from a game: every foreground change and every window minimizing, with its program, to
# %USERPROFILE%\.omega\focus-log.txt (2026-12-17: "o jogo sai da tela pra área de trabalho, às vezes").
# Runs until stopped: pythonw focus_log.py
import ctypes, ctypes.wintypes as W, os, time, datetime
u, k = ctypes.windll.user32, ctypes.windll.kernel32
LOG = os.path.join(os.environ['USERPROFILE'], '.omega', 'focus-log.txt')
EVENTS = {0x0003: 'FRENTE', 0x0016: 'MINIMIZOU', 0x0017: 'RESTAUROU'}
def info(h):
    pid = W.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(pid))
    hp = k.OpenProcess(0x1000, False, pid.value); buf = ctypes.create_unicode_buffer(520); n = W.DWORD(520)
    exe = buf.value if hp and k.QueryFullProcessImageNameW(hp, 0, buf, ctypes.byref(n)) else '?'
    if hp: k.CloseHandle(hp)
    t = ctypes.create_unicode_buffer(200); u.GetWindowTextW(h, t, 200)
    c = ctypes.create_unicode_buffer(100); u.GetClassNameW(h, c, 100)
    return pid.value, os.path.basename(exe), t.value, c.value
PROC = ctypes.WINFUNCTYPE(None, W.HANDLE, W.DWORD, W.HWND, W.LONG, W.LONG, W.DWORD, W.DWORD)
def cb(hook, ev, h, obj, child, thread, ms):
    if obj != 0 or not h: return
    pid, exe, title, cls = info(h)
    line = f"{datetime.datetime.now():%Y-%m-%d %H:%M:%S.%f}"[:-3] + f" {EVENTS.get(ev, ev):9} {exe} [{cls}] \"{title}\" pid {pid}\n"
    with open(LOG, 'a', encoding='utf-8') as f: f.write(line)
fn = PROC(cb)
for lo, hi in ((0x0003, 0x0003), (0x0016, 0x0017)):
    u.SetWinEventHook(lo, hi, 0, fn, 0, 0, 0)  # WINEVENT_OUTOFCONTEXT
msg = W.MSG()
while u.GetMessageW(ctypes.byref(msg), 0, 0, 0) > 0:
    u.TranslateMessage(ctypes.byref(msg)); u.DispatchMessageW(ctypes.byref(msg))
