import re, sys, collections
# usage: python logscan_range.py <lo hex> <hi hex> <log...>: title copies, xmem page copies, page aliases and
# merges over [lo, hi) in run logs (dataflow lane, 2026-11-25)
LO, HI = int(sys.argv[1], 16), int(sys.argv[2], 16)
PAGE = LO & ~0xffff
sys.argv[1:] = sys.argv[3:]
num = lambda s: int(s, 16) if s.startswith('0x') else int(s)
pat_copy = re.compile(r'title buffer copy to=(\S+) from=(\S+) len=(\S+) frame=(\d+)')
pat_xmem = re.compile(r'page mapping copy to=(\S+) from=(\S+) len=(\S+)')
pat_alias = re.compile(r'merge page aliases page=(\S+) views=(\d+) others="([^"]*)"')
pat_merge = re.compile(r'merge into title memory at=(\S+) end=(\S+) len=(\d+) frame=(\d+) head="([^"]*)"')
for f in sys.argv[1:]:
    c = collections.Counter(); ex = collections.defaultdict(list)
    for line in open(f, errors='replace'):
        m = pat_copy.search(line)
        if m:
            to, fr, n = num(m[1]), num(m[2]), num(m[3])
            c['copies'] += 1
            if to < HI and LO < to + n:
                c['copy INTO args'] += 1; ex['copy INTO args'].append(line.strip()[28:220])
            if fr < HI and LO < fr + n:
                c['copy FROM args'] += 1; ex['copy FROM args'].append(line.strip()[28:220])
            continue
        m = pat_xmem.search(line)
        if m:
            to, fr, n = num(m[1]), num(m[2]), num(m[3])
            if to < HI and LO < to + n:
                c['xmem INTO'] += 1; ex['xmem INTO'].append(line.strip()[28:200])
            if fr < HI and LO < fr + n:
                c['xmem FROM'] += 1; ex['xmem FROM'].append(line.strip()[28:200])
            continue
        m = pat_alias.search(line)
        if m:
            p = num(m[1]); others = [num(x) for x in m[3].split()]
            if p == PAGE or PAGE in others:
                c['alias'] += 1; ex['alias'].append(line.strip()[28:200])
            continue
        m = pat_merge.search(line)
        if m:
            a, e = num(m[1]), num(m[2])
            if a < HI and LO < e:
                c['merge'] += 1; ex['merge'].append(line.strip()[28:230])
    print('==', f, dict(c))
    for k, v in ex.items():
        seen = set()
        for l in v:
            key = re.sub(r'frame=\d+', '', l)[:150]
            if key in seen: continue
            seen.add(key); print('  ', k, '|', l)
            if len(seen) >= 4: break
