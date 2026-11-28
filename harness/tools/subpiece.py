import json, sys, os, zstandard
cap = sys.argv[1]
D = zstandard.ZstdDecompressor()
def blob(h):
    p = os.path.join(cap, 'blobs', h + '.zst')
    if not os.path.exists(p): return None
    with open(p, 'rb') as f:
        return D.decompress(f.read(), max_output_size=1 << 20)
last = {}
pieces = sub_changed = sub_total = 0
hist = [0]*17
bytes_changed = 0
for line in open(os.path.join(cap, 'events.jsonl'), encoding='utf8'):
    e = json.loads(line)
    t = e.get('type')
    if t == 'cpu_write':
        last.pop(e['copy'], None)
    elif t == 'after':
        c = e['copy']; h = e['piece_hashes']
        p = last.get(c)
        if p is not None and len(p) == len(h):
            for a, b in zip(p, h):
                if a == b: continue
                A, B = blob(a), blob(b)
                if A is None or B is None or len(A) != len(B): continue
                pieces += 1
                n = 0
                for k in range(0, len(A), 4096):
                    sub_total += 1
                    if A[k:k+4096] != B[k:k+4096]:
                        n += 1
                        bytes_changed += sum(1 for x, y in zip(A[k:k+4096], B[k:k+4096]) if x != y)
                sub_changed += n
                hist[min(n, 16)] += 1
        last[c] = h
print(f'changed 64KiB pieces {pieces}; 4KiB sub-pieces changed {sub_changed} of {sub_total} ({100*sub_changed/max(sub_total,1):.1f}%); bytes changed {bytes_changed} ({100*bytes_changed/max(sub_total*4096,1):.2f}%)')
print('pieces by number of changed 4KiB sub-pieces (0..16):', hist)
