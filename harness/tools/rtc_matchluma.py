"""rtc_matchluma.py [--sheet out.jpg] [--refs v_996,v_1002,...] run... : office luma on MATCHING SHOTS (play lane 11-30).
rtc_officeluma.py averages fixed frames f1650-3100, which land on other shots in fast runs (rcw4, rbq3 read 60-65).
Here each console still (ext/shots/refvid/save1129, default the counselor shots v_996..v_1056) is matched to the run
frame f900-4500 most like it by structure (gray 96x40 of the picture rows as pixel ranks, then correlated: a
monotonic change of brightness does not move the match); the luma of the matched frame's picture rows is compared with
the console still's. Prints per run: per still the frame, its correlation and luma vs console; then the mean of
the matched pairs (only correlation >= MINR) and the ratio run/console. --sheet: console | matched frame per still,
for the eye (a low correlation is a wrong match: check it)."""
import glob, re, sys
from PIL import Image, ImageDraw
import numpy as np

RUNS = '%USERPROFILE%/gta/ext/shots/vg6_{}'
REF = '%USERPROFILE%/gta/ext/shots/refvid/save1129'
MINR = 0.6
# Run frames searched (env MATCH_LO/MATCH_HI; e.g. the boat shots v_1092..v_1224: MATCH_LO=3800 MATCH_HI=9000).
import os
FLO, FHI = int(os.environ.get('MATCH_LO', 900)), int(os.environ.get('MATCH_HI', 4500))
args = sys.argv[1:]
sheet = refs = None
while args and args[0].startswith('--'):
    if args[0] == '--sheet':
        sheet, args = args[1], args[2:]
    elif args[0] == '--refs':
        refs, args = args[1].split(','), args[2:]
if refs is None:
    refs = [f'v_{n}' for n in range(996, 1057, 6)]


def picture(path):
    """Gray picture rows (letterbox off: rows 11%..89%), as float."""
    a = np.asarray(Image.open(path).convert('L'), dtype=np.float32)
    h = a.shape[0]
    return a[int(h * .11):int(h * .89)]


def key(a):
    im = Image.fromarray(a.astype(np.uint8)).resize((96, 40), Image.BILINEAR)
    k = np.asarray(im, dtype=np.float32)
    # Ranks, not levels: an overbright frame (any monotonic change of levels) keeps its match.
    k = np.argsort(np.argsort(k, axis=None)).reshape(k.shape).astype(np.float32)
    k = k - k.mean()
    return k / (np.linalg.norm(k) + 1e-6)


cons = {r: picture(f'{REF}/{r}.png') for r in refs}
ckeys = {r: key(a) for r, a in cons.items()}
tiles = []
for run in args:
    d = RUNS.format(run)
    fr = sorted(int(re.search(r'frame-(\d+)\.png', p).group(1)) for p in glob.glob(d + '/frame-*.png'))
    fr = [f for f in fr if FLO <= f <= FHI]
    if not fr:
        print(run, 'no frames')
        continue
    pics = {f: picture(f'{d}/frame-{f}.png') for f in fr}
    keys = np.stack([key(pics[f]) for f in fr])
    rows, ours, theirs = [], [], []
    # The stills are in time order: frames picked in order too (best sum of correlations, each frame at or after
    # the last one's), so one shot that looks like another can not pull a match out of place.
    C = np.stack([(keys * ckeys[r]).sum(axis=(1, 2)) for r in refs])
    best, back = C[0].copy(), []
    for i in range(1, len(refs)):
        j = np.maximum.accumulate(best)
        arg = np.zeros(len(fr), dtype=int)
        m = 0
        for k in range(len(fr)):
            if best[k] > best[m]:
                m = k
            arg[k] = m
        back.append(arg)
        best = C[i] + j
    picks = [int(best.argmax())]
    for arg in reversed(back):
        picks.append(int(arg[picks[-1]]))
    picks.reverse()
    for r, i in zip(refs, picks):
        f, corr = fr[i], float(C[refs.index(r), i])
        lo, lc = float(pics[f].mean()), float(cons[r].mean())
        rows.append(f'{r}->f{f} r{corr:.2f} {lo:.1f}/{lc:.1f}')
        if corr >= MINR:
            ours.append(lo)
            theirs.append(lc)
        tiles.append((run, r, f, corr, lo, lc, cons[r], pics[f]))
    n = len(ours)
    if n:
        print(f'{run}: matched {n}/{len(refs)} luma run {np.mean(ours):.1f} console {np.mean(theirs):.1f} '
              f'ratio {np.mean(ours) / np.mean(theirs):.2f}, median of pairs {np.median([o / t for o, t in zip(ours, theirs)]):.2f} '
              f'(per pair max {max(o / t for o, t in zip(ours, theirs)):.2f})')
    else:
        print(f'{run}: no match >= {MINR}')
    print('   ' + ' | '.join(rows))

if sheet and tiles:
    W, H = 240, 104
    s = Image.new('RGB', (2 * W * 4, H * ((len(tiles) + 3) // 4)))
    for i, (run, r, f, corr, lo, lc, ca, ra) in enumerate(tiles):
        x, y = (i % 4) * 2 * W, (i // 4) * H
        for j, (a, t) in enumerate(((ca, f'{r} {lc:.0f}'), (ra, f'{run} f{f} r{corr:.2f} {lo:.0f}'))):
            im = Image.fromarray(a.astype(np.uint8)).convert('RGB').resize((W, H))
            ImageDraw.Draw(im).text((3, 3), t, fill=(255, 255, 0))
            s.paste(im, (x + j * W, y))
    s.save(sheet, quality=80)
