"""The lead's table: python table.py <label>..."""
import re, sys, os, statistics, datetime
sys.path.insert(0, os.path.dirname(__file__))
from win import world_t, ts, EXT, H, WINS

def judge(label):
    base = re.sub(r'\d+$', '', label)
    for l in open(os.path.join(H, 'test_out', f'try_{base}.txt'), errors='replace'):
        if l.startswith(f'JUDGE {label} '):
            ms = re.search(r'\| ([\d.]+) ms/f', l).group(1)
            m = re.search(r'p50 ([\d.]+) p99 ([\d.]+) worst ([\d.]+) ms, 1% low ([\d.]+) fps, >50ms (\d+) >100ms (\d+)', l)
            return ms, m.groups()
    return None, None

print('label | judge ms/f p50 p99 1%low >100 | per window (0-95 / 95-215 / 215-280): mean, sd, >100, cap+settle-most ms/f, flip-wait ms/f, no-copy readers at cap /f | longest sync settle ms')
for label in sys.argv[1:]:
    lines = open(os.path.join(EXT, f'vg6_{label}.log'), errors='replace').read().splitlines()
    st, w = world_t(label, lines)
    w0 = st + datetime.timedelta(seconds=w)
    acc = {x: {'ft': [], 'cap': [], 'flip': [], 'ro': []} for x in WINS}
    longest = 0.0
    for l in lines:
        t = ts(l)
        if not t:
            continue
        rel = (t - w0).total_seconds()
        win = next((x for x in WINS if x[0] <= rel < x[1]), None)
        if 'by who asked' in l:
            for v in re.findall(r'stood ([\d.]+) ms', l):
                calls = re.findall(r'([\d.]+) calls [\d.]+ stood ' + re.escape(v), l)
                longest = max(longest, float(v) / max(float(calls[0]), 0.01) if calls else float(v))
        if not win:
            continue
        a = acc[win]
        if 'frame times (VICTORY_FRAME_HIST)' in l:
            m = re.search(r'times ([\d.,]+)', l)
            if m:
                a['ft'] += [float(x) for x in m.group(1).split(',') if x]
        elif 'waited for flights, per frame:' in l:
            m = re.search(r'([\d.]+) ms in ([\d.]+) waits for lists in the air', l)
            if m:
                a['cap'].append(float(m.group(1)))
        elif 'frame pacing per frame' in l:
            m = re.search(r'flip waits [\d.]+ \(([\d.]+) ms', l)
            if m:
                a['flip'].append(float(m.group(1)))
        elif 'title memory by address:' in l and 'per frame' in l:
            m = re.search(r'\(([\d.]+) by programs that only read\)', l)
            if m:
                a['ro'].append(float(m.group(1)))
    ms, j = judge(label)
    cells = []
    for x in WINS:
        a = acc[x]
        ft = a['ft']
        mn = lambda v: f'{statistics.mean(v):.1f}' if v else '-'
        cells.append(f"{mn(ft)} sd {statistics.pstdev(ft):.0f} >100 {sum(v > 100 for v in ft)} cap {mn(a['cap'])} flip {mn(a['flip'])} ro {mn(a['ro'])}" if ft else '-')
    jj = f'{ms} {j[0]} {j[1]} {j[3]} {j[5]}' if j else '-'
    print(f'{label} | {jj} | ' + ' / '.join(cells) + f' | {longest:.0f}')
