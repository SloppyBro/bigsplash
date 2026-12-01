"""rtc_dumpstat.py <run> [a-b]: per-frame dump_stat lines (VICTORY_DUMP_TARGETS + VICTORY_DUMP_PNG=0, consecutive
VICTORY_CAPTURE_FRAMES) against the saved picture of the same frame: for every texture (resource, size, format) dumped
in most window frames, the Spearman correlation of its channel-mean sum with the picture's mean luma, and how often
its hash repeats. Prints the picture luma per frame, then the textures ranked by |rho| (rtc lane 12-01)."""
import re, sys, os, collections
import numpy as np
from PIL import Image
run = sys.argv[1]
a, b = (int(x) for x in (sys.argv[2] if len(sys.argv) > 2 else '2384-2447').split('-'))
log = f'%USERPROFILE%/gta/ext/vg6_{run}.log'
shots = f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
pat = re.compile(r'dump_stat f=(\d+) i=(\d+) res=(\S+) (\d+x\d+) fmt=(\d+) w=(\S*) mean=([-\d.e+inf]+),([-\d.e+inf]+),([-\d.e+inf]+) bad=(\d+) hash=(\w+)')
tex = collections.defaultdict(dict)   # key -> frame -> (mean, hash, writers, i)
for line in open(log, encoding='utf-8', errors='replace'):
    m = pat.search(line)
    if not m: continue
    f = int(m.group(1))
    if not a <= f <= b: continue
    key = (m.group(3), m.group(4), int(m.group(5)))
    mean = sum(float(m.group(k)) for k in (7, 8, 9))
    tex[key][f] = (mean, m.group(11), m.group(6), int(m.group(2)))
L = {}
for f in range(a, b + 1):
    p = f'{shots}/frame-{f}.png'
    if os.path.exists(p):
        g = np.asarray(Image.open(p).convert('L').resize((96, 54)), dtype=np.float32)[7:47]
        L[f] = float(g.mean())
fr = sorted(L)
print(f'{run}: picture luma per frame ({len(fr)}):', ' '.join(f'{f}:{L[f]:.1f}' for f in fr))
def rank(v):
    v = np.asarray(v); r = np.empty(len(v)); r[v.argsort()] = np.arange(len(v)); return r
rows = []
for key, d in tex.items():
    common = [f for f in fr if f in d]
    if len(common) < max(8, len(fr) // 2): continue
    x = np.array([d[f][0] for f in common]); y = np.array([L[f] for f in common])
    if not np.isfinite(x).all() or x.std() == 0: continue
    rho = float(np.corrcoef(rank(x), rank(y))[0, 1])
    hashes = len(set(d[f][1] for f in common))
    writers = collections.Counter(d[f][2] for f in common).most_common(1)[0][0]
    steps = np.abs(np.diff(x)) / (np.abs(x).mean() + 1e-12)
    rows.append((abs(rho), rho, key, len(common), hashes, float(np.median(steps)), float(steps.max()), writers, x))
rows.sort(key=lambda r: -r[0])
for r in rows[:int(os.environ.get('TOP', 25))]:
    _, rho, key, n, h, ms, mx, w, x = r
    print(f'rho {rho:+.2f} {key[0]} {key[1]} fmt{key[2]} n={n} hashes={h} step med {ms:.3f} max {mx:.3f} writers {w[:60]}')
