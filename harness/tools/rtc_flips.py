"""flk.py [LO=1300 HI=3400] run... : light flips on a held shot. For consecutive saved frames (<=16 apart) whose
STRUCTURE is the same (rank correlation of 96x54 gray >= 0.85: same shot, no cut) count the frames whose mean luma
moves by >= T (default 12) and the sign flips (A-B-A) -> 'flips'. Prints flips, steps, and the frame list (first 30)."""
import glob, os, re, sys
from PIL import Image
import numpy as np
LO, HI = int(os.environ.get('LO', 1300)), int(os.environ.get('HI', 3400))
T = float(os.environ.get('T', 12))
def rank(a):
    r = np.empty(a.size); r[a.ravel().argsort()] = np.arange(a.size); return (r - r.mean()) / r.std()
for run in sys.argv[1:]:
    d = f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
    ms = (re.search(r'frame-(\d+)\.png$', p) for p in glob.glob(d + '/frame-*.png'))
    fr = sorted(int(m.group(1)) for m in ms if m)
    fr = [f for f in fr if LO <= f <= HI]
    L, R = [], []
    for f in fr:
        a = np.asarray(Image.open(f'{d}/frame-{f}.png').convert('L').resize((96, 54)), dtype=np.float32)
        a = a[7:47]  # picture rows (letterbox off)
        L.append(a.mean()); R.append(rank(a))
    steps = []
    for i in range(1, len(fr)):
        same = fr[i] - fr[i - 1] <= 16 and float((R[i] * R[i - 1]).mean()) >= float(os.environ.get("C", 0.85))
        steps.append(L[i] - L[i - 1] if same else None)
    big = [(fr[i + 1], s) for i, s in enumerate(steps) if s is not None and abs(s) >= T]
    flips = [fr[i + 1] for i in range(1, len(steps)) if steps[i] is not None and steps[i - 1] is not None
             and abs(steps[i]) >= T and abs(steps[i - 1]) >= T and steps[i] * steps[i - 1] < 0]
    print(f'{run}: frames {len(fr)} steps>={T:g} {len(big)} flips {len(flips)} | {" ".join(map(str, flips[:30]))}', flush=True)
