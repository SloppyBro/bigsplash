"""rtc_giseries.py <run> <a-b> <quarter> <res-suffix>[:stat]...: per-frame table of the picture quarter (pop_luma) and the
given gi_stat textures (resource address suffix, e.g. 5850; stat = rgb|alpha|r|g|qTL|qTR|qBL|qBR, default the quarter).
rtc lane 12-01: see which texture ramps first and which one drops in the frame the picture drops."""
import re, sys, collections
run, rng, quarter = sys.argv[1], sys.argv[2], sys.argv[3]
a, b = (int(x) for x in rng.split('-'))
cols = []
for c in sys.argv[4:]:
    s, _, st = c.partition(':')
    cols.append((s, st or 'q' + quarter))
qi = 'TL TR BL BR'.split().index(quarter)
pp = re.compile(r'pop_luma f=(\d+) ms=\d+ mean=[\d.]+ q=([\d.]+),([\d.]+),([\d.]+),([\d.]+)')
gp = re.compile(r'gi_stat f=(\d+) res=0x([0-9a-f]+) \S+ fmt=\d+ w=\S+ mean=([^ ]+) q=([^ ]+) bad=')
P, G = {}, collections.defaultdict(dict)
for line in open(f'%USERPROFILE%/gta/ext/vg6_{run}.log', encoding='utf-8', errors='replace'):
    m = pp.search(line)
    if m and a <= int(m.group(1)) <= b:
        P[int(m.group(1))] = float(m.group(2 + qi)); continue
    m = gp.search(line)
    if m and a <= int(m.group(1)) <= b:
        for s, st in cols:
            if m.group(2).endswith(s):
                mean = [float(x) for x in m.group(3).split(',')]; q = [float(x) for x in m.group(4).split(',')]
                v = {'rgb': sum(mean[:3]), 'r': mean[0], 'g': mean[1], 'b': mean[2], 'alpha': mean[3],
                     'qTL': q[0], 'qTR': q[1], 'qBL': q[2], 'qBR': q[3]}[st]
                G[(s, st)][int(m.group(1))] = v
print('frame  pic' + ''.join(f' {s}:{st:>5}' for s, st in cols))
for f in range(a, b + 1):
    if f not in P and not any(f in G[c] for c in cols):
        continue
    row = f'{f:5d} {P.get(f, float("nan")):5.1f}'
    for c in cols:
        v = G[c].get(f)
        row += f' {v:10.4f}' if v is not None else '          -'
    print(row)
