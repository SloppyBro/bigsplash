"""For each of OUR frames, find the best console still; build full-size pairs. usage: rev_sheet.py out run_dir label still_glob frames..."""
import sys, os, glob
import numpy as np
from PIL import Image, ImageDraw, ImageFont
out, run_dir, label, sg = sys.argv[1:5]; ours = [int(x) for x in sys.argv[5:]]
def thumb(p):
    a = np.asarray(Image.open(p).convert('RGB').resize((64, 36), Image.BILINEAR), dtype=np.float32)
    a = a - a.mean(axis=(0, 1)); n = np.linalg.norm(a); return a / n if n else a
stills = sorted(glob.glob(sg), key=lambda p: float(os.path.basename(p)[2:-4]))
st = {p: thumb(p) for p in stills}
try: font = ImageFont.truetype('arial.ttf', 28)
except OSError: font = ImageFont.load_default()
rows = []
for f in ours:
    p = os.path.join(run_dir, f'frame-{f}.png'); t = thumb(p)
    est = 1062 + (f - 3376) * 30.0 / 528
    cand = [s for s in stills if abs(float(os.path.basename(s)[2:-4]) - est) <= float(os.environ.get("WIN", 999))] or stills
    best = max(cand, key=lambda s: float((st[s] * t).sum())); sc = float((st[best] * t).sum())
    rows.append((f, p, best, sc)); print(f, os.path.basename(best), round(sc, 3))
per = int(os.environ.get('PER', 7))
for k in range(0, len(rows), per):
    part = rows[k:k + per]
    sheet = Image.new('RGB', (3840, 1120 * len(part)), (16, 16, 16)); d = ImageDraw.Draw(sheet)
    for i, (f, p, best, sc) in enumerate(part):
        y = i * 1120; sec = float(os.path.basename(best)[2:-4])
        d.text((10, y + 6), f'Xbox console  {int(sec)//60}:{sec%60:04.1f}', fill=(255, 255, 255), font=font)
        d.text((1930, y + 6), f'ours: {label} frame {f} (captured 960x540, shown 2x)  match {sc:.2f}', fill=(255, 255, 255), font=font)
        sheet.paste(Image.open(best).convert('RGB').resize((1920, 1080)), (0, y + 40))
        sheet.paste(Image.open(p).convert('RGB').resize((1920, 1080), Image.NEAREST), (1920, y + 40))
    sheet.save(out.replace('.jpg', f'_{k // per + 1}.jpg'), quality=93)
print(len(rows))
