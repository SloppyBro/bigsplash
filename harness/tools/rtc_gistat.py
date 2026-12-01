"""rtc_gistat.py <run> [a-b] [quarter]: which GI texture follows the office sawtooth (rtc lane 12-01).
Reads `gi_stat` lines (VICTORY_GI_WATCH, diag 0ea34711) and `pop_luma` lines (VICTORY_POP_WATCH) of ext/vg6_<run>.log.
Picture series: the pop_luma quarter given (TL/TR/BL/BR, default: the quarter with the most sawtooth teeth).
Per texture (res, size, format, writers) and per statistic (rgb mean, alpha mean, each quarter's rgb mean):
 rho0 = Spearman of frame-to-frame steps with the picture's steps (same frame), best lag -3..+3 frames and its rho,
 drops = how many of the picture's one-frame drops (>= D, default 8) the texture also drops on (step < 0 and
 |step| in its top 10 %) at lag 0. The texture that climbs/drops first (negative lag) with the picture is the lead.
Env: D, TOP (rows shown, default 25)."""
import re, sys, os, collections
run = sys.argv[1]
a, b = (int(x) for x in (sys.argv[2] if len(sys.argv) > 2 else '1300-3400').split('-'))
want_q = sys.argv[3] if len(sys.argv) > 3 else None
D, TOP = float(os.environ.get('D', 8)), int(os.environ.get('TOP', 25))
pp = re.compile(r'pop_luma f=(\d+) ms=\d+ mean=[\d.]+ q=([\d.]+),([\d.]+),([\d.]+),([\d.]+)')
gp = re.compile(r'gi_stat f=(\d+) res=(0x[0-9a-f]+) (\d+x\d+) fmt=(\d+) w=([0-9a-f,]+) mean=([-\d.e+inf,NaN]+) q=([-\d.e+inf,NaN]+) bad=(\d+)')
P = {}
G = collections.defaultdict(dict)
for line in open(f'%USERPROFILE%/gta/ext/vg6_{run}.log', encoding='utf-8', errors='replace'):
    m = pp.search(line)
    if m:
        f = int(m.group(1))
        if a <= f <= b:
            P[f] = [float(m.group(i)) for i in range(2, 6)]
        continue
    m = gp.search(line)
    if m:
        f = int(m.group(1))
        if a <= f <= b:
            key = (m.group(2), m.group(3), m.group(4))
            mean = [float(x) for x in m.group(6).split(',')]
            q = [float(x) for x in m.group(7).split(',')]
            G[key][f] = (sum(mean[:3]), mean[3], *q, m.group(5))
names = ['rgb', 'alpha', 'qTL', 'qTR', 'qBL', 'qBR']
def rank(v):
    o = sorted(range(len(v)), key=lambda i: v[i]); r = [0.0] * len(v)
    for k, i in enumerate(o): r[i] = k
    return r
def spear(x, y):
    if len(x) < 8: return float('nan')
    rx, ry = rank(x), rank(y); n = len(x); mx = sum(rx) / n; my = sum(ry) / n
    sxy = sum((p - mx) * (q - my) for p, q in zip(rx, ry)); sx = sum((p - mx) ** 2 for p in rx) ** .5; sy = sum((q - my) ** 2 for q in ry) ** .5
    return sxy / (sx * sy) if sx and sy else float('nan')
fr = sorted(P)
# the picture quarter: given, else the one with the most one-frame drops >= D after a rise
if want_q:
    qi = 'TL TR BL BR'.split().index(want_q)
else:
    cnt = [0] * 4
    for i in range(1, len(fr)):
        if fr[i] - fr[i - 1] == 1:
            for q in range(4):
                if P[fr[i - 1]][q] - P[fr[i]][q] >= D: cnt[q] += 1
    qi = max(range(4), key=lambda q: cnt[q])
pic = {f: P[f][qi] for f in fr}
pstep = {f: pic[f] - pic[f - 1] for f in fr if f - 1 in pic}
drops = [f for f, s in pstep.items() if s <= -D]
print(f'{run}: pop frames {len(fr)}, picture quarter {"TL TR BL BR".split()[qi]}, drops>={D:g}: {len(drops)}; gi textures {len(G)}')
rows = []
for key, ser in G.items():
    fs = sorted(ser)
    for k, nm in enumerate(names):
        # steps against the texture's previous frame (1 or 2 back: ping-pong pairs are written every other frame),
        # compared with the picture's step over the same frames
        st, gap = {}, {}
        for f in fs:
            g = 1 if f - 1 in ser else (2 if f - 2 in ser else 0)
            if g: st[f] = ser[f][k] - ser[f - g][k]; gap[f] = g
        def pst(f, lag):
            g = gap[f]
            return pic[f + lag] - pic[f + lag - g] if f + lag in pic and f + lag - g in pic else None
        best = (0, float('nan'))
        r0 = float('nan')
        for lag in range(-3, 4):
            common = [f for f in st if pst(f, lag) is not None]
            r = spear([st[f] for f in common], [pst(f, lag) for f in common])
            if lag == 0: r0 = r
            if r == r and (best[1] != best[1] or abs(r) > abs(best[1])): best = (lag, r)
        mags = sorted(abs(v) for v in st.values())
        thr = mags[int(len(mags) * .9)] if mags else 0
        hit = sum(1 for f in drops if any(g in st and st[g] < 0 and abs(st[g]) >= thr and thr > 0 for g in (f, f + 1) if g in gap and g - gap[g] < f))
        rows.append((abs(r0) if r0 == r0 else 0, key, nm, r0, best, hit, len(fs), ser[fs[0]][6] if fs else ''))
rows.sort(key=lambda r: -r[0])
for _, key, nm, r0, best, hit, n, w in rows[:TOP]:
    print(f'  {key[0]} {key[1]:>10} fmt={key[2]:>2} w={w:<26} {nm:<5} rho0={r0:+.2f} best lag {best[0]:+d} rho={best[1]:+.2f} drops {hit}/{len(drops)} frames {n}')
