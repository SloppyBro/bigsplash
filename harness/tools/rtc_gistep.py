"""rtc_gistep.py <run> [a-b]: per frame, the GI texture's mean before/after each writer (gi_step lines, diag 566f3fac:
copies on the title's list right before each watched writer's dispatch) beside the picture (pop_luma quarters).
Columns: in = before 34fb51b8 (last frame's final), tr = after 34fb51b8 (= before 63381c32), sf = after the spatial
filters (= next frame's 'in'), cache = before e6d8226a (CacheScreenSpaceRadiance's last output), then the picture.
Means are R+G+B of the 1280x720 R11G11B10 GI texture (and of the 640x360 cache). Gain columns: tr/in, sf/tr."""
import re, sys, collections
run = sys.argv[1]
a, b = (int(x) for x in (sys.argv[2] if len(sys.argv) > 2 else '1300-3400').split('-'))
sp = re.compile(r'gi_step f=(\d+) prog=([0-9a-f]+) seq=\d+ res=(0x[0-9a-f]+) (\d+x\d+) fmt=\d+ mean=([-\d.]+),([-\d.]+),([-\d.]+)')
pp = re.compile(r'pop_luma f=(\d+) ms=\d+ mean=([\d.]+) q=([\d.]+),([\d.]+),([\d.]+),([\d.]+)')
S = collections.defaultdict(dict); P = {}
for line in open(f'%USERPROFILE%/gta/ext/vg6_{run}.log', encoding='utf-8', errors='replace'):
    m = sp.search(line)
    if m:
        f = int(m.group(1))
        if a <= f <= b:
            S[f][m.group(2)] = sum(float(m.group(i)) for i in (5, 6, 7))
        continue
    m = pp.search(line)
    if m and a <= int(m.group(1)) <= b:
        P[int(m.group(1))] = [float(m.group(i)) for i in range(2, 7)]
print(f'{"f":>5} {"in":>7} {"tr":>7} {"sf":>7} {"tr/in":>6} {"sf/tr":>6} {"cache":>7} | picture mean TL TR BL BR')
for f in range(a, b + 1):
    s, n = S.get(f, {}), S.get(f + 1, {})
    i, t, c = s.get('34fb51b8'), s.get('63381c32'), s.get('e6d8226a')
    o = n.get('34fb51b8')
    fmt = lambda v: f'{v:7.4f}' if v is not None else '      -'
    r1 = f'{t / i:6.3f}' if i and t else '     -'
    r2 = f'{o / t:6.3f}' if t and o else '     -'
    p = P.get(f)
    print(f'{f:5d} {fmt(i)} {fmt(t)} {fmt(o)} {r1} {r2} {fmt(c)} | ' + (' '.join(f'{x:5.1f}' for x in p) if p else '-'))
