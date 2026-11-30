"""mapmenu.py run...: saved frames that look like the pause/map menu (navy share: B > R+15, B > G+5, 25 < B < 110,
over 45% of a 160x90 frame). Prints the hits with file times."""
import glob, os, re, sys, time
import numpy as np
from PIL import Image
for run in sys.argv[1:]:
    d = f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
    fr = sorted(int(re.search(r'frame-(\d+)\.png', p).group(1)) for p in glob.glob(d + '/frame-*.png'))
    hits = []
    for f in fr:
        a = np.asarray(Image.open(f'{d}/frame-{f}.png').convert('RGB').resize((160, 90)), dtype=np.int16)
        r, g, b = a[..., 0], a[..., 1], a[..., 2]
        s = float(((b > r + 15) & (b > g + 5) & (b > 25) & (b < 110)).mean())
        if s > 0.45:
            hits.append(f)
    t = lambda f: time.strftime('%H:%M:%S', time.localtime(os.path.getmtime(f'{d}/frame-{f}.png')))
    print(run, len(fr), 'menu-like', len(hits), hits[:12], (t(hits[0]), t(hits[-1])) if hits else '')
