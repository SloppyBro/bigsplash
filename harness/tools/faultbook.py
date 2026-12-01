#!/usr/bin/env python3
"""Read a fault book (VICTORY_FAULT_BOOK=<file>, diagnostics builds; crates/victory-gpu/src/faultbook.rs).

Each <file>.<n>.bin is 40-byte records: ticks (i64, performance counter), a, b, c (u64), thread (u32), what (u32).
What: 0 frame (a: number), 1 fault (a: block; b: opened<<32 | ns waited for the guards' lock; c: ns held),
2 taken [a, b), 3 known [a, b), 4 asked [a, b) c written, 5 ours a, 6 alias a, others counted by number.

Prints, per book: frames covered and their mean length, then per thread (busiest first) the write faults per frame,
the lock wait per frame (sum, mean, max), and the share of faults that waited at all.

usage: faultbook.py <file prefix or .bin files...> [--freq HZ]   (default 10 MHz, Windows' usual counter rate)
"""
import glob
import struct
import sys
from collections import defaultdict

REC = struct.Struct("<qQQQII")


def books(args):
    out = []
    for a in args:
        out += sorted(glob.glob(a + ".*.bin")) if not a.endswith(".bin") else [a]
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    freq = 10_000_000
    if "--freq" in sys.argv:
        freq = float(sys.argv[sys.argv.index("--freq") + 1])
    if not args:
        print(__doc__)
        return 2
    for path in books(args):
        data = open(path, "rb").read()
        recs = [REC.unpack_from(data, i) for i in range(0, len(data) - REC.size + 1, REC.size)]
        frames = [r[0] for r in recs if r[5] == 0]
        n_frames = max(len(frames) - 1, 1)
        span = (frames[-1] - frames[0]) / freq * 1e3 if len(frames) > 1 else 0.0
        print(f"== {path}: {len(recs)} records, {len(frames)} frame marks, {span / n_frames:.1f} ms a frame")
        by = defaultdict(lambda: [0, 0, 0, 0, 0])  # faults, waited faults, wait ns, max wait ns, held ns
        kinds = defaultdict(int)
        for at, a, b, c, thread, what in recs:
            kinds[what] += 1
            if what != 1:
                continue
            wait = b & 0xFFFFFFFF
            t = by[thread]
            t[0] += 1
            t[1] += wait > 0
            t[2] += wait
            t[3] = max(t[3], wait)
            t[4] += c
        print("   records by kind: " + ", ".join(f"{k}:{v}" for k, v in sorted(kinds.items())))
        rows = sorted(by.items(), key=lambda kv: -kv[1][2])
        tot = [sum(v[i] for _, v in rows) for i in range(5)]
        print(f"   all threads: {tot[0] / n_frames:.0f} faults/frame, waited {tot[2] / 1e6 / n_frames:.2f} ms/frame, "
              f"held {tot[4] / 1e6 / n_frames:.2f} ms/frame")
        for thread, (n, w, ns, mx, held) in rows[:10]:
            print(f"   thread {thread:>6}: {n / n_frames:6.1f} faults/frame, {w / max(n, 1) * 100:4.0f}% waited, "
                  f"wait {ns / 1e6 / n_frames:6.2f} ms/frame (mean {ns / max(n, 1) / 1e3:7.1f} us, max {mx / 1e3:7.1f} us), "
                  f"held {held / 1e6 / n_frames:5.2f} ms/frame")
    return 0


if __name__ == "__main__":
    sys.exit(main())
