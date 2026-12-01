"""blink.py run...: over saved frames f1400-f7400, bottom-right quadrant mean luma; a blink = consecutive deltas of
opposite sign both above 1.5 luma with the frames <=16 apart and no cut (whole-frame change < 12). Reports blinks per
100 saved frames and mean |delta| without cuts."""
import glob, re, sys
from PIL import Image
import numpy as np
for run in sys.argv[1:]:
    d = f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
    fr = sorted(int(re.search(r'frame-(\d+)\.png', p).group(1)) for p in glob.glob(d + '/frame-*.png'))
    import os; hi = int(os.environ.get("HI", "7400")); fr = [f for f in fr if 1400 <= f <= hi]
    q, w = [], []
    for f in fr:
        a = np.asarray(Image.open(f'{d}/frame-{f}.png').convert('L').resize((240, 135)), dtype=np.float32)
        q.append(a[67:120, 120:].mean()); w.append(a)
    deltas = []
    for i in range(1, len(fr)):
        cut = np.abs(w[i] - w[i - 1]).mean() >= 12 or fr[i] - fr[i - 1] > 16
        deltas.append(None if cut else q[i] - q[i - 1])
    blinks = sum(1 for a, b in zip(deltas, deltas[1:]) if a is not None and b is not None and abs(a) > 1.5 and abs(b) > 1.5 and a * b < 0)
    ok = [abs(x) for x in deltas if x is not None] or [0.0]
    print(f'{run}: frames {len(fr)} blinks {blinks} ({100*blinks/max(1,len(fr)):.1f}/100) mean|d| {np.mean(ok):.2f} p90 {np.percentile(ok,90):.2f}')
