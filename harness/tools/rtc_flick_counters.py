"""rtcf_read.py run : rtcf counters (VICTORY_RTC_FLICK) per saved-frame step. For each pair of consecutive saved frames
of the same shot (corr >= 0.7), the counters summed over the frames between them; then the mean of each counter over
steps with |luma step| >= 5 ("flip steps") vs < 2 ("quiet"), and the run's flips (flk.py rule)."""
import glob, re, sys, collections
from PIL import Image
import numpy as np
run = sys.argv[1]
log = open(f'%USERPROFILE%/gta/ext/vg6_{run}.log', errors='replace').read().splitlines()
per = {}
for l in log:
    if ' rtcf frame=' not in l:
        continue
    kv = dict(re.findall(r'(\w+)=(\d+)', l[l.index('rtcf'):]))
    per[int(kv.pop('frame'))] = {k: int(v) for k, v in kv.items()}
print(run, 'rtcf lines', len(per), 'frames', min(per, default=0), max(per, default=0))
d = f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
ms = (re.search(r'frame-(\d+)\.png$', p) for p in glob.glob(d + '/frame-*.png'))
fr = [f for f in sorted(int(m.group(1)) for m in ms if m) if per and min(per) <= f <= max(per)]
def rank(a):
    r = np.empty(a.size); r[a.ravel().argsort()] = np.arange(a.size); return (r - r.mean()) / r.std()
L, R = [], []
for f in fr:
    a = np.asarray(Image.open(f'{d}/frame-{f}.png').convert('L').resize((96, 54)), dtype=np.float32)[7:47]
    L.append(a.mean()); R.append(rank(a))
groups = {'flip': collections.defaultdict(list), 'quiet': collections.defaultdict(list)}
steps = []
for i in range(1, len(fr)):
    if fr[i] - fr[i - 1] > 16 or float((R[i] * R[i - 1]).mean()) < 0.7:
        steps.append(None); continue
    s = L[i] - L[i - 1]; steps.append(s)
    g = 'flip' if abs(s) >= 5 else ('quiet' if abs(s) < 2 else None)
    if not g:
        continue
    tot = collections.Counter()
    for f in range(fr[i - 1] + 1, fr[i] + 1):
        tot.update(per.get(f, {}))
    for k, v in tot.items():
        groups[g][k].append(v)
flips = [fr[i + 1] for i in range(1, len(steps)) if steps[i] is not None and steps[i - 1] is not None
         and abs(steps[i]) >= 5 and abs(steps[i - 1]) >= 5 and steps[i] * steps[i - 1] < 0]
print('flips', len(flips), flips[:20])
keys = sorted(set(groups['flip']) | set(groups['quiet']))
print(f'{"counter":16s} {"flip":>10s} {"quiet":>10s}   (sum over the 8 frames of a step; n flip {len(groups["flip"].get("reads", []))}, quiet {len(groups["quiet"].get("reads", []))})')
for k in keys:
    a, b = groups['flip'].get(k, []), groups['quiet'].get(k, [])
    print(f'{k:16s} {np.mean(a) if a else float("nan"):10.1f} {np.mean(b) if b else float("nan"):10.1f}')
