"""Side-by-side frames at world+N s (by file time from the first world frame): wsheet.py out.jpg secs,secs label1 label2 ..."""
import os, re, sys
from PIL import Image
out, secs, labels = sys.argv[1], [float(x) for x in sys.argv[2].split(',')], sys.argv[3:]
cols = []
for lab in labels:
    d = rf'%USERPROFILE%\gta\ext\shots\vg6_{lab}'
    fr = sorted((int(re.search(r'(\d+)', f).group(1)), os.path.getmtime(os.path.join(d, f)), f) for f in os.listdir(d) if f.startswith('frame-'))
    w0 = next((t for n, t, f in fr if n >= 1010), fr[0][1])
    col = []
    for s in secs:
        n, t, f = min(fr, key=lambda x: abs(x[1] - (w0 + s)))
        im = Image.open(os.path.join(d, f)).convert('RGB')
        im.thumbnail((640, 360))
        col.append((im, f'{lab} {f} w+{t - w0:.0f}'))
    cols.append(col)
W, Hh = 640, 360
sheet = Image.new('RGB', (W * len(cols), Hh * len(secs)))
from PIL import ImageDraw
dr = ImageDraw.Draw(sheet)
for i, col in enumerate(cols):
    for j, (im, txt) in enumerate(col):
        sheet.paste(im, (i * W, j * Hh))
        dr.text((i * W + 5, j * Hh + 5), txt, fill=(255, 255, 0))
sheet.save(out, quality=85)
print(out)
