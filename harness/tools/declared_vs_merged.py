"""Per host copy: the bytes dispatches declared their shaders write (dispatch.declared_writes:
copy, offset, bytes) against the bytes the copy-back actually merged into title memory there
(merge events: va, len) over the whole capsule. Large declared, small merged = declarations
that make fills wait / get compared for nothing. Usage: python -I declared_vs_merged.py <capsule>"""
import json, os, sys
from collections import defaultdict

def union(rs):
    out = []
    for a, b in sorted(rs):
        if out and a <= out[-1][1]:
            out[-1][1] = max(out[-1][1], b)
        else:
            out.append([a, b])
    return out

def size(rs):
    return sum(b - a for a, b in rs)

def inter(xs, ys):
    i = j = n = 0
    while i < len(xs) and j < len(ys):
        a, b = max(xs[i][0], ys[j][0]), min(xs[i][1], ys[j][1])
        n += max(0, b - a)
        if xs[i][1] < ys[j][1]: i += 1
        else: j += 1
    return n

cap = sys.argv[1]
va, clen = {}, {}
decl = defaultdict(list)
pipes = defaultdict(set)
merges = []
for line in open(os.path.join(cap, 'events.jsonl'), encoding='utf8'):
    e = json.loads(line)
    t = e.get('type')
    if t == 'copy':
        va[e['id']] = e['va']; clen[e['id']] = e['len']
    elif t == 'dispatch':
        for c, off, n in e.get('declared_writes') or []:
            decl[c].append((off, off + n))
            pipes[c].add(e['pipeline'][9:17])
    elif t == 'merge':
        merges.append((e['va'], e['va'] + e['len']))
merges = union(merges)
rows = []
for c, rs in decl.items():
    if c not in va:
        continue
    d = union([(va[c] + a, va[c] + b) for a, b in rs])
    rows.append((size(d), inter(d, merges), c, va[c], clen.get(c, 0), sorted(pipes[c])))
rows.sort(reverse=True)
td, tm = sum(r[0] for r in rows), sum(r[1] for r in rows)
print(f'{len(rows)} copies declared; declared {td / 2**20:.2f} MB (union per copy), merged inside {tm / 2**20:.2f} MB ({100 * tm / max(td, 1):.2f}%); all merges {size(merges) / 2**20:.2f} MB')
print('declared KiB  merged KiB  copy  va            len KiB  pipelines')
for dsz, m, c, v, ln, p in rows[:20]:
    print(f'{dsz >> 10:12} {m >> 10:11}  {c:4}  {v:#13x} {ln >> 10:8}  {",".join(p[:6])}{"..." if len(p) > 6 else ""}')
