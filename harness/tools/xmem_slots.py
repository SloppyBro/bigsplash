"""Per world-time window: dynamic descriptor slots line + census line. usage: slots.py <log> <world_s> [step]"""
import re, sys
from datetime import datetime

log, world = sys.argv[1], float(sys.argv[2])
step = int(sys.argv[3]) if len(sys.argv) > 3 else 20
t0 = None
rows = {}
num = r"([0-9.]+)"
for line in open(log, encoding="utf-8", errors="replace"):
    m = re.match(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z", line)
    if not m:
        continue
    t = datetime.fromisoformat(m.group(1)).timestamp()
    if t0 is None:
        t0 = t
    w = t - t0 - world
    b = int(w // step) * step
    r = rows.setdefault(b, {"n": 0, "slots": 0, "tables": 0, "held": 0, "ref": 0.0, "cbv_made": 0, "cbv_slots": 0, "named": 0, "cbvs": 0, "below": 0, "same": 0, "cn": 0})
    if "dynamic descriptor slots per frame:" in line:
        m = re.search(r"slots per frame: (\d+) tables in (\d+) slots", line)
        h = re.search(r"the most held at once (\d+)", line)
        f = re.search(r"refused at the first look " + num, line)
        r["n"] += 1
        r["tables"] += int(m.group(1)); r["slots"] += int(m.group(2))
        r["held"] = max(r["held"], int(h.group(1))); r["ref"] += float(f.group(1))
    elif "made afresh per frame by cause" in line:
        parts = dict(x.split(": made", 1) for x in line.split("(VICTORY_SLOT_CENSUS): ")[1].split("; ") if ": made" in x)
        c = "made" + parts.get("constant view", parts.get("constant view (whole table)", " 0 in 0 slots"))
        run = "made" + parts.get("constant views' run", " 0 in 0 slots")
        wide = "made" + parts.get("constant views' run read at computed places (whole span)", " 0 in 0 slots")
        mr = re.search(r"made (\d+) in (\d+) slots", run); mw = re.search(r"made (\d+) in (\d+) slots", wide)
        r.setdefault("run", [0, 0, 0, 0])
        r["run"][0] += int(mr.group(1)); r["run"][1] += int(mr.group(2)); r["run"][2] += int(mw.group(1)); r["run"][3] += int(mw.group(2))
        m = re.search(r"made (\d+) in (\d+) slots", c)
        r["cn"] += 1
        r["cbv_made"] += int(m.group(1)); r["cbv_slots"] += int(m.group(2))
        x = re.search(r", named (\d+)", c); r["named"] += int(x.group(1)) if x else 0
        x = re.search(r"slots below the lowest named (\d+)", c); r["below"] += int(x.group(1)) if x else 0
        x = re.search(r"constant views named in the tables asked for (\d+)", c)
        r["cbvs"] += int(x.group(1)) if x else 0
        x = re.search(r"found made in the same list (\d+)", c); r["same"] += int(x.group(1)) if x else 0
print("world_s  slots/f  tables/f  most_held  refused/f | cbv-tables/f  slots  named  below  cbvs_named  cbvs/table")
for b in sorted(rows):
    r = rows[b]
    if not r["n"] or b < -40:
        continue
    n, cn = r["n"], max(r["cn"], 1)
    per = r["cbvs"] / max(r["cbv_made"], 1)
    print(f"{b:+5d} {r['slots']/max(r['tables'],1):5.2f}  {r['slots']/n:8.0f} {r['tables']/n:8.0f} {r['held']:9d} {r['ref']/n:9.2f} | {r['cbv_made']/cn:8.0f} {r['cbv_slots']/cn:8.0f} {r['named']/cn:7.0f} {r['below']/cn:6.0f} {r['cbvs']/cn:8.0f} {per:6.2f} | runs/f {r.get('run',[0]*4)[0]/cn:6.0f} in {r.get('run',[0]*4)[1]/cn:6.0f} n-slots, wide {r.get('run',[0]*4)[2]/cn:5.0f} in {r.get('run',[0]*4)[3]/cn:6.0f}")
