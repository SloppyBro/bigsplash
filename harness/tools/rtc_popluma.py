"""rtc_popluma.py <run> [a-b]: per-frame picture brightness from `pop_luma` lines (VICTORY_POP_WATCH, read back
without a wait; rtc lane 12-01). Flip = a step of whole-picture mean >= T (default 5) reversed (opposite sign, >= T)
within W frames (default 16): cuts do not come back, a flipping light does. Also: the frames saved by the in-world
capture (frame-N.png on disk = a settled frame) and how many steps start on / right after one.
Env: T, W, SHOW=1 prints the series."""
import re, sys, os, glob
run = sys.argv[1]
a, b = (int(x) for x in (sys.argv[2] if len(sys.argv) > 2 else '1000-3400').split('-'))
T, W = float(os.environ.get('T', 5)), int(os.environ.get('W', 16))
pat = re.compile(r'pop_luma f=(\d+) ms=(\d+) mean=([\d.]+) q=([\d.]+),([\d.]+),([\d.]+),([\d.]+)')
L = {}
for line in open(f'%USERPROFILE%/gta/ext/vg6_{run}.log', encoding='utf-8', errors='replace'):
    m = pat.search(line)
    if m and a <= int(m.group(1)) <= b:
        L[int(m.group(1))] = float(m.group(3))
saved = set()
for p in glob.glob(f'%USERPROFILE%/gta/ext/shots/vg6_{run}/frame-*.png'):
    m = re.search(r'frame-(\d+)\.png$', p)
    if m: saved.add(int(m.group(1)))
fr = sorted(L)
steps = [(fr[i], L[fr[i]] - L[fr[i - 1]]) for i in range(1, len(fr)) if fr[i] - fr[i - 1] == 1]
big = [(f, s) for f, s in steps if abs(s) >= T]
flips = []
for k, (f, s) in enumerate(big):
    if any(0 < g - f <= W and t * s < 0 for g, t in big[k + 1:k + 6]):
        flips.append(f)
on_saved = sum(1 for f, _ in big if f in saved)
after_saved = sum(1 for f, _ in big if f - 1 in saved)
print(f'{run}: frames {len(fr)} ({fr[0] if fr else "-"}-{fr[-1] if fr else "-"}) steps>={T:g} {len(big)} flips {len(flips)} | '
      f'steps on a saved frame {on_saved}, on the frame after {after_saved}, saved frames in range {len([f for f in saved if a <= f <= b])}')
print('  flips at', ' '.join(map(str, flips[:40])))
if os.environ.get('SHOW'):
    print(' '.join(f'{f}{"*" if f in saved else ""}:{L[f]:.0f}' for f in fr))
