"""rtc_gibuf.py <run> [a-b] [quarter]: the screen-radiance loop's exposure constants vs the picture (rtc lane 12-01).
Reads ext/vg6_<run>.log: `pop_luma` (picture, per frame), `dlss_disp` (pre-exposure the title hands the upscaler),
`gi_buf` (title memory's first dwords of each buffer view a watched reader reads, at record) and `gi_bufc` (the
host copy's same dwords, at the present), diag ffd3d68a..ee9cc9a1 on local/rtc11.
Prints per buffer address (and reader): how its dwords 0..3 move (distinct values, min/max), whether title memory
and the host copy agree, the product d0*d1 (the loop gain of a pass that multiplies by d0 then d1), and the Spearman
rho of each dword's frame steps with the picture quarter's steps; SHOW=<addr-suffix> prints that buffer's series
beside the picture and pre-exposure. Env: SHOW, N (rows of SHOW, default 80)."""
import re, sys, os, collections
run = sys.argv[1]
a, b = (int(x) for x in (sys.argv[2] if len(sys.argv) > 2 else '1300-3400').split('-'))
Q = {'TL': 0, 'TR': 1, 'BL': 2, 'BR': 3}.get(sys.argv[3] if len(sys.argv) > 3 else 'BR', 3)
SHOW, N = os.environ.get('SHOW'), int(os.environ.get('N', 80))
pp = re.compile(r'pop_luma f=(\d+) ms=\d+ mean=([\d.]+) q=([\d.]+),([\d.]+),([\d.]+),([\d.]+)')
dp = re.compile(r'dlss_disp f=(\d+) pre_exposure=([-\d.eE+a-zA-Z]+) reset=(\d+)')
bp = re.compile(r'gi_buf f=(\d+) prog=([0-9a-f]+) addr=(0x[0-9a-f]+) len=(\d+) lw=([0-9a-f]+) v=(\S*) x=(\S*)')
cp = re.compile(r'gi_bufc f=(\d+) prog=([0-9a-f]+) addr=(0x[0-9a-f]+) v=(\S*) x=(\S*)')
P, D = {}, {}
B = collections.defaultdict(dict)   # (addr, prog) -> f -> (words, lw, len)
C = collections.defaultdict(dict)   # addr -> f -> words
def words(x):
    return [int(w, 16) for w in x.split(',') if w]
def fl(w):
    import struct
    return struct.unpack('<f', struct.pack('<I', w))[0]
for line in open(f'%USERPROFILE%/gta/ext/vg6_{run}.log', encoding='utf-8', errors='replace'):
    if 'gi_buf' in line:
        m = bp.search(line)
        if m:
            f = int(m.group(1))
            if a <= f <= b:
                B[(m.group(3), m.group(2))][f] = (words(m.group(7)), m.group(5), int(m.group(4)))
            continue
        m = cp.search(line)
        if m:
            f = int(m.group(1))
            if a <= f <= b:
                C[m.group(3)][f] = words(m.group(5))
            continue
    m = pp.search(line)
    if m:
        f = int(m.group(1))
        if a <= f <= b:
            P[f] = float(m.group(3 + Q))
        continue
    m = dp.search(line)
    if m:
        f = int(m.group(1))
        if a <= f <= b:
            D[f] = float(m.group(2))
def rank(v):
    o = sorted(range(len(v)), key=lambda i: v[i]); r = [0.0] * len(v)
    for k, i in enumerate(o): r[i] = k
    return r
def spear(x, y):
    if len(x) < 8: return float('nan')
    rx, ry = rank(x), rank(y); n = len(x); mx = sum(rx) / n; my = sum(ry) / n
    sxy = sum((p - mx) * (q - my) for p, q in zip(rx, ry)); sx = sum((p - mx) ** 2 for p in rx); sy = sum((q - my) ** 2 for q in ry)
    return sxy / (sx * sy) ** 0.5 if sx and sy else float('nan')
def steps_rho(series):
    fr = [f for f in sorted(series) if f - 1 in series and f in P and f - 1 in P]
    return spear([series[f] - series[f - 1] for f in fr], [P[f] - P[f - 1] for f in fr]), len(fr)
print(f'{run} f{a}-{b}: picture frames {len(P)} (quarter {"TL TR BL BR".split()[Q]}), dlss_disp {len(D)}, buffers {len(B)}')
if D:
    v = sorted(D.values())
    print(f'  pre_exposure: min {v[0]:.4g} median {v[len(v)//2]:.4g} max {v[-1]:.4g} distinct {len(set(D.values()))}; '
          f'rho(steps vs picture) {steps_rho(D)[0]:+.2f}')
for (addr, prog), S in sorted(B.items(), key=lambda kv: -len(kv[1])):
    fr = sorted(S)
    lw = collections.Counter(S[f][1] for f in fr).most_common(2)
    d = [[fl(S[f][0][i]) if len(S[f][0]) > i else float('nan') for f in fr] for i in range(4)]
    desc = []
    for i in range(4):
        vals = [x for x in d[i] if x == x]
        if vals:
            r, n = steps_rho({f: x for f, x in zip(fr, d[i])})
            desc.append(f'd{i} {min(vals):.4g}..{max(vals):.4g} ({len(set(vals))} distinct, rho {r:+.2f})')
    prod = [x * y for x, y in zip(d[0], d[1])]
    pv = [x for x in prod if x == x]
    cc = C.get(addr, {})
    both = [f for f in fr if f in cc]
    differ = sum(1 for f in both if cc[f][:2] != S[f][0][:2])
    print(f'{addr} {prog} n={len(fr)} len={S[fr[0]][2]} lw={lw} | ' + ' | '.join(desc)
          + (f' | d0*d1 {min(pv):.4g}..{max(pv):.4g}' if pv else '')
          + f' | host copy frames {len(both)}, d0/d1 differ from title memory in {differ}')
    if SHOW and addr.endswith(SHOW):
        print('   f   picture  pre_exp   title d0..d3                         | host d0..d3')
        for f in fr[:N]:
            t = ','.join(f'{fl(w):.5g}' for w in S[f][0][:4])
            h = ','.join(f'{fl(w):.5g}' for w in cc.get(f, [])[:4])
            print(f'{f:5d} {P.get(f, float("nan")):8.2f} {D.get(f, float("nan")):8.4g}  {t:38s} | {h}')
