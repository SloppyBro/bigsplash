"""Per world time (s from the first bind of f22a76fc): the 'rt limit' line (VICTORY_LIMIT_COUNT samples, local/landorder):
waves at the limit (readers), samples, classes, loops; plus 'rt walks' readers lanes/f.
usage: rt_limit.py <log> [--loops] [--from S] [--to S]"""
import re, sys
from datetime import datetime

log = sys.argv[1]
show_loops = '--loops' in sys.argv
lo = float(sys.argv[sys.argv.index('--from') + 1]) if '--from' in sys.argv else -1e9
hi = float(sys.argv[sys.argv.index('--to') + 1]) if '--to' in sys.argv else 1e9
t0 = None
for line in open(log, encoding='utf-8', errors='replace'):
    if t0 is None and 'first bind' in line and 'f22a76fcb967ee59' in line:
        t0 = datetime.fromisoformat(line[:26])
    if t0 is None or not line[:4].isdigit():
        continue
    w = (datetime.fromisoformat(line[:26]) - t0).total_seconds()
    if not (lo <= w <= hi):
        continue
    if 'rt walks:' in line:
        m = re.search(r'readers ([\d.]+)', line)
        print(f'w+{w:5.0f} walks readers lanes/f {m.group(1) if m else "-"}')
    elif 'rt limit:' in line:
        m = re.search(r'readers (\d+) builders (\d+); samples (\d+) / (\d+): ([^;]*);', line)
        if not m:
            continue
        print(f'w+{w:5.0f} limit waves {m.group(1)} samples {m.group(3)}: {m.group(5)}')
        if show_loops:
            m = re.search(r'loops: \[([^\]]*)\]', line)
            if m and m.group(1):
                print('         loops: ' + m.group(1))
            m = re.search(r'structures: \[([^\]]*)\]', line)
            if m and m.group(1):
                print('         structures: ' + m.group(1))
    elif 'rt limit sample' in line and show_loops:
        print('         ' + line[line.index('rt limit sample'):].strip())
