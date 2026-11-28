#!/usr/bin/env python3
"""latch_detect.py <run label | shots dir> [...]: did the run's picture latch into the posterized "GIF" state (grading
pass 312:16 sampling a coarse LUT live; look lane 2026-11-27)?

Metric: unique RGB colours per 100 pixels of each saved frame (letterbox rows, max < 9, left out). Calibrated on the
window/cell views of the prologue at the saved 960x540 size:
  smooth runs (cand1, lateab1, rt11):              13-19 in the window/cell views, all run long
  latched runs (gswarm1, gs2_cell1, psmoke_9cdef211, dlsssr1): 0-3 from the onset on, never recovering
  the intro cutscene before the window (either kind): about 7
The onset is the black frame of the cutscene-to-window cut (f1783-2077 in the runs above). A plain colour count
cannot tell a latch from that scene change, so the verdict uses only frames from VIEW_FROM on (the window view,
where smooth runs sit at >= 9):
  LATCHED at fN   median of the frames from VIEW_FROM on < LATCH_MAX, and N = the first frame after which the value
                  stays < LATCH_MAX
  SMOOTH          median >= SMOOTH_MIN
  UNDECIDED       too few frames from VIEW_FROM on (MIN_FRAMES), or the median between the two limits
Exit code: 0 all decided, 1 some UNDECIDED. Prints one line per run, plus --series for the per-frame values."""
import glob
import os
import re
import sys

import cv2
import numpy as np

SHOTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'ext', 'shots')
VIEW_FROM = 2300     # first frame judged (after the cutscene-to-window cut in every run seen)
LATCH_MAX = 5.0      # colours / 100 px: latched runs 0-3
SMOOTH_MIN = 9.0     # smooth runs 13-19 in these views
MIN_FRAMES = 20


def colours_per_100px(path):
    im = cv2.imread(path)
    if im is None:
        return None
    g = im[im.max(axis=(1, 2)) > 8]
    if g.shape[0] < 16:
        return 0.0
    k = g.reshape(-1, 3).astype(np.int32)
    k = (k[:, 0] << 16) | (k[:, 1] << 8) | k[:, 2]
    return np.unique(k).size * 100 / (g.shape[0] * g.shape[1])


def judge(src, series=False):
    d = src if os.path.isdir(src) else os.path.join(SHOTS, src if src.startswith('vg6_') else 'vg6_' + src)
    fs = sorted(glob.glob(os.path.join(d, 'frame-*.png')), key=lambda p: int(re.findall(r'frame-(\d+)', p)[-1]))
    vals = []
    for i, p in enumerate(fs):
        f = int(re.findall(r'frame-(\d+)', p)[-1])
        if f >= VIEW_FROM - 600 and (f < VIEW_FROM or i % 3 == 0 or series):   # onset region dense, then 1 in 3
            v = colours_per_100px(p)
            if v is not None:
                vals.append((f, v))
    judged = [v for f, v in vals if f >= VIEW_FROM]
    name = os.path.basename(os.path.normpath(d))
    if series:
        print(name, ' '.join(f'{f}:{v:.0f}' for f, v in vals))
    if len(judged) < MIN_FRAMES:
        print(f'{name}: UNDECIDED ({len(judged)} frames from f{VIEW_FROM} on, want {MIN_FRAMES})')
        return False
    med = float(np.median(judged))
    if med < LATCH_MAX:
        onset = None
        for i, (f, v) in enumerate(vals):
            if all(w < LATCH_MAX for _, w in vals[i:]):
                onset = f
                break
        print(f'{name}: LATCHED at f{onset} (median {med:.1f} colours/100px from f{VIEW_FROM}, n={len(judged)})')
        return True
    if med >= SMOOTH_MIN:
        print(f'{name}: SMOOTH (median {med:.1f} colours/100px from f{VIEW_FROM}, n={len(judged)})')
        return True
    print(f'{name}: UNDECIDED (median {med:.1f} between {LATCH_MAX} and {SMOOTH_MIN}, n={len(judged)})')
    return False


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    if not args:
        print(__doc__)
        sys.exit(2)
    ok = all([judge(a, '--series' in sys.argv) for a in args])
    sys.exit(0 if ok else 1)


if __name__ == '__main__':
    main()
