"""Compare two frame shots (upstream's VICTORY_SHOT, crates/victory-gpu/src/shot.rs).

usage: python shot_diff.py <shotA> <shotB> [--tol 4.0] [--all]

A shot folder is <VICTORY_SHOT folder>/shot-<frame>-<hhmmss>. The script reports:
  1. pictures: the first pass (snap, in A's order) whose picture differs from B's, by
     (texture, n, slice); a picture differs when the mean absolute difference per channel
     is over --tol (0-255 scale), or when its size differs or B lacks it. With --all, every
     differing pass is listed.
  2. events: the first line of events.txt whose text differs, with hex addresses masked
     (title addresses move between runs), and the count of each kind of line in A and B.
  3. GPU time: the 10 commands of A with the most card time, from stamps.txt
     (time to the next stamped command in the same list).
"""
import argparse
import os
import re
import sys

import numpy as np
from PIL import Image


def snaps(folder):
    """(texture, n, slice) -> row dict, in file order (the order the passes ended)."""
    path = os.path.join(folder, "snaps.txt")
    out = {}
    if not os.path.exists(path):
        return out
    with open(path, encoding="utf-8") as f:
        head = f.readline().rstrip("\n").split("\t")
        for line in f:
            row = dict(zip(head, line.rstrip("\n").split("\t")))
            if "texture" in row:
                out.setdefault((row["texture"], row["n"], row["slice"]), row)
    return out


def picture(folder, row):
    try:
        return np.asarray(Image.open(os.path.join(folder, row["file"])).convert("RGB"), dtype=np.int16)
    except OSError:
        return None


def events(folder):
    path = os.path.join(folder, "events.txt")
    rows = []
    if os.path.exists(path):
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                p = line.rstrip("\n").split("\t", 4)
                if len(p) == 5:
                    rows.append((int(p[0]), p[1], p[2], int(p[3]), p[4]))
    return rows


HEX = re.compile(r"0x[0-9a-fA-F]+")


def masked(text):
    return HEX.sub("0x_", text)


def kind(text):
    return text.split(" ", 1)[0]


def gpu_times(folder, ev):
    """[(microseconds, seq, text)] from stamps.txt: each stamped command's time to the next
    stamped command of the same list."""
    path = os.path.join(folder, "stamps.txt")
    if not os.path.exists(path):
        return []
    ticks, freq = {}, None
    with open(path) as f:
        for line in f:
            a, b = line.split("\t")
            if a == "frequency":
                freq = int(b)
            else:
                ticks[int(a)] = int(b)
    if not freq:
        return []
    # A list object is recorded again after each reset: a recording runs from its
    # "LIST BEGINS" line to the next one of the same list. Times are between consecutive
    # stamped commands of one recording, in line order; unwritten stamps (0) are skipped.
    recording, by_rec = {}, {}
    for seq, lst, _thr, stamp, text in ev:
        if text.startswith("LIST BEGINS"):
            recording[lst] = recording.get(lst, 0) + 1
        if stamp >= 0 and ticks.get(stamp, 0) > 0:
            by_rec.setdefault((lst, recording.get(lst, 0)), []).append((seq, ticks[stamp], text))
    out = []
    for cmds in by_rec.values():
        for (seq, t0, text), (_, t1, _) in zip(cmds, cmds[1:]):
            if t1 >= t0:
                out.append(((t1 - t0) * 1e6 / freq, seq, text))
    out.sort(reverse=True)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("a")
    ap.add_argument("b")
    ap.add_argument("--tol", type=float, default=4.0)
    ap.add_argument("--all", action="store_true")
    args = ap.parse_args()

    sa, sb = snaps(args.a), snaps(args.b)
    print(f"pictures: {len(sa)} in A, {len(sb)} in B, {len(set(sa) & set(sb))} in both")
    found = 0
    for key, row in sa.items():
        other = sb.get(key)
        why = None
        if other is None:
            why = "missing in B"
        else:
            pa, pb = picture(args.a, row), picture(args.b, other)
            if pa is None or pb is None:
                why = "unreadable"
            elif pa.shape != pb.shape:
                why = f"size {pa.shape[1]}x{pa.shape[0]} vs {pb.shape[1]}x{pb.shape[0]}"
            else:
                d = float(np.abs(pa - pb).mean())
                if d > args.tol:
                    why = f"mean abs diff {d:.1f} (lit {row.get('not_black_percent')}% vs {other.get('not_black_percent')}%, mean {row.get('mean_rgb')} vs {other.get('mean_rgb')})"
        if why:
            found += 1
            print(f"  DIFF texture {key[0]} n {key[1]} slice {key[2]} ({row.get('width')}x{row.get('height')} f{row.get('format')}, {row.get('file')}): {why}")
            if not args.all:
                break
    if not found:
        print(f"  no pass differs over tol {args.tol}")

    ea, eb = events(args.a), events(args.b)
    print(f"events: {len(ea)} in A, {len(eb)} in B")
    for x, y in zip(ea, eb):
        if masked(x[4]) != masked(y[4]):
            print(f"  first differing line {x[0]}:\n    A: {x[4][:200]}\n    B: {y[4][:200]}")
            break
    else:
        if len(ea) != len(eb):
            print(f"  same up to line {min(len(ea), len(eb))}, then one shot has more")
    ka, kb = {}, {}
    for e in ea:
        ka[kind(e[4])] = ka.get(kind(e[4]), 0) + 1
    for e in eb:
        kb[kind(e[4])] = kb.get(kind(e[4]), 0) + 1
    for k in sorted(set(ka) | set(kb)):
        if ka.get(k, 0) != kb.get(k, 0):
            print(f"  {k}: {ka.get(k, 0)} vs {kb.get(k, 0)}")

    times = gpu_times(args.a, ea)
    if times:
        print(f"GPU time in A: {sum(t for t, _, _ in times) / 1000:.1f} ms over {len(times)} stamped commands; the longest:")
        for t, seq, text in times[:10]:
            print(f"  {t:9.1f} us  line {seq}: {text[:150]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
