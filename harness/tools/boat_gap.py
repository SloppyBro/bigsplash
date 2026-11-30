"""boat_gap.py [--sheet out.jpg] run... : the white load gap before the boat cutscene (play lane 11-30; the xmem lane's
method in a tool). Saved frames by file time; the gap = from the first frame of the white screen (picture-rows mean
luma > 200, f2500..f9000, lasting >= 1 s) to the first frame after it that is not white (< 170). Console ~0.5 s.
--sheet: the 4 frames before, the white run's ends and the 6 frames after, per run, to check by eye that the first
frame after the white is the boat (underwater) shot."""
import glob, os, re, sys
from PIL import Image, ImageDraw
import numpy as np

args = sys.argv[1:]
sheet = None
if args and args[0] == '--sheet':
    sheet, args = args[1], args[2:]
rows = []
for run in args:
    d = f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
    fr = sorted(int(re.search(r'frame-(\d+)\.png', p).group(1)) for p in glob.glob(d + '/frame-*.png'))
    fr = [f for f in fr if 2500 <= f <= 9000]
    t = {f: os.path.getmtime(f'{d}/frame-{f}.png') for f in fr}
    lum = {}

    def L(f):
        if f not in lum:
            a = np.asarray(Image.open(f'{d}/frame-{f}.png').convert('L').resize((240, 135)), dtype=np.float32)
            lum[f] = float(a[15:120].mean())
        return lum[f]

    found = None
    i = 0
    while i < len(fr):
        if L(fr[i]) > 200:
            j = i
            while j + 1 < len(fr) and L(fr[j + 1]) >= 170:
                j += 1
            if j + 1 < len(fr) and t[fr[j + 1]] - t[fr[i]] >= float(os.environ.get("GAP_MIN", "1.0")):
                found = (i, j + 1)
                break
            i = j + 1
        else:
            i += 1
    if not found:
        print(f'{run}: no white gap found')
        continue
    a, b = found
    print(f'{run}: gap {t[fr[b]] - t[fr[a]]:.1f} s (white f{fr[a]} -> f{fr[b]} luma {L(fr[b]):.0f}; '
          f'{b - a} saved frames white)')
    rows.append((run, d, [fr[k] for k in range(max(0, a - 2), min(len(fr), b + 6))], fr[a], fr[b]))
if sheet and rows:
    W, H = 192, 108
    n = max(len(r[2]) for r in rows)
    s = Image.new('RGB', (W * n, H * len(rows)))
    for y, (run, d, fs, fa, fb) in enumerate(rows):
        for x, f in enumerate(fs):
            im = Image.open(f'{d}/frame-{f}.png').convert('RGB').resize((W, H))
            ImageDraw.Draw(im).text((3, 3), f'{run} f{f}' + (' <' if f == fb else ''), fill=(255, 255, 0))
            s.paste(im, (x * W, y * H))
    s.save(sheet, quality=80)
