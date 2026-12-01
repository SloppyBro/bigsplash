"""Boat vs calm: every periodic INFO line, numbers averaged per window; biggest ratios first.
usage: boatdiff.py <log> <world_s> [boat_from boat_to calm_from calm_to]"""
import re, sys, collections
from datetime import datetime

log, world = sys.argv[1], float(sys.argv[2])
bf, bt, cf, ct = (float(x) for x in (sys.argv[3:7] if len(sys.argv) > 6 else (90, 130, 135, 160)))
t0 = None
num = re.compile(r"(?<![\w.])-?\d+(?:\.\d+)?(?![\w])")
acc = {"b": collections.defaultdict(lambda: [0, None]), "c": collections.defaultdict(lambda: [0, None])}
for line in open(log, encoding="utf-8", errors="replace"):
    m = re.match(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z\s+INFO (\S+): (.*)", line)
    if not m:
        continue
    t = datetime.fromisoformat(m.group(1)).timestamp()
    if t0 is None:
        t0 = t
    w = t - t0 - world
    side = "b" if bf <= w < bt else "c" if cf <= w < ct else None
    if not side:
        continue
    text = m.group(3)
    if "per frame" not in text and "per second" not in text:
        continue
    vals = [float(x) for x in num.findall(text)]
    tmpl = m.group(2) + ": " + num.sub("#", text)[:160]
    a = acc[side][tmpl]
    a[0] += 1
    a[1] = vals if a[1] is None else [x + y for x, y in zip(a[1], vals)] if len(a[1]) == len(vals) else a[1]
out = []
for tmpl, (nb, vb) in acc["b"].items():
    nc, vc = acc["c"].get(tmpl, (0, None))
    if not nc or vb is None or vc is None or len(vb) != len(vc):
        continue
    for i, (x, y) in enumerate(zip(vb, vc)):
        x, y = x / nb, y / nc
        if max(x, y) < 0.5:
            continue
        r = (x + 0.1) / (y + 0.1)
        out.append((r, x, y, i, tmpl))
out.sort(reverse=True)
seen = set()
for r, x, y, i, tmpl in out:
    if (tmpl, i) in seen:
        continue
    seen.add((tmpl, i))
    if r < 2.5:
        break
    print(f"x{r:6.1f}  boat {x:10.1f}  calm {y:10.1f}  #{i:<2} {tmpl}")
