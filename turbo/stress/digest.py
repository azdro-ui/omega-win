# the numbers that matter from each stress report, side by side: python digest.py <dir> <dir> ...
import re, sys, os
def nums(path):
    if not os.path.exists(path): return {}
    t = open(path, encoding='utf-8', errors='replace').read(); d = {}
    def grab(key, pat):
        m = re.search(pat, t)
        if m: d[key] = tuple(float(x) for x in m.groups())
    grab('present', r'chamada Present: mediana ([\d.]+) ms · p95 ([\d.]+)')
    grab('rates', r'quadros reais ([\d.]+)/s · mostrados ([\d.]+)/s')
    grab('fov', r'campo de visão aprendido: ([\d.]+)')
    grab('active', r'Turbo ativo em (\d+)%')
    grab('cross', r'mira no lugar durante as viradas: (\d+) de (\d+)')
    grab('kx', r'([-\d.]+) px por contagem \(verdadeiro ([-\d.]+)\)')
    grab('age_comp', r'composto pelo Windows\s+mediana\s+([-\d.]+) ms · p95\s+([-\d.]+)')
    grab('age_turbo', r'com o Omega Turbo\s+mediana\s+([-\d.]+) ms · p95\s+([-\d.]+) ms')
    grab('e_mid', r'centro da tela\s+mediana\s+([\d.]+) px · p95\s+([\d.]+)')
    grab('e_rot', r'rotação de câmera \(M2\)\s+mediana\s+([\d.]+) px · p95\s+([\d.]+)')
    grab('obj_game', r'jogo sozinho \(composto\)\s+mediana\s+([\d.]+) px · p95\s+([\d.]+)')
    m = re.findall(r'com o Omega Turbo\s+mediana\s+([\d.]+) px · p95\s+([\d.]+) px', t)
    if m: d['obj_turbo'] = tuple(float(x) for x in m[-1])
    return d
dirs = sys.argv[1:]
for sc in ['s1-giro-30', 's2-gpu-presa', 's3-andar-objeto', 's4-giro-60', 's5-giro-144', 's6-arrancos-60']:
    rows = [(dd, nums(f'{dd}/{sc}.txt')) for dd in dirs]
    if not any(r for _, r in rows): continue
    print(f'== {sc}')
    for k in sorted({k for _, r in rows for k in r}): print(f'  {k:10}', ' | '.join(f'{os.path.basename(dd)}: {r.get(k)}' for dd, r in rows))
