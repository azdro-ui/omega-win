# The dock's state (WM_PROBE 0) or another probe (python probe.py N): ~/.omega/dock-probe.txt
import ctypes, sys, time, os
u = ctypes.windll.user32
u.PostMessageW(u.FindWindowW("OmegaDock", None), 0x8000 + 8, int(sys.argv[1]) if len(sys.argv) > 1 else 0, 0)
time.sleep(0.6)
print(open(os.path.join(os.environ['USERPROFILE'], '.omega', 'dock-probe.txt'), encoding='utf-8').read())
