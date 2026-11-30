"""rtc_rainbow.py [--sheet out.jpg] run... : rainbow noise (the rtc lane's counselor face with texels by address) per
saved frame f1650-3100: the share of pixels (frame at 480x270) whose chroma changes hard from pixel to pixel (high
frequency colour noise: mean |grad| of the two opponent channels over a 3x3 > T while luma is not black).
Prints per run: frames scored, frames over the bar (and which), the score's p50/p99. --sheet: the worst 10 per run."""
import glob
import re
import sys

import numpy as np
from PIL import Image

T, BAR = 18.0, 0.075
args = sys.argv[1:]
sheet = None
if args and args[0] == '--sheet':
    sheet, args = args[1], args[2:]


def score(path):
    a = np.asarray(Image.open(path).convert('RGB').resize((480, 270)), dtype=np.float32)
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    c1, c2, y = r - g, (r + g) / 2 - b, (r + g + b) / 3
    gr = (np.abs(np.diff(c1, axis=0))[:, :-1] + np.abs(np.diff(c1, axis=1))[:-1, :] +
          np.abs(np.diff(c2, axis=0))[:, :-1] + np.abs(np.diff(c2, axis=1))[:-1, :])
    k = np.ones((3, 3)) / 9
    # 3x3 mean of the gradient.
    p = np.pad(gr, 1, mode='edge')
    m = sum(p[i:i + gr.shape[0], j:j + gr.shape[1]] * k[i, j] for i in range(3) for j in range(3))
    return float(((m > T) & (y[:-1, :-1] > 20)).mean())


tiles = []
for run in args:
    d = f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
    fr = sorted(int(re.search(r'frame-(\d+)\.png', p).group(1)) for p in glob.glob(d + '/frame-*.png'))
    fr = [f for f in fr if 1650 <= f <= 3100]
    s = [(score(f'{d}/frame-{f}.png'), f) for f in fr]
    if not s:
        print(run, 'none')
        continue
    v = np.array([x for x, _ in s])
    over = [f for x, f in s if x > BAR]
    print(f'{run}: frames {len(s)} rainbow {len(over)} {over[:12]} p50 {np.median(v):.4f} p99 {np.percentile(v, 99):.4f} max {v.max():.4f}')
    for x, f in sorted(s, reverse=True)[:10]:
        tiles.append((run, f, x))
if sheet and tiles:
    w, h = 384, 216
    rows = sorted({t[0] for t in tiles}, key=args.index)
    img = Image.new('RGB', (w * 10, h * len(rows)))
    from PIL import ImageDraw
    dr = ImageDraw.Draw(img)
    for ri, run in enumerate(rows):
        for ci, (_, f, x) in enumerate([t for t in tiles if t[0] == run]):
            img.paste(Image.open(f'%USERPROFILE%/gta/ext/shots/vg6_{run}/frame-{f}.png').convert('RGB').resize((w, h)), (ci * w, ri * h))
            dr.text((ci * w + 4, ri * h + 4), f'{run} {f} {x:.4f}', fill=(255, 255, 0))
    img.save(sheet, quality=80)
