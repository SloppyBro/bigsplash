"""rtc_sawtooth.py <run>... [-r a-b]: the office GI sawtooth, counted from `pop_luma` lines (VICTORY_POP_WATCH;
rtc lane 12-01). Per quarter (TL,TR,BL,BR): a TOOTH = a rise of >= R (default 8) over the last K (default 12)
consecutive frames, mostly monotone (>= 70 % of the steps up), followed by a one-frame drop >= D (default 8).
A clean run (wall dark, no accumulation) has ~0 teeth; a cut can make one, a flickering run makes tens.
Env: R, D, K. Prints teeth per run and the frames."""
import re, sys, os
args = [a for a in sys.argv[1:] if not a.startswith('-r')]
rng = next((a[2:] or None for a in sys.argv[1:] if a.startswith('-r')), None)
a, b = (int(x) for x in (rng or '1300-3400').split('-'))
R, D, K = float(os.environ.get('R', 8)), float(os.environ.get('D', 8)), int(os.environ.get('K', 12))
pat = re.compile(r'pop_luma f=(\d+) ms=\d+ mean=[\d.]+ q=([\d.]+),([\d.]+),([\d.]+),([\d.]+)')
for run in args:
    Q = {}
    for line in open(f'%USERPROFILE%/gta/ext/vg6_{run}.log', encoding='utf-8', errors='replace'):
        m = pat.search(line)
        if m and a <= int(m.group(1)) <= b:
            Q[int(m.group(1))] = [float(m.group(i)) for i in range(2, 6)]
    fr = sorted(Q)
    teeth = []
    for i in range(K + 1, len(fr)):
        f = fr[i]
        if f - fr[i - 1] > 2 or fr[i - 1] - fr[i - 1 - K] > 2 * K:
            continue
        for q in range(4):
            drop = Q[fr[i - 1]][q] - Q[f][q]
            if drop < D:
                continue
            seg = [Q[fr[j]][q] for j in range(i - 1 - K, i)]
            ups = sum(1 for x, y in zip(seg, seg[1:]) if y > x)
            if seg[-1] - seg[0] >= R and ups >= 0.7 * K:
                teeth.append((f, 'TL TR BL BR'.split()[q], round(seg[-1] - seg[0], 1), round(drop, 1)))
    frames = sorted({t[0] for t in teeth})
    print(f'{run}: pop frames {len(fr)} ({fr[0] if fr else "-"}-{fr[-1] if fr else "-"}) teeth {len(frames)}'
          + (f' at {" ".join(str(f) for f in frames[:30])}' if frames else ''))
