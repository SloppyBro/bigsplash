"""Per 5-s line in a window: frame times (mean, worst, >100), pacing line, walkers, busy. python hitch.py <label> <from> <to>"""
import re, sys, os, datetime
sys.path.insert(0, os.path.dirname(__file__))
from win import world_t, ts, EXT

label, lo, hi = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
lines = open(os.path.join(EXT, f'vg6_{label}.log'), errors='replace').read().splitlines()
st, w = world_t(label, lines)
w0 = st + datetime.timedelta(seconds=w)
rows = {}
for l in lines:
    t = ts(l)
    if not t:
        continue
    rel = (t - w0).total_seconds()
    if not lo <= rel < hi:
        continue
    k = int(rel // 5) * 5
    r = rows.setdefault(k, {})
    if 'frame times (VICTORY_FRAME_HIST)' in l:
        m = re.search(r'times ([\d.,]+)', l)
        v = [float(x) for x in m.group(1).split(',') if x] if m else []
        r['ft'] = v
    elif 'frame pacing per frame' in l:
        m = re.search(r'flip waits ([\d.]+) \(([\d.]+) ms', l)
        h = re.search(r'origins held for a late frame.s flip ([\d.]+) \(([\d.]+) ms', l)
        e = re.search(r'presents held for the origin ([\d.]+) \(([\d.]+) ms', l)
        r['pace'] = f'flipw {m.group(2)}ms held {h.group(2)} early {e.group(2)}'
    elif 'the passes that took the card longest per frame' in l:
        tot = 0.0
        for prog in ('f22a76fc', '6d7fe774', 'b58eb3ca', '3592426e'):
            m = re.search(r'([\d.]+) ms x\d+ indirect dispatches \[compute ' + prog, l)
            tot += float(m.group(1)) if m else 0.0
        r['walk'] = tot
        m = re.search(r'longest per frame \(\d+ shader sets\): ([^|]+)\|', l)
        r['top'] = m.group(1).strip()[:60] if m else ''
    elif "the card's clock per frame" in l:
        m = re.search(r'card about (\d+)% busy', l)
        n = re.search(r'stood waiting for the card ([\d.]+) ms', l)
        r['busy'] = m.group(1) if m else '-'
    elif 'submissions prepared by a thread of ours, per frame' in l:
        m = re.search(r'that thread worked ([\d.]+) ms', l)
        r['sub'] = m.group(1) if m else '-'
    elif 'xmem mapping' in l:
        m = re.search(r'title (\d+) pages/s', l)
        r['map'] = m.group(1) if m else '-'
for k in sorted(rows):
    r = rows[k]
    ft = r.get('ft', [])
    if ft:
        s = f'n={len(ft):3d} mean {sum(ft)/len(ft):6.1f} worst {max(ft):6.1f} >100 {sum(x > 100 for x in ft):3d}'
    else:
        s = 'no frames'
    print(f"w+{k:4d} {s} | {r.get('pace','')} | busy {r.get('busy','-')}% submit-thread {r.get('sub','-')}ms walk {r.get('walk',0):.1f} map {r.get('map','-')} | {r.get('top','')}")
