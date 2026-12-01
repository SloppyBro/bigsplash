"""BET 3 report for one or more runs: settle, fetch (JUDGE), submissions and settles per frame,
ms the submit thread waited in settles, relay fetch wait, card idle (median of long-frame lines).
Usage: python -I bet3.py <label> [<label> ...]   (labels as in ext/vg6_<label>.log / test_out/try_*.txt)"""
import re, sys, os, statistics, glob
EXT = r'%USERPROFILE%\gta\ext'
OUT = r'%USERPROFILE%\gta\harness\test_out'

def judge(label):
    # The newest judge line of that label (labels get reused).
    best = (0, '')
    for f in glob.glob(os.path.join(OUT, 'try_*.txt')):
        t = os.path.getmtime(f)
        for line in open(f, encoding='utf8', errors='replace'):
            if line.startswith('JUDGE ' + label + ' ') and t >= best[0]:
                best = (t, line)
    return best[1]

def num(pat, s):
    m = re.search(pat, s)
    return float(m.group(1)) if m else float('nan')

def med(xs):
    xs = [x for x in xs if x == x]
    return statistics.median(xs) if xs else float('nan')

print(f'{"run":14} {"ms/f":>6} {"prep":>5} {"settle":>6} {"fetch":>5} {"gpu":>5} {"subm/f":>6} {"settles/f":>9} {"settle-wait":>11} {"relay-fetch":>11} {"card-idle":>9}')
for label in sys.argv[1:]:
    j = judge(label)
    log = os.path.join(EXT, f'vg6_{label}.log')
    lines = open(log, encoding='utf8', errors='replace').read().splitlines() if os.path.exists(log) else []
    sub = [l for l in lines if 'submissions sent ahead per frame' in l][-20:]
    rel = [l for l in lines if 'the relay per frame' in l][-20:]
    idle = [l for l in lines if 'card: idle' in l][-40:]
    print(f'{label:14} {num(r"\| ([0-9.]+) ms/f", j):6.1f} {num(r"prep ([0-9.]+)", j):5.1f} {num(r"settle ([0-9.]+)", j):6.1f} '
          f'{num(r"fetch ([0-9.]+)", j):5.1f} {num(r"gpu ([0-9.]+)", j):5.1f} '
          f'{med([num(r"per frame: ([0-9.]+) in", l) for l in sub]):6.1f} {med([num(r" in ([0-9.]+) settles", l) for l in sub]):9.1f} '
          f'{med([num(r"settles[^,]*, ([0-9.]+) ms waiting", l) for l in sub]):11.1f} '
          f'{med([num(r"and ([0-9.]+) ms for fetches", l) for l in rel]):11.1f} {med([num(r"card: idle ([0-9.]+) ms", l) for l in idle]):9.1f}')
