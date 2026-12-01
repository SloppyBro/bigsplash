"""latch_colours: the GIF look's latch over a run's shots (OWNER: port; lead 11-27).

  python harness/latch_colours.py <run shots dir (ext/shots/vg6_<run>)> [--crop x0,y0,x1,y1 (fractions)] [--drop 0.4]

For each frame-<n>.png in frame order: unique RGB colours in the crop (default the middle 0.2..0.8 of the width,
0.25..0.75 of the height, away from the letterbox and the interface), on the picture at 640 px wide (nearest, so
no new colours are made). A latch = from some frame on, every count stays below `drop` x the median of the
counts before it. Prints one summary line (LATCHED at f<n> / SMOOTH) and writes <dir>/colours.tsv.
"""
import argparse
import os
import re
import statistics

from PIL import Image


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("--crop", default="0.2,0.25,0.8,0.75")
    ap.add_argument("--drop", type=float, default=0.4)
    a = ap.parse_args()
    x0, y0, x1, y1 = (float(v) for v in a.crop.split(","))
    shots = []
    for f in os.listdir(a.dir):
        m = re.fullmatch(r"frame-(\d+)\.png", f)
        if m:
            shots.append((int(m[1]), f))
    shots.sort()
    rows = []
    for n, f in shots:
        try:
            im = Image.open(os.path.join(a.dir, f)).convert("RGB")
        except OSError:
            continue
        w, h = im.size
        im = im.crop((int(x0 * w), int(y0 * h), int(x1 * w), int(y1 * h)))
        if im.width > 640:
            im = im.resize((640, int(im.height * 640 / im.width)), Image.NEAREST)
        rows.append((n, len(set(im.getdata()))))
    with open(os.path.join(a.dir, "colours.tsv"), "w") as t:
        t.write("frame\tcolours\n")
        for n, c in rows:
            t.write(f"{n}\t{c}\n")
    latch = None
    for i in range(5, len(rows)):
        before = statistics.median(c for _, c in rows[:i])
        if all(c < a.drop * before for _, c in rows[i:]) and len(rows) - i >= 3:
            latch = (rows[i][0], before, statistics.median(c for _, c in rows[i:]))
            break
    name = os.path.basename(os.path.normpath(a.dir))
    if not rows:
        print(f"{name}: no shots")
    elif latch:
        print(f"{name}: LATCHED at f{latch[0]} (median colours {latch[1]:.0f} before, {latch[2]:.0f} after; {len(rows)} shots, last f{rows[-1][0]})")
    else:
        print(f"{name}: SMOOTH ({len(rows)} shots to f{rows[-1][0]}; colours median {statistics.median(c for _, c in rows):.0f}, min {min(c for _, c in rows)})")


if __name__ == "__main__":
    main()
