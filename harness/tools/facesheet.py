"""facesheet.py out.jpg run...: per run one row: the frames most like reference shots (waitress with the baby, three
counselor shots, two Lucia shots), searched f1100-3400; 320x180 tiles labelled run/frame/correlation."""
import glob, re, sys
import numpy as np
from PIL import Image, ImageDraw
SH = '%USERPROFILE%/gta/ext/shots'
REFS = [('p9usb2', 1364), ('p9usb2', 1548), ('p9usb2', 2316), ('p9usb2', 2788), ('p9usb2', 3124), ('p9usb2', 2180)]
def key(p):
    a = np.asarray(Image.open(p).convert('L').resize((64, 36)), dtype=np.float32)
    a = np.argsort(np.argsort(a, axis=None)).astype(np.float32); a -= a.mean(); return a / (np.linalg.norm(a) + 1e-6)
rk = [key(f'{SH}/vg6_{r}/frame-{f}.png') for r, f in REFS]
out, runs = sys.argv[1], sys.argv[2:]
W, H = 320, 180
sheet = Image.new('RGB', (W * len(REFS), H * len(runs)))
for j, run in enumerate(runs):
    d = f'{SH}/vg6_{run}'
    fr = sorted(int(re.search(r'frame-(\d+)\.png', p).group(1)) for p in glob.glob(d + '/frame-*.png'))
    fr = [f for f in fr if 1100 <= f <= 3400]
    ks = np.stack([key(f'{d}/frame-{f}.png') for f in fr])
    for i, k in enumerate(rk):
        c = (ks * k).sum(axis=1); b = int(c.argmax())
        im = Image.open(f'{d}/frame-{fr[b]}.png').convert('RGB').resize((W, H))
        ImageDraw.Draw(im).text((3, 3), f'{run} f{fr[b]} r{c[b]:.2f}', fill=(255, 255, 0))
        sheet.paste(im, (i * W, j * H))
sheet.save(out)
