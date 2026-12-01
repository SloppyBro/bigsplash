#!/usr/bin/env python3
"""ab_shots.py <label> [--csv OUT]

Map an in-run A/B run's captured frames (ext/shots/vg6_<label>/frame-N.png) to their VICTORY_AB phases.
The log's "A/B phase N bits B on [SWITCHES]: ..." line is written when phase N ENDS, so a frame saved
between the end of phase N-1 and the end of phase N belongs to phase N. Frames saved after the last
logged phase end are given phase last+1 with the switch set that phase would have (bits alternate
only for a single switch; for several, marked '?').
Prints a per-phase summary (frame range, count, switches on) and writes frame,phase,bits,on rows.
"""
import re, sys, os, csv
from datetime import datetime

EXT = r"%USERPROFILE%\gta\ext"
TS = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
PHASE = re.compile(r"victory_gpu::ab: A/B phase (\d+) bits (\d+) on \[([^\]]*)\]: (\d+) frames, mean ([\d.]+) ms")
SHOT = re.compile(r"frame saved path=.*frame-(\d+)\.png")


def ts(line):
    m = TS.match(line)
    return datetime.fromisoformat(m.group(1)[:26]) if m else None


def main():
    label = sys.argv[1]
    out = sys.argv[sys.argv.index("--csv") + 1] if "--csv" in sys.argv else os.path.join(EXT, f"abshots_{label}.csv")
    phases, shots = [], []
    with open(os.path.join(EXT, f"vg6_{label}.log"), encoding="utf-8", errors="replace") as f:
        for line in f:
            m = PHASE.search(line)
            if m:
                phases.append((ts(line), int(m.group(1)), int(m.group(2)), m.group(3), int(m.group(4)), float(m.group(5))))
                continue
            m = SHOT.search(line)
            if m:
                shots.append((ts(line), int(m.group(1))))
    if not phases:
        sys.exit("no A/B phase lines")
    rows = []
    for t, frame in shots:
        p = next((ph for ph in phases if t <= ph[0]), None)
        if p:
            rows.append((frame, p[1], p[2], p[3]))
        else:
            last = phases[-1]
            single = len({ph[3] for ph in phases if ph[3]}) <= 1
            bits = (1 - last[2]) if single else "?"
            on = (next((ph[3] for ph in phases if ph[3]), "") if bits == 1 else "") if single else "?"
            rows.append((frame, last[1] + 1, bits, on))
    with open(out, "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["frame", "phase", "bits", "on"])
        w.writerows(rows)
    by = {}
    for frame, ph, bits, on in rows:
        by.setdefault((ph, bits, on), []).append(frame)
    stats = {ph[1]: ph for ph in phases}
    for (ph, bits, on), frames in sorted(by.items()):
        s = stats.get(ph)
        perf = f"{s[4]} frames, mean {s[5]} ms" if s else "unfinished"
        print(f"phase {ph} bits {bits} on [{on}]: shots {len(frames)} frame-{min(frames)}..frame-{max(frames)} ({perf})")
    print(f"{len(rows)} shots -> {out}")


if __name__ == "__main__":
    main()
