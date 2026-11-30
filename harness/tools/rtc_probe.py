"""rtc_probe.py <log> [frames from-to]: reads the rtc lane's diagnostics (local/rtc-probe: VICTORY_RTC_PROBE=1,
VICTORY_RTC_ORDER=1) out of a run log.

- rtc_probe: per frame, what the probed page of the irradiance cache pair (A, B) held right before the frame's first
  walker: this (its texture's texels then), last (its texels at the probe before), twin (the other texture's), zero,
  cpu (the arena's CPU side), other. Counts per class, with whether the texture's pass ran in that frame before.
- rtc_order + rtc_submit: per frame, in submission order, the events of the lists (W write, C copy, F texels sent,
  R walker bound, P probe). For each texture of the pair: frames where a walker ran before its pass (in submission
  order), copies into marked textures, and a few sample frames.
"""
import re
import sys
from collections import Counter, defaultdict

log = sys.argv[1]
lo, hi = 0, 1 << 62
if len(sys.argv) > 2:
    lo, hi = map(int, sys.argv[2].split('-'))

probe = re.compile(r'rtc_probe f=(\d+) k=(\d+) A=(0x[0-9a-f]+) B=(0x[0-9a-f]+) a=(\w+)\[([^\]]*)\] b=(\w+)(?:\[([^\]]*)\])?\S* '
                   r'a_moved=(-?\d+) b_moved=(-?\d+) prev_f=(\d+) flushA=(\d+)/(\d+) flushB=(\d+)/(\d+)')
order = re.compile(r'rtc_order f=(\d+) seq=(\d+) list=(0x[0-9a-f]+)(.*)$')
submit = re.compile(r'rtc_submit f=(\d+) late=(\w+) lists=(\d+) seqs=(\S+)')

probes = []
events = {}
submits = []
other = Counter()
with open(log, encoding='utf-8', errors='replace') as fh:
    for line in fh:
        if 'rtc_' not in line:
            continue
        m = probe.search(line)
        if m:
            probes.append(m.groups())
            continue
        m = order.search(line)
        if m:
            events[int(m.group(2))] = (int(m.group(1)), m.group(4).split())
            continue
        m = submit.search(line)
        if m:
            submits.append((int(m.group(1)), [tuple(map(int, s.split(':'))) for s in m.group(4).split(',')]))
            continue
        if 'rtc_probe' in line:
            other[re.sub(r'.*rtc_probe', 'rtc_probe', line.strip())[:120]] += 1

print(f'probes {len(probes)}; order lines {len(events)}; submissions {len(submits)}')
for k, n in other.most_common(5):
    print(f'  {n} x {k}')

# Probes.
pairs = Counter()
by = {'a': Counter(), 'b': Counter()}
rows = []
for g in probes:
    f = int(g[0])
    if not lo <= f <= hi:
        continue
    a, b = g[4], g[6]
    fa, fb = int(g[11]), int(g[13])
    # Whether each texture's pass ran in this frame before the probe, or the frame before.
    wa = 'now' if fa == f else 'f-1' if fa == f - 1 else f'f-{f - fa}' if fa else 'never'
    wb = 'now' if fb == f else 'f-1' if fb == f - 1 else f'f-{f - fb}' if fb else 'never'
    by['a'][(a, wa)] += 1
    by['b'][(b, wb)] += 1
    pairs[(a, b)] += 1
    rows.append((f, a, b, g[5], g[7], wa, wb, g[8], g[9]))
if rows:
    print(f'\nprobed page k={probes[0][1]} A={probes[0][2]} B={probes[0][3]}; frames {rows[0][0]}..{rows[-1][0]} ({len(rows)})')
    for side in 'ab':
        print(f'  page of {side.upper()}: ' + ', '.join(f'{c} (its pass {w}) {n}' for (c, w), n in sorted(by[side].items(), key=lambda x: -x[1])))
    print('  (A, B) classes: ' + ', '.join(f'{a}/{b} {n}' for (a, b), n in pairs.most_common()))
    bad = [r for r in rows if r[1] != 'this' or r[2] != 'this']
    print(f'  frames not this/this: {len(bad)}; first 12:')
    for r in bad[:12]:
        print(f'    f{r[0]} A {r[1]}[{r[3]}] pass {r[5]} moved {r[7]} | B {r[2]}[{r[4]}] pass {r[6]} moved {r[8]}')

# Order: per frame of submission, the events of its lists in submission order.
frames = defaultdict(list)
for f, lists in submits:
    for _, seq in lists:
        if seq in events:
            frames[f].append((seq, events[seq][1]))
copies = Counter()
walker_first = defaultdict(Counter)
texs = set()
for f, lists in sorted(frames.items()):
    if not lo <= f <= hi:
        continue
    seen_r = False
    first_f = {}
    for seq, ev in lists:
        for e in ev:
            if e.startswith('R:'):
                seen_r = True
            elif e.startswith('F:'):
                t = e[2:].split('/')[0]
                texs.add(t)
                first_f.setdefault(t, seen_r)
            elif e.startswith('C>'):
                copies[e.split('*')[0]] += 1
    for t, after in first_f.items():
        walker_first[t]['walker before its pass' if after else 'pass before every walker'] += 1
if frames:
    print('\nper texture sent to its pages, frames where (in submission order):')
    for t in sorted(walker_first, key=lambda t: -sum(walker_first[t].values()))[:16]:
        print(f'  {t}: ' + ', '.join(f'{k} {n}' for k, n in walker_first[t].items()))
    print('copies/resolves into marked textures: ' + (', '.join(f'{k} {n}' for k, n in copies.most_common(10)) or 'none'))
    sample = [f for f in sorted(frames) if lo <= f <= hi][:: max(1, len(frames) // 4)][:4]
    for f in sample:
        print(f'\nframe {f}:')
        for seq, ev in frames[f]:
            print(f'  seq {seq}: {" ".join(ev)[:400]}')
