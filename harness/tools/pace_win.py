"""Per-window frame stats for harness runs: python win.py <label>... (log ext/vg6_<label>.log, judge test_out/try_<base>.txt)."""
import re, sys, statistics, datetime, os
EXT = r'%USERPROFILE%\gta\ext'
H = r'%USERPROFILE%\gta\harness'
WINS = [(0, 95), (95, 215), (215, 280)]

def ts(line):
    m = re.match(r'(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z', line)
    return datetime.datetime.fromisoformat(m.group(1)) if m else None

def world_t(label, lines):
    base = re.sub(r'\d+$', '', label)
    p = os.path.join(H, 'test_out', f'try_{base}.txt')
    w = None
    if os.path.exists(p):
        for l in open(p, errors='replace'):
            if l.startswith(f'JUDGE {label} '):
                m = re.search(r'world=\d+@([\d.]+)s', l)
                if m: w = float(m.group(1))
    st = None
    for l in lines[:5]:
        m = re.search(r'start=(\S+)', l)
        if m:
            st = datetime.datetime.fromisoformat(m.group(1)) - datetime.timedelta(hours=1)  # local CET -> UTC
    return st, w

def stats(ts_):
    if not ts_: return 'n=0'
    s = sorted(ts_)
    n = len(s)
    p = lambda q: s[min(n - 1, int(q * n))]
    worst1 = s[int(0.99 * n):] or [s[-1]]
    low1 = 1000.0 / statistics.mean(worst1)
    return (f'n={n} mean {statistics.mean(s):.1f} p50 {p(.5):.1f} p99 {p(.99):.1f} 1%low {low1:.1f}fps '
            f'>50 {sum(x > 50 for x in s)} >100 {sum(x > 100 for x in s)} sd {statistics.pstdev(s):.1f}')

def mean_of(vals):
    return f'{statistics.mean(vals):.2f}' if vals else '-'

if __name__ == '__main__':
 for label in sys.argv[1:]:
    lines = open(os.path.join(EXT, f'vg6_{label}.log'), errors='replace').read().splitlines()
    st, w = world_t(label, lines)
    print(f'== {label} start {st} world+0 at {w}s')
    if st is None or w is None:
        continue
    w0 = st + datetime.timedelta(seconds=w)
    buckets = {win: [] for win in WINS}
    other = {win: {'busy': [], 'cap': [], 'flights': [], 'pace': [], 'walk': []} for win in WINS}
    for l in lines:
        t = ts(l)
        if not t: continue
        rel = (t - w0).total_seconds()
        win = next((x for x in WINS if x[0] <= rel < x[1]), None)
        if not win: continue
        if 'frame times (VICTORY_FRAME_HIST)' in l:
            m = re.search(r'times ([\d.,]+)', l)
            if m: buckets[win] += [float(x) for x in m.group(1).split(',') if x]
        elif "the card's clock per frame" in l:
            m = re.search(r'card about (\d+)% busy', l)
            if m: other[win]['busy'].append(float(m.group(1)))
        elif 'waits at 256 lists in the air per frame' in l:
            v = [float(x) for x in re.findall(r'([\d.]+) ms', l)]
            other[win]['cap'].append(sum(v))
        elif 'waited for flights, per frame:' in l:
            m = re.search(r'([\d.]+) ms in ([\d.]+) waits for lists in the air', l)
            if m: other[win]['flights'].append(float(m.group(1)))
        elif 'card memory by holder (VICTORY_PROFILE)' in l:
            m = re.search(r"card's (\d+) MB in use", l); m2 = re.search(r'ours (\d+) MB', l)
            if m: other[win].setdefault('mem', []).append(float(m.group(1)))
            if m2: other[win].setdefault('ours', []).append(float(m2.group(1)))
        elif 'the passes that took the card longest per frame' in l:
            for prog in ('f22a76fc', '6d7fe774', 'b58eb3ca'):
                m = re.search(r'([\d.]+) ms x\d+ indirect dispatches \[compute ' + prog, l)
                other[win].setdefault(prog, []).append(float(m.group(1)) if m else 0.0)
        elif 'frame pacing per frame' in l:
            other[win]['pace'].append(l[l.find('frame pacing'):][:400])
    for win in WINS:
        o = other[win]
        print(f'  world+{win[0]}-{win[1]}: {stats(buckets[win])} | card busy {mean_of(o["busy"])}% | cap split sum {mean_of(o["cap"])} ms/f | lists-in-air waits {mean_of(o["flights"])} ms/f')
        print(f'    card MB in use {mean_of(o.get("mem", []))} ours {mean_of(o.get("ours", []))}; walkers ms/f f22a {mean_of(o.get("f22a76fc", []))} 6d7f {mean_of(o.get("6d7fe774", []))} b58e {mean_of(o.get("b58eb3ca", []))}')
        if o['pace']:
            print('    last pace:', o['pace'][-1])
