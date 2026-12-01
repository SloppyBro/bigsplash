"""Per world time: walker card ms/f (sum of the 6 walkers), card total, 'rt walks' line (limit lanes/f builders, readers;
lands, again, late, late KB, placed, left) and 'replaced at their address' (rt named, per 10 s).
usage: rlo.py <log>"""
import re, sys
from datetime import datetime

log = sys.argv[1]
W = ['f22a76fc', '6d7fe774', 'a1b20bc4', 'b58eb3ca', '3592426e', '36f04a4e']
t0 = None
tot = None
ev = []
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
        ev.append((t, 'P', f'card {tot if tot is not None else "-":>6} walk {s:6.1f}'))
    if 'rt walks:' in line:
        t = datetime.fromisoformat(line[:26])
        m = re.search(r'builders ([\d.]+), readers ([\d.]+).*packed lands (\d+) \(again with the same header (\d+)\), late (\d+) \((\d+) KB title bytes the arena lacked, pages placed (\d+)\), bytes not on the card side at the land (\d+) \(VICTORY_LAND_STAGE (\d)\); frames (\d+)', line)
        if m:
            b, r, lands, again, late, kb, placed, left, st, fr = m.groups()
            ev.append((t, 'W', f'LIMIT b {b:>7} r {r:>8} | lands {lands:>3} again {again:>2} late {late:>3} ({kb:>5} KB, placed {placed:>3}) left {left:>6} st{st} fr {fr}'))
    if 'rt named pages:' in line:
        t = datetime.fromisoformat(line[:26])
        m = re.search(r'packed structures replaced at their address (\d+)', line)
        if m:
            ev.append((t, 'N', f'replaced {m.group(1)}'))
if t0 is None:
    print('no world start (f22a first bind)')
    t0 = ev[0][0] if ev else datetime.now()
for t, k, s in ev:
    print(f'{t.strftime("%H:%M:%S")} w+{int((t - t0).total_seconds())} {k} {s}')
