#!/usr/bin/env python3
"""The log lines of the switches that became defaults on local/cg-defaults (switches lane, 11-30), per run log.

usage: switches_loglines.py <label or ext/vg6_<label>.log> ...
Per run: the value or count of each feature's line, so a smoke with a minimal env can be set beside a play-rt8 run
with the full launcher env (brlc4, psbr_menu_fg1). "-" = the line never came. Packed = "packed structures (N there)":
first and largest. Switches without a line of their own (CARD_AWAKE, RELAY_COPY, INDIRECT_WINDOW/BATCH, MAP_THREADS,
PLACED_ORDER) are not listed: their defaults are checked by reading the code (SWITCHES.md).
"""
import os
import re
import sys

EXT = "%USERPROFILE%/gta/ext"
# name -> (regex, what): "v" first group of the first match, "n" number of matches, "last" first group of the last.
LINES = {
    "ARENAS_MB": (r"address room for memory by address reserved \(VICTORY_ARENAS_MB\) mb=(\d+)", "v"),
    "PLACED_FILLS": (r"copied on the card at theirs \(VICTORY_PLACED_FILLS\)", "n"),
    "MAP_FAST": (r"title page mapping \(VICTORY_MAP_FAST\) level=(\d)", "v"),
    "XMEM_RT_LOW": (r"held from the start \(VICTORY_XMEM_RT_LOW\)", "n"),
    "WATCHDOG": (r"title image poked rva=0x71b6340", "n"),
    "BACKGROUND": (r"background shader work is switched off", "n"),
    "REBIND": (r"walker's bindings are set again at its bind \(VICTORY_TEX_REBIND; first one\) pass=(\w+)", "v"),
    "TEX_ARMED": (r"textures read by address get their texels there when written", "n"),
    "READER_FAULTS": (r"pages that had no copy \(([\d.]+) by programs that only read\)", "last"),
    "NO_WAIT": (r"\(VICTORY_TEXTURE_NO_WAIT=1\)", "n"),
    "REHASH": (r"VICTORY_CARD_REHASH_RUNS=1 joins them: now (\w+)", "v"),
    "JOIN_COPIES": (r"VICTORY_JOIN_COPIES=1 makes those one copy with it: now (\w+)", "v"),
    "CARD_STEPS": (r"steps done on the card instead of waiting for flights", "n"),
    "SHOW_AFTER": (r"slots shown after their texture's upload \(VICTORY_SHOW_AFTER=1\)", "n"),
    "UPLOAD_AHEAD": (r"textures uploaded ahead of the lists", "n"),
    "LEVELS": (r"level by level \(VICTORY_LEVELS_ON_DEMAND=1\) tier=\d+ on=(\w+)", "v"),
    "CARD_MIN_KB": (r"card_buffers_min_kb=(\d+)", "v"),
    "JOIN_PARTS": (r"prepared together with the one before them \(VICTORY_JOIN_PARTS\)", "n"),
}
PACKED = re.compile(r"packed structures \((\d+) there\)")


def read(arg):
    path = arg if os.path.exists(arg) else f"{EXT}/vg6_{arg}.log"
    name = os.path.basename(path)[4:-4] if os.path.basename(path).startswith("vg6_") else path
    text = [l for l in open(path, encoding="utf-8", errors="replace") if not l.startswith("vg6run")]
    return name, text


def main(args):
    if not args:
        print(__doc__)
        return 1
    runs = [read(a) for a in args]
    print("feature".ljust(14) + "".join(n[:12].rjust(13) for n, _ in runs))
    for key, (rx, how) in LINES.items():
        r = re.compile(rx)
        cells = []
        for _, lines in runs:
            hits = [m for m in (r.search(l) for l in lines) if m]
            if not hits:
                cells.append("-")
            elif how == "n":
                cells.append(str(len(hits)))
            elif how == "v":
                cells.append(hits[0].group(1))
            else:
                cells.append(hits[-1].group(1))
        print(key.ljust(14) + "".join(c.rjust(13) for c in cells))
    cells = []
    for _, lines in runs:
        p = [int(m.group(1)) for m in (PACKED.search(l) for l in lines) if m]
        cells.append(f"{p[0]}/{max(p)}" if p else "-")
    print("PACKED 1st/max".ljust(14) + "".join(c.rjust(13) for c in cells))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
