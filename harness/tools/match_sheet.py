"""Match console stills to a run's frames and build a full-size comparison sheet.
usage: match_sheet.py <out.jpg> <run_dir> <run_label> <still> [<still> ...]
For each console still, finds the run frame with the best match (thumbnail correlation on gray + color),
searching frames in order and keeping the match monotonic in time. Output rows: console (native) | ours (native)."""
import sys, os, re
import numpy as np
from PIL import Image, ImageDraw, ImageFont

out, run_dir, label = sys.argv[1], sys.argv[2], sys.argv[3]
stills = sys.argv[4:]
frames = sorted(int(m.group(1)) for f in os.listdir(run_dir) if (m := re.fullmatch(r'frame-(\d+)\.png', f)))
frames = [f for f in frames if int(os.environ.get('MINF', 0)) <= f <= int(os.environ.get('MAXF', 10**9))]

def thumb(path):
    im = Image.open(path).convert('RGB').resize((64, 36), Image.BILINEAR)
    a = np.asarray(im, dtype=np.float32)
    a = a - a.mean(axis=(0, 1))
    n = np.linalg.norm(a)
    return a / n if n else a

ft = {f: thumb(os.path.join(run_dir, f'frame-{f}.png')) for f in frames}
font = None
try:
    font = ImageFont.truetype('arial.ttf', 28)
except OSError:
    font = ImageFont.load_default()

rows = []
last = 0
prev = None
for s in stills:
    st = thumb(s)
    if prev is not None and float((prev * st).sum()) > float(os.environ.get('DEDUP', 2)):
        continue
    prev = st
    cands = [f for f in frames if f >= last] or frames
    best = max(cands, key=lambda f: float((ft[f] * st).sum()))
    score = float((ft[best] * st).sum())
    last = best
    c = Image.open(s).convert('RGB')
    o = Image.open(os.path.join(run_dir, f'frame-{best}.png')).convert('RGB')
    rows.append((s, c, best, o, score))
    print(os.path.basename(s), '->', best, round(score, 3))

W = 1920 + 1920
H = sum(1080 + 40 for _ in rows)
sheet = Image.new('RGB', (W, H), (16, 16, 16))
y = 0
for s, c, best, o, score in rows:
    d = ImageDraw.Draw(sheet)
    d.text((10, y + 6), f'Xbox console  {os.path.basename(s)}', fill=(255, 255, 255), font=font)
    d.text((1930, y + 6), f'ours: {label} frame {best} (native {o.width}x{o.height}, shown 2x)  match {score:.2f}',
           fill=(255, 255, 255), font=font)
    sheet.paste(c.resize((1920, 1080)) if c.size != (1920, 1080) else c, (0, y + 40))
    sheet.paste(o.resize((1920, 1080), Image.NEAREST), (1920, y + 40))
    y += 1080 + 40
per = int(os.environ.get('PER', 99))
for k in range(0, len(rows), per):
    part = sheet.crop((0, k*1120, W, min(len(rows), k+per)*1120))
    part.save(out.replace('.jpg', f'_{k//per+1}.jpg'), quality=93)
print(len(rows), 'rows')
print(out, sheet.size)
