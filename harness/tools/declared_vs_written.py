"""Per captured dispatch: bytes the layer declared its shaders write (dispatch.declared_writes:
copy, offset, bytes) against the 64 KiB pieces of those copies that really changed between the
dispatch's 'before' and 'after' events (piece hashes). Ranks pipelines by declared-but-unchanged
bytes: the declarations that make fills/copies wait and get snapshotted for nothing.
Usage: python -I declared_vs_written.py <capsule dir>  (resident lane)"""
import json, os, sys
from collections import defaultdict

PIECE = 1 << 16
cap = sys.argv[1]
before, after, disp = {}, {}, {}
for line in open(os.path.join(cap, 'events.jsonl'), encoding='utf8'):
    e = json.loads(line)
    t = e.get('type')
    if t == 'dispatch':
        disp[e['seq']] = e
    elif t in ('before', 'after'):
        (before if t == 'before' else after).setdefault(e['dispatch'], {})[e['copy']] = e['piece_hashes']
per = defaultdict(lambda: [0, 0, 0, 0])  # declared bytes, changed bytes inside, dispatches, declared ranges
unknown = 0
for seq, d in disp.items():
    dw = d.get('declared_writes') or []
    if not dw:
        continue
    p = d['pipeline']
    per[p][2] += 1
    for w in dw:
        copy, off, n = (w['copy'], w['offset'], w['bytes']) if isinstance(w, dict) else w
        per[p][0] += n
        per[p][3] += 1
        b, a = before.get(seq, {}).get(copy), after.get(seq, {}).get(copy)
        if b is None or a is None:
            unknown += n
            continue
        for k in range(off // PIECE, (off + n - 1) // PIECE + 1):
            if k < len(a) and k < len(b) and a[k] != b[k]:
                lo, hi = max(off, k * PIECE), min(off + n, (k + 1) * PIECE)
                per[p][1] += hi - lo
rows = sorted(per.items(), key=lambda kv: kv[1][1] - kv[1][0])
tot = [sum(v[i] for v in per.values()) for i in range(2)]
print(f'declared {tot[0] / 2**20:.1f} MB, changed inside {tot[1] / 2**20:.1f} MB ({100 * tot[1] / max(tot[0], 1):.1f}%), '
      f'no before/after for {unknown / 2**20:.1f} MB')
print('pipeline                    dispatches ranges  declared MB  changed MB')
for p, (dec, ch, nd, nr) in rows[:25]:
    print(f'{p:28} {nd:9} {nr:6} {dec / 2**20:11.2f} {ch / 2**20:11.2f}')
