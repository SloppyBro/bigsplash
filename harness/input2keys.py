"""Turn a recorded play session (VICTORY_INPUT_LOG, e.g. ext/playrec/<stamp>/input.log) into a VICTORY_KEYS script.

  python input2keys.py <input.log> [--from S] [--to S] [--world-ms MS] [--thr 0.5] [--min-hold 0.05] [--gap 0.08]
                       [--out FILE] [--quiet]

Input lines: "<ms since input start> <device> pad b=0x.. lt= rt= lx= ly= rx= ry=" (device 0-3 pads, 4 the stand-in)
or "<ms> 5 keys [vk, ...]" (the keyboard). Output: "t+hold:KEY,..." in time order, the syntax gameinput.rs's
scripted() reads (VICTORY_KEYS, debug/scripted builds). What the key player can express, and how it is mapped:
  pad buttons  A=Enter B=Back X=X Y=Y Menu=Esc View=Tab D-pad=Up/Down/Left/Right LB RB, stick clicks L3=F R3=H
  triggers     LT / RT, on while above --thr (the player has no partial trigger)
  sticks       LS_* / RS_* (full deflection) while an axis is beyond --thr; diagonals are two keys (no analog)
  keyboard     letters and digits as themselves; other virtual keys are dropped (listed in the summary)
Times: seconds since input start (the player starts its clock at its first poll, as the log does). --world-ms MS
writes them as w<seconds> relative to the first 3D frame at MS ms of the log (both clocks then start at the world).
Presses shorter than --min-hold are lengthened to it; releases shorter than --gap are bridged (stick jitter).
Summary on stderr: entries, characters (VICTORY_KEYS is an environment variable: 32,767 characters at most on
Windows), per-key counts, and how much analog detail was lost (stick time between 0.2 and --thr).
"""
import argparse
import re
import sys

BUTTONS = [(0x1, "Esc"), (0x2, "Tab"), (0x4, "Enter"), (0x8, "Back"), (0x10, "X"), (0x20, "Y"),
           (0x40, "Up"), (0x80, "Down"), (0x100, "Left"), (0x200, "Right"),
           (0x400, "LB"), (0x800, "RB"), (0x1000, "F"), (0x2000, "H")]
ENV_MAX = 32767


def pad_keys(d, thr):
    """The key names held for one pad reading."""
    b = int(d["b"], 16)
    keys = {name for bit, name in BUTTONS if b & bit}
    f = {k: float(d[k]) for k in ("lt", "rt", "lx", "ly", "rx", "ry")}
    if f["lt"] > thr:
        keys.add("LT")
    if f["rt"] > thr:
        keys.add("RT")
    for side, x, y in (("LS", "lx", "ly"), ("RS", "rx", "ry")):
        if f[y] > thr:
            keys.add(side + "_UP")
        if f[y] < -thr:
            keys.add(side + "_DOWN")
        if f[x] > thr:
            keys.add(side + "_RIGHT")
        if f[x] < -thr:
            keys.add(side + "_LEFT")
    return keys, f


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("log")
    ap.add_argument("--from", dest="t0", type=float, default=0.0, help="first second of the log to keep")
    ap.add_argument("--to", dest="t1", type=float, default=1e9, help="last second of the log to keep")
    ap.add_argument("--world-ms", type=float, default=None)
    ap.add_argument("--thr", type=float, default=0.5)
    ap.add_argument("--min-hold", type=float, default=0.05)
    ap.add_argument("--gap", type=float, default=0.08)
    ap.add_argument("--out")
    ap.add_argument("--quiet", action="store_true")
    a = ap.parse_args()

    # Per device, the keys held from each reading on: (time s, set of names).
    readings = {}
    dropped_vk = {}
    weak = 0.0
    last_t = {}
    last_weak = {}
    for line in open(a.log, encoding="utf-8", errors="replace"):
        p = line.split()
        if len(p) < 3:
            continue
        t, dev = int(p[0]) / 1000.0, p[1]
        if p[2] == "pad":
            d = dict(x.split("=", 1) for x in p[3:])
            keys, f = pad_keys(d, a.thr)
            # analog detail lost: time with a stick between 0.2 and thr (the player cannot hold a half tilt)
            w = any(0.2 < abs(f[k]) <= a.thr for k in ("lx", "ly", "rx", "ry"))
            if last_weak.get(dev):
                weak += t - last_t[dev]
            last_weak[dev], last_t[dev] = w, t
        elif p[2] == "keys":
            vks = [int(v) for v in re.findall(r"\d+", " ".join(p[3:]))]
            keys = set()
            for vk in vks:
                if 0x30 <= vk <= 0x39 or 0x41 <= vk <= 0x5A:
                    keys.add(chr(vk))
                else:
                    dropped_vk[vk] = dropped_vk.get(vk, 0) + 1
        else:
            continue
        readings.setdefault(dev, []).append((t, keys))

    # Intervals per key: held while any device holds it.
    events = sorted((t, dev, keys) for dev, rs in readings.items() for t, keys in rs)
    held_by = {}
    current = {}
    intervals = []
    for t, dev, keys in events:
        held_by[dev] = keys
        now = set().union(*held_by.values())
        for k in now - current.keys():
            current[k] = t
        for k in set(current) - now:
            intervals.append((current.pop(k), t, k))
    end = events[-1][0] if events else 0.0
    for k, s in current.items():
        intervals.append((s, end, k))

    # Bridge short releases, lengthen short presses, clip to the window.
    intervals.sort(key=lambda x: (x[2], x[0]))
    merged = []
    for s, e, k in intervals:
        if merged and merged[-1][2] == k and s - merged[-1][1] < a.gap:
            merged[-1] = (merged[-1][0], max(e, merged[-1][1]), k)
        else:
            merged.append((s, e, k))
    out = []
    for s, e, k in sorted(merged):
        if e < a.t0 or s > a.t1:
            continue
        s2, e2 = max(s, a.t0), min(e, a.t1)
        hold = max(e2 - s2, a.min_hold)
        if a.world_ms is not None:
            at = s2 - a.world_ms / 1000.0
            if at < 0:
                continue
            out.append(f"w{at:.2f}+{hold:.2f}:{k}")
        else:
            out.append(f"{s2:.2f}+{hold:.2f}:{k}")
    text = ",".join(out)
    if a.out:
        with open(a.out, "w", encoding="utf-8") as f:
            f.write(text + "\n")
    else:
        print(text)
    if not a.quiet:
        counts = {}
        for s, e, k in merged:
            counts[k] = counts.get(k, 0) + 1
        print(f"# {len(out)} entries, {len(text)} characters"
              f"{' (OVER the 32,767-character environment limit: split with --from/--to or use a keys file)' if len(text) > ENV_MAX else ''}",
              file=sys.stderr)
        print("# presses per key: " + " ".join(f"{k}={v}" for k, v in sorted(counts.items())), file=sys.stderr)
        print(f"# analog detail lost: {weak:.1f} s of stick between 0.2 and {a.thr}; "
              f"dropped keyboard keys (vk: count): {dropped_vk}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
