# dataflow lane 2026-11-26: read title values from a capsule's `after` events (copy id, dwords).
"""Values at title addresses after given dispatches, from a capsule's `after` events.
usage: afterval.py <capsule> <seq,seq,...> <va:dwords> [<va:dwords> ...]"""
import json, struct, sys, zstandard

cap, seqs, specs = sys.argv[1], [int(s) for s in sys.argv[2].split(',')], sys.argv[3:]
dz = zstandard.ZstdDecompressor()
copies, afters, frames = {}, {}, {}
for l in open(f'{cap}/events.jsonl'):
    e = json.loads(l)
    if e['type'] == 'copy':
        copies.setdefault(e['id'], []).append((e['seq'], e['va'], e['len']))
    elif e['type'] == 'after':
        afters.setdefault(e['dispatch'], []).append((e['seq'], e['copy'], e['piece_hashes']))
    elif e['type'] == 'dispatch':
        frames[e['seq']] = e['pipeline'][9:17]


def piece(h):
    if h in ('0', '', '-'):
        return bytes(65536)
    return dz.decompressobj().decompress(open(f'{cap}/blobs/{h}.zst', 'rb').read())


def value(seq, va, n):
    for aseq, cid, pieces in afters.get(seq, []):
        cands = [c for c in copies.get(cid, []) if c[0] <= aseq]
        if not cands:
            continue
        _, cva, clen = cands[-1]
        if not (cva <= va and va + 4 * n <= cva + clen):
            continue
        off = va - cva
        i, o = divmod(off, 65536)
        b = piece(pieces[i])[o:o + 4 * n]
        if len(b) < 4 * n and i + 1 < len(pieces):
            b += piece(pieces[i + 1])[:4 * n - len(b)]
        return (cid, list(struct.unpack(f"<{n}I", b[:4 * n])))
    return None


for s in seqs:
    out = []
    for spec in specs:
        va, n = spec.split(':')
        out.append(f'{va}={value(s, int(va, 16), int(n))}')
    print(s, frames.get(s, '?'), ' '.join(out))
