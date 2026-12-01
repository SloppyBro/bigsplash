"""'rt named pages' lines (VICTORY_RT_NAMED / RT_LAND) beside the walker card ms/f of the nearest profile line.
usage: named.py <log> [noted|left] [readers|builders]   (default: left readers)"""
import re, sys
from datetime import datetime

log = sys.argv[1]
which = 'left' if 'noted' not in sys.argv else 'noted'
who = 'builders' if 'builders' in sys.argv else 'readers'
W = ['f22a76fc', '6d7fe774', 'a1b20bc4', 'b58eb3ca', '3592426e', '36f04a4e']
t0 = None
walks = []  # (t, card, walkers sum)
rows = []
tot = None
for line in open(log, encoding='utf-8', errors='replace'):
    if t0 is None and 'first bind' in line and 'f22a76fcb967ee59' in line:
        t0 = datetime.fromisoformat(line[:26])
    if 'card profile (VICTORY_PROFILE) per frame' in line:
        m = re.search(r'([\d.]+) ms in the stretches', line)
        tot = float(m.group(1)) if m else None
    if 'the passes that took the card longest' in line:
        t = datetime.fromisoformat(line[:26])
        s = 0.0
        for w in W:
            m = re.search(r'([\d.]+) ms x(\d+) [a-z ]+\[compute ' + w, line)
            if m:
                s += float(m.group(1))
        walks.append((t, tot, s))
    if 'rt named pages:' in line:
        t = datetime.fromisoformat(line[:26])
        body = line.split('rt named pages:', 1)[1]
        parts = re.split(r' \| ', body)
        sect = {}
        for p in parts:
            m = re.match(r'\s*(noted per frame by readers|by builders|left without a copy, readers|builders) \[(.*?)\]', p)
            if m:
                key = {'noted per frame by readers': 'noted readers', 'by builders': 'noted builders',
                       'left without a copy, readers': 'left readers', 'builders': 'left builders'}[m.group(1)]
                sect[key] = m.group(2)
        land = re.search(r'placed ([\d.]+), held ([\d.]+), card textures left out ([\d.]+), refused ([\d.]+)', body)
        rows.append((t, sect.get(f'{which} {who}', ''), land.groups() if land else None))

def near(t):
    best = None
    for (tw, card, s) in walks:
        if abs((tw - t).total_seconds()) <= 6 and (best is None or abs((tw - t).total_seconds()) < abs((best[0] - t).total_seconds())):
            best = (tw, card, s)
    return best

print(f'{which} {who}: utc w+s | card walkers | classes per frame | landed placed/held/cardtex/refused')
for t, cls, land in rows:
    rel = (t - t0).total_seconds() if t0 else float('nan')
    w = near(t)
    ws = f'{w[1] if w and w[1] is not None else "-":>6} {w[2]:6.1f}' if w else '     -      -'
    print(f'{t:%H:%M:%S} {rel:5.0f} | {ws} | {cls} | {"/".join(land) if land else ""}')
