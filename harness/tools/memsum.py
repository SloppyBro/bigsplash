"""memsum.py label... : per run log ext/vg6_<label>.log: builder fault pages/f (memory line: 'pages that had no copy'
minus 'by programs that only read', mean of the last 12 lines; also the total), packed structures (first 'N there'),
device-loss / trail lines, SIZE_ANSWER answer lines, list-trail line."""
import re, sys

for lab in sys.argv[1:]:
    p = f'%USERPROFILE%/gta/ext/vg6_{lab}.log'
    tot, rd, there = [], [], []
    flags = {'devlost': 0, 'trail_on': 0, 'answers': 0, 'tdr': 0}
    with open(p, encoding='utf-8', errors='replace') as f:
        for line in f:
            m = re.search(r'([0-9.]+) pages that had no copy \(([0-9.]+) by programs that only read\)', line)
            if m:
                tot.append(float(m.group(1))); rd.append(float(m.group(2)))
                n = re.search(r'packed structures \((\d+) there\)', line)
                if n:
                    there.append(int(n.group(1)))
            if 'list trail on' in line:
                flags['trail_on'] += 1
            if 'device removed' in line or '887A0006' in line or 'DEVICE_REMOVED' in line:
                flags['devlost'] += 1
            if 'list trail:' in line:
                flags['tdr'] += 1
            if 'SIZE_ANSWER' in line:
                flags['answers'] += 1
    t, r = tot[-12:], rd[-12:]
    b = [a - c for a, c in zip(t, r)]
    mean = lambda x: sum(x) / len(x) if x else float('nan')
    print(f'{lab}: builder(no-copy - read-only) {mean(b):.1f}/f  total no-copy {mean(t):.1f}/f  (n={len(t)})  '
          f'packed first {there[0] if there else "-"} max {max(there) if there else "-"}  '
          f'devlost-lines {flags["devlost"]} trail-report {flags["tdr"]} trail_on {flags["trail_on"]} '
          f'SIZE_ANSWER-lines {flags["answers"]}')
