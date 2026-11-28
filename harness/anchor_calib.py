#!/usr/bin/env python3
"""anchor_calib.py [anchor_watch file ...]: anchor_watch.py's calibration over every judged run log (look lane,
2026-11-26; the check docs/tools/runs.md describes). For each label's latest JUDGE verdict in vg6_history.txt whose log
ext/vg6_<label>.log exists, replays the log (anchor_watch --replay logic; run secs: VG6_UNTIL_CAP, 3600 with VG6_UNTIL, 340 quick, else 290) and
counts aborts per verdict. A false abort = an abort of an OK/QOK/DIFF run. With several anchor_watch files (e.g. the
installed one and a candidate .tmp) it prints both and every label whose decision differs."""
import importlib.util
import os
import re
import sys
from collections import Counter

H = os.path.dirname(os.path.abspath(__file__))
EXT = os.path.join(H, '..', 'ext')


def load(path):
    from importlib.machinery import SourceFileLoader
    name = f'aw_{abs(hash(path))}'
    spec = importlib.util.spec_from_loader(name, SourceFileLoader(name, path))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def runs():
    verdict = {}
    for l in open(os.path.join(H, 'vg6_history.txt'), encoding='utf-8', errors='replace'):
        p = l.split()
        if len(p) > 3 and p[1] == 'JUDGE':
            verdict[p[2]] = p[3]
    for label, v in sorted(verdict.items()):
        log = os.path.join(EXT, f'vg6_{label}.log')
        if os.path.exists(log):
            yield label, v, log


def main():
    files = sys.argv[1:] or [os.path.join(H, 'anchor_watch.py')]
    mods = [load(f) for f in files]
    res = {f: {} for f in files}
    for label, v, log in runs():
        head = open(log, encoding='utf-8', errors='replace').readline()
        m = re.search(r'VG6_UNTIL_CAP=(\d+)', head)
        secs = float(m.group(1)) if m else 3600.0 if 'VG6_UNTIL=' in head else 340.0 if 'VG6_QUICK_KILL' in head else 290.0
        for f, m in zip(files, mods):
            w, t, why = m.replay(log, secs)
            res[f][label] = (v, why)
    for f in files:
        aborts = Counter(v for v, why in res[f].values() if why)
        total = Counter(v for v, _ in res[f].values())
        false = [l for l, (v, why) in res[f].items() if why and v in ('OK', 'QOK', 'DIFF')]
        print(f'{os.path.basename(f)}: {len(res[f])} logs; aborts by verdict ' +
              ', '.join(f'{k} {aborts[k]}/{total[k]}' for k in sorted(total)) + f'; false aborts (OK/QOK/DIFF): {len(false)} {false}')
    if len(files) > 1:
        a, b = files[0], files[1]
        for l in sorted(res[a]):
            if bool(res[a][l][1]) != bool(res[b][l][1]):
                print(f'  differs {l} ({res[a][l][0]}): {os.path.basename(a)}: {res[a][l][1] or "no abort"} | '
                      f'{os.path.basename(b)}: {res[b][l][1] or "no abort"}')


if __name__ == '__main__':
    main()
