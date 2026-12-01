"""flick.py run... : bottom-right quadrant luma per saved frame in the window shot (f1960-3100), mean |delta| between
consecutive saved frames, and for live runs per side."""
import glob, re, sys
from PIL import Image
import numpy as np
def side(run, f):
    if 'rtcla' in run and 1900 <= f < 3700:
        return 'B' if ((f - 1900) // 120) % 2 == 0 else 'A'
    return '-'
for run in sys.argv[1:]:
    d = f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
    fr = sorted(int(re.search(r'frame-(\d+)\.png', p).group(1)) for p in glob.glob(d + '/frame-*.png'))
    fr = [f for f in fr if 1960 <= f <= 3100]
    lum = []
    for f in fr:
        a = np.asarray(Image.open(f'{d}/frame-{f}.png').convert('L'), dtype=np.float32)
        h, w = a.shape
        lum.append((f, a[h // 2:, w // 2:].mean()))
    if len(lum) < 3:
        print(run, 'too few'); continue
    deltas = {}
    for (f0, l0), (f1, l1) in zip(lum, lum[1:]):
        if f1 - f0 > 16: continue
        s = side(run, f1)
        if s != side(run, f0): continue
        deltas.setdefault(s, []).append(abs(l1 - l0))
    out = ' '.join(f'{s}: mean|d| {np.mean(v):.2f} p90 {np.percentile(v,90):.2f} max {np.max(v):.1f} n {len(v)}' for s, v in sorted(deltas.items()))
    print(f'{run}: frames {len(lum)} luma {np.mean([l for _, l in lum]):.1f} | {out}')
