"""Frame stats in w+140-280 split by the walkers' card time per 5-s line (calm < 15 ms/f): python calm.py <label>..."""
import re, sys, os, statistics, datetime
sys.path.insert(0, os.path.dirname(__file__))
from win import world_t, ts, EXT

def st(v):
    if not v:
        return 'n=0'
    s = sorted(v)
    n = len(s)
    return (f'n={n} mean {statistics.mean(s):.1f} p50 {s[n // 2]:.1f} p99 {s[min(n - 1, int(.99 * n))]:.1f} '
            f'>100 {sum(x > 100 for x in s)} sd {statistics.pstdev(s):.1f}')

for label in sys.argv[1:]:
    lines = open(os.path.join(EXT, f'vg6_{label}.log'), errors='replace').read().splitlines()
    s0, w = world_t(label, lines)
    w0 = s0 + datetime.timedelta(seconds=w)
    rows = {}
    for l in lines:
        t = ts(l)
        if not t:
            continue
        rel = (t - w0).total_seconds()
        if not 140 <= rel < 280:
            continue
        r = rows.setdefault(int(rel // 5), {})
        if 'frame times (VICTORY_FRAME_HIST)' in l:
            m = re.search(r'times ([\d.,]+)', l)
            r['ft'] = [float(x) for x in m.group(1).split(',') if x] if m else []
        elif 'the passes that took the card longest per frame' in l:
            tot = 0.0
            for prog in ('f22a76fc', '6d7fe774', 'b58eb3ca', '3592426e'):
                m = re.search(r'([\d.]+) ms x\d+ indirect dispatches \[compute ' + prog, l)
                tot += float(m.group(1)) if m else 0.0
            r['walk'] = tot
        elif "the card's clock per frame" in l:
            m = re.search(r'card about (\d+)% busy', l)
            r['busy'] = float(m.group(1)) if m else None
    calm, hot, busy = [], [], []
    nc = nh = 0
    for r in rows.values():
        if 'ft' not in r or 'walk' not in r:
            continue
        if r['walk'] < 15:
            calm += r['ft']; nc += 1
            if r.get('busy') is not None:
                busy.append(r['busy'])
        else:
            hot += r['ft']; nh += 1
    b = f'{statistics.mean(busy):.0f}%' if busy else '-'
    print(f'{label}: calm ({nc} lines, busy {b}) {st(calm)} | walkers >=15 ({nh} lines) {st(hot)}')
