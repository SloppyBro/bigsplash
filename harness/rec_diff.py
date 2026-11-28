#!/usr/bin/env python3
"""rec_diff.py <A> <B> [--out DIR] [--tol 0.01] [--top 12]: which passes' outputs changed between two replays of ONE
recorded frame (T4 golden-frame replays: A = the baseline commit's replay, B = the candidate's), and by how much, ranked;
so a commit is judged without the game (look lane, 2026-11-26).

A and B are rec2shot.py output folders of the same capture with the same cuts (`--cuts ...` / `--each-list`), made
with the two builds' victory.exe (`rec2shot.py <capture> <out> --exe <build>/victory.exe ...`). Per cut (the frame
up to a command) and texture, rec_diff compares:
  - the replay's own statistics of the texture (cut-*.txt lines: least, mean, greatest per channel, % zero, values
    that are not numbers): exact floats, independent of how the pictures are toned;
  - the pictures (images/, 8-bit): mean |difference| and % pixels changed by more than 8 levels, when both sides were
    toned alike (unit textures, or means within --tol);
  - textures written on one side only.
A texture "changed" when a channel's mean moved by more than --tol (relative, default 1%), its least/greatest moved
by more than --tol of its range, % zero moved by more than 0.5, or a not-a-number count differs.
Ranked report: the FIRST cut in frame order where anything changed (the earliest pass that diverges: the place to
look), then every changed (cut, texture) by size, then speed per pipeline from timing.tsv (ms A vs B, the largest moves
and the frame total). Writes <out>/rec_diff.txt and index.html (A | B | |A-B| for the --top changes); stdout: summary.
Two replays of one build (A/A) should show no change: run that first to see the replay's own noise.
A/A NOISE MASK (TECH_PLAN 5.3): `--aa A2 [A3 ...]` (more replays of the baseline build) or `--mask mask.json` (written
by `--mask-out`): per (cut, texture) the largest deviation of each statistic between the baseline replays; a change
counts only beyond max(--tol, NOISE_K x that deviation), and the pictures only beyond the A/A picture difference plus
2 levels. Textures that differ between the baseline replays by more than NOISY (1 %) are listed as noisy and skipped;
NaN counts may move by NOISE_K x their A/A spread (masks written before 17:50 lack it: regenerate with --mask-out).
`--noisy-from RUN ...` (replay_gate, lab 2026-11-28): textures that those runs' own A/A masks called noisy
(their diff/rec_diff.json "noisy") are skipped too, as "noisy in an earlier A/A"; a mask from 3 replays misses
some (gs2_intro #42680 at 225:796: noisy in 8 earlier gates, CHANGED under the 6e52e57b3 mask)."""
import argparse
import html
import os
import re
import sys

import numpy as np

STAT = re.compile(r"#(\d+) '(.*?)' \S+ m\d+ f(\d+)\.(\d+): (\d+)x(\d+)x(\d+) least \[(.*?)\] mean \[(.*?)\] "
                  r"greatest \[(.*?)\], ([\d.]+)% zero, (\d+) not numbers")
CUTDIR = re.compile(r"^cut-(end|(\d+)-(\d+))$")


def floats(s):
    return [float(x) for x in s.replace('inf', '1e30').replace('NaN', 'nan').split(',') if x.strip()]


CUTLINE = re.compile(r"^cut (end|\d+:\d+)( done.*)?$")


def stat_lines(d):
    """{cut: [stat lines]}: per-cut files cut-L-C.txt (one replay per cut, rec2shot), or the one output of a
    `replay --images --cuts ...` run (any *.txt in <d> with "cut L:C" ... "cut L:C done" blocks, cgbase 38cace1+)."""
    out = {}
    for f in sorted(os.listdir(d)):
        if not f.endswith('.txt'):
            continue
        m = CUTDIR.match(f[:-4])
        if m:
            cut = 'end' if m.group(1) == 'end' else f'{m.group(2)}:{m.group(3)}'
            out.setdefault(cut, []).extend(open(os.path.join(d, f), encoding='utf-8', errors='replace'))
            continue
        cur = None
        for line in open(os.path.join(d, f), encoding='utf-8', errors='replace'):
            c = CUTLINE.match(line.strip())
            if c:
                cur = None if c.group(2) else c.group(1)
                continue
            if cur and STAT.search(line):
                out.setdefault(cur, []).append(line)
    return out


def load_side(d):
    """{(cut, rid, sub): stats} and {cut: order key}, from the cut folders and their statistics (stat_lines)."""
    lines_of = stat_lines(d)
    stats, order = {}, {}
    for name in os.listdir(d):
        m = CUTDIR.match(name)
        if not m or not os.path.isdir(os.path.join(d, name)):
            continue
        cut = 'end' if m.group(1) == 'end' else f'{m.group(2)}:{m.group(3)}'
        order[cut] = (10 ** 9, 0) if cut == 'end' else (int(m.group(2)), int(m.group(3)))
        for line in lines_of.get(cut, []):
            s = STAT.search(line)
            if not s:
                continue
            rid, sub = int(s.group(1)), int(s.group(4))
            stats[(cut, rid, sub)] = dict(name=s.group(2), fmt=int(s.group(3)), size=f'{s.group(5)}x{s.group(6)}',
                                          least=floats(s.group(8)), mean=floats(s.group(9)),
                                          most=floats(s.group(10)), zero=float(s.group(11)), bad=int(s.group(12)),
                                          png=png_of(d, name, rid, sub))
    return stats, order


def png_of(d, cutname, rid, sub):
    folder = os.path.join(d, cutname)
    pre = f'{rid:05d}.{sub}_'
    for f in os.listdir(folder):
        if f.startswith(pre) and f.endswith('.png'):
            return os.path.join(folder, f)
    return None


NOISE_K = 3.0   # a change must exceed this many times the A/A deviation
NOISY = 0.01    # relative A/A deviation of a mean above which a texture is called noisy and skipped (0.25 -> 0.01
#                 17:50, calibrated on the gs_* A/A triples: textures that move at all between replays of ONE build move
#                 by 2-1000 % in the next one, so "K x the deviation seen in 2-3 runs" let 21-95 false changes through per
#                 golden (leave-one-out); skipping them halves that, costs 38-102 of 1920-2830 states, all listed as noisy)


def noise_of(sides):
    """{(cut, rid, sub): dict(mean=[..], least=[..], most=[..], zero, rel)}: the largest deviation of each statistic
    across the baseline replays (each a load_side() stats dict)."""
    out = {}
    for k in set().union(*[set(s) for s in sides]):
        vs = [s[k] for s in sides if k in s]
        if len(vs) < 2:
            continue
        dev = lambda key, c: max(v[key][c] for v in vs) - min(v[key][c] for v in vs)
        n = min(len(v['mean']) for v in vs)
        m = dict(mean=[dev('mean', c) for c in range(n)], least=[dev('least', c) for c in range(n)],
                 most=[dev('most', c) for c in range(n)], zero=max(v['zero'] for v in vs) - min(v['zero'] for v in vs),
                 bad=max(v['bad'] for v in vs) - min(v['bad'] for v in vs))
        m['rel'] = max((m['mean'][c] / max(abs(vs[0]['mean'][c]), 1e-6) for c in range(n)), default=0.0)
        # The pictures' own A/A difference (% pixels changed by > 8 levels), for the moved-image rule: the final
        # gs2_intro image moves 1.3-5.5% between replays of one build with the same statistics (lab 2026-11-28).
        if all(0 <= x <= 1 for v in vs for x in v['least'][:3] + v['most'][:3]):
            pics = [picture_diff(vs[0]['png'], v['png']) for v in vs[1:]]
            pics = [p for p in pics if p]
            if pics:
                m['pix'] = max(p[1] for p in pics)
        out['%s|%d|%d' % k] = m
    return out


def compare(a, b, tol, nz=None):
    """(changed?, size, why) of one texture at one cut; nz = its A/A deviations (noise_of) or None."""
    why, size = [], 0.0
    for c in range(min(len(a['mean']), len(b['mean']), 4)):
        ma, mb = a['mean'][c], b['mean'][c]
        rel = abs(mb - ma) / max(abs(ma), 1e-6)
        if nz and c < len(nz['mean']) and abs(mb - ma) <= NOISE_K * nz['mean'][c]:
            continue
        if rel > tol and abs(mb - ma) > 1e-6:
            why.append(f"mean[{c}] {ma:.4g}->{mb:.4g}")
        size = max(size, min(rel, 10.0))
        rng = max(a['most'][c] - a['least'][c], 1e-6)
        for k in ('least', 'most'):
            if nz and c < len(nz[k]) and abs(b[k][c] - a[k][c]) <= NOISE_K * nz[k][c]:
                continue
            dv = abs(b[k][c] - a[k][c]) / rng
            if dv > tol and abs(b[k][c] - a[k][c]) > 1e-6:
                why.append(f"{k}[{c}] {a[k][c]:.4g}->{b[k][c]:.4g}")
                size = max(size, min(dv, 10.0))
    if abs(a['zero'] - b['zero']) > max(0.5, NOISE_K * (nz['zero'] if nz else 0)):
        why.append(f"zero {a['zero']:.1f}%->{b['zero']:.1f}%")
        size = max(size, abs(a['zero'] - b['zero']) / 100)
    if abs(a['bad'] - b['bad']) > NOISE_K * (nz.get('bad', 0) if nz else 0):   # A/A: NaN counts move by up to 69
        why.append(f"not-numbers {a['bad']}->{b['bad']}")
        size = max(size, 1.0)
    return bool(why), size, why


def picture_diff(pa, pb):
    """(mean |A-B| in 8-bit levels, % pixels changed by > 8), or None."""
    import cv2
    if not pa or not pb:
        return None
    a, b = cv2.imread(pa), cv2.imread(pb)
    if a is None or b is None or a.shape != b.shape:
        return None
    d = np.abs(a.astype(np.int16) - b.astype(np.int16)).max(axis=2)
    return round(float(d.mean()), 2), round(float((d > 8).mean() * 100), 2)


def timing(d):
    """{pipeline name or kind: ms} summed from <d>/timing.tsv (list, command, kind, pipeline, ms, name)."""
    p = os.path.join(d, 'timing.tsv')
    out, total = {}, 0.0
    if not os.path.exists(p):
        return out, None
    for i, line in enumerate(open(p, encoding='utf-8', errors='replace')):
        f = line.rstrip('\n').split('\t')
        if len(f) < 5:
            continue
        try:
            ms = float(f[4])
        except ValueError:
            continue
        key = (f[5] if len(f) > 5 and f[5] else f[3] or f[2]) or '?'
        out[key] = out.get(key, 0.0) + ms
        total += ms
    return out, total


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('a')
    ap.add_argument('b')
    ap.add_argument('--out')
    ap.add_argument('--tol', type=float, default=0.01)
    ap.add_argument('--top', type=int, default=12)
    ap.add_argument('--aa', nargs='*', default=[], help='more replays of the baseline build: the A/A noise mask')
    ap.add_argument('--mask', help='an A/A noise mask written by --mask-out')
    ap.add_argument('--mask-out', help='write the A/A noise mask (from A and --aa) to this file')
    ap.add_argument('--noisy-from', nargs='*', default=[],
                    help='earlier runs: what their diff/rec_diff.json lists as noisy is skipped here too')
    o = ap.parse_args()
    out = o.out or os.path.join(o.b, 'rec_diff_vs_' + os.path.basename(os.path.normpath(o.a)))
    os.makedirs(out, exist_ok=True)
    sa, order_a = load_side(o.a)
    sb, order_b = load_side(o.b)
    if not sa or not sb:
        sys.exit(f'rec_diff: no texture statistics in {o.a if not sa else o.b} (cut-*.txt from rec2shot.py)')
    order = {**order_a, **order_b}
    import json
    noise = {}
    if o.aa:
        noise = noise_of([sa] + [load_side(d)[0] for d in o.aa])
    elif o.mask:
        noise = json.load(open(o.mask, encoding='utf-8'))
    if o.mask_out and noise:
        json.dump(noise, open(o.mask_out, 'w', encoding='utf-8'))
    noisy = {k for k, v in noise.items() if v['rel'] > NOISY}
    earlier = set()   # only the runs' own masks' noisy list (not their noisy_earlier), so this does not chain
    for d in o.noisy_from:
        try:
            j = json.load(open(os.path.join(d, 'diff', 'rec_diff.json'), encoding='utf-8'))
        except (OSError, ValueError):
            continue
        earlier |= {'%s|%d|%d' % (n['cut'], n['rid'], n['sub']) for n in j.get('noisy', [])}
    earlier -= noisy
    rows, only = [], []
    for k in sorted(set(sa) | set(sb), key=lambda k: (order.get(k[0], (0, 0)), k[1], k[2])):
        if k not in sa or k not in sb:
            only.append((k, 'B only' if k in sb else 'A only', (sb.get(k) or sa.get(k))['name']))
            continue
        nk = '%s|%d|%d' % k
        if nk in noisy:
            only.append((k, 'noisy in A/A, skipped', sa[k]['name']))
            continue
        if nk in earlier:
            only.append((k, 'noisy in an earlier A/A, skipped', sa[k]['name']))
            continue
        changed, size, why = compare(sa[k], sb[k], o.tol, noise.get(nk))
        pic = None
        a, b = sa[k], sb[k]
        unit = all(0 <= v <= 1 for v in a['least'][:3] + a['most'][:3]) and all(0 <= v <= 1 for v in b['least'][:3] + b['most'][:3])
        if changed or unit:
            pic = picture_diff(a['png'], b['png'])
            nzk = noise.get(nk) or {}
            moved = max(0.5, NOISE_K * nzk.get('pix', 0.0))   # beyond the A/A picture difference (masks with 'pix')
            if pic and unit and pic[1] > moved and not changed:   # same statistics, different picture: a moved image
                changed, why = True, [f'pixels changed {pic[1]}% (same statistics)']
                size = max(size, pic[1] / 100)
        rows.append(dict(cut=k[0], rid=k[1], sub=k[2], name=a['name'], fmt=a['fmt'], size_txt=a['size'],
                         changed=changed, size=size, why=why, pic=pic, pa=a['png'], pb=b['png']))
    ch = [r for r in rows if r['changed']]
    sided = [(k, side, name) for k, side, name in only if not side.startswith('noisy')]
    first = min([order.get(r['cut'], (0, 0)) for r in ch] + [order.get(k[0], (0, 0)) for k, _, _ in sided], default=None)
    first_cut = next((c for c, v in order.items() if v == first), None) if first else None
    ta, tot_a = timing(o.a)
    tb, tot_b = timing(o.b)
    moves = sorted(((k, ta.get(k, 0.0), tb.get(k, 0.0)) for k in set(ta) | set(tb)), key=lambda x: -abs(x[2] - x[1]))

    lines = [f'rec_diff A={o.a}', f'         B={o.b}' + (f'  (A/A mask: {len(noise)} texture states, {len(noisy)} noisy)' if noise else '  (no A/A mask)')
             + (f', {len(earlier)} more noisy in {len(o.noisy_from)} earlier runs' if o.noisy_from else ''),
             f'textures compared: {len(rows)} at {len(order)} cuts; changed: {len(ch)}; on one side only: {len(only)}']
    if first_cut:
        lines.append(f'FIRST DIVERGENT CUT (frame order): {first_cut}: ' + '; '.join(
            [f"#{r['rid']} '{r['name']}' ({', '.join(r['why'][:3])})" for r in ch if r['cut'] == first_cut]
            + [f"#{k[1]} '{name}' ({side})" for k, side, name in sided if k[0] == first_cut])[:900])
    else:
        lines.append('no texture changed beyond the tolerance')
    lines.append('changed, by size:')
    for r in sorted(ch, key=lambda r: -r['size'])[:60]:
        lines.append(f"  {r['cut']:>12} #{r['rid']}.{r['sub']} '{r['name']}' {r['size_txt']} f{r['fmt']}: size {r['size']:.3f}; "
                     + '; '.join(r['why'][:4]) + (f"; picture |d| {r['pic'][0]} levels, {r['pic'][1]}% px" if r['pic'] else ''))
    for k, side, name in only[:60]:
        lines.append(f"  {k[0]:>12} #{k[1]}.{k[2]} '{name}': written in {side}")
    if tot_a is not None and tot_b is not None:
        lines.append(f'speed: frame {tot_a:.2f} ms (A) -> {tot_b:.2f} ms (B), {tot_b - tot_a:+.2f} ms; largest moves by pipeline:')
        for k, x, y in moves[:15]:
            lines.append(f'  {y - x:+8.3f} ms  {x:8.3f} -> {y:8.3f}  {k}')
    txt = '\n'.join(lines)
    open(os.path.join(out, 'rec_diff.txt'), 'w', encoding='utf-8').write(txt + '\n')
    # machine-readable result for replay_gate (do not parse the text)
    json.dump(dict(
        verdict='CHANGED' if first_cut else 'SAME', first_cut=first_cut, compared=len(rows), cuts=len(order),
        changed=[dict(cut=r['cut'], rid=r['rid'], sub=r['sub'], name=r['name'], size=round(r['size'], 4), why=r['why'],
                      picture=r['pic']) for r in sorted(ch, key=lambda r: -r['size'])],
        one_side=[dict(cut=k[0], rid=k[1], sub=k[2], name=name, side=side) for k, side, name in sided],
        noisy=[dict(cut=k[0], rid=k[1], sub=k[2], name=name) for k, side, name in only if side == 'noisy in A/A, skipped'],
        noisy_earlier=[dict(cut=k[0], rid=k[1], sub=k[2], name=name) for k, side, name in only
                       if side == 'noisy in an earlier A/A, skipped'],
        mask_states=len(noise), frame_ms_a=tot_a, frame_ms_b=tot_b,
        pipeline_ms=[dict(name=k, a=round(x, 4), b=round(y, 4)) for k, x, y in moves[:40]]),
        open(os.path.join(out, 'rec_diff.json'), 'w', encoding='utf-8'), indent=1)

    # index.html: A | B | |A-B| for the top changes
    import cv2
    e = html.escape
    h = [f'<!doctype html><meta charset="utf-8"><title>rec_diff</title><style>body{{font:13px sans-serif;background:#111;color:#ddd}}'
         f'img{{max-width:32%;margin:2px}}</style><pre>{e(txt)}</pre>']
    for i, r in enumerate(sorted(ch, key=lambda r: -r['size'])[:o.top]):
        if not (r['pa'] and r['pb']):
            continue
        a, b = cv2.imread(r['pa']), cv2.imread(r['pb'])
        if a is None or b is None:
            continue
        if a.shape != b.shape:
            b = cv2.resize(b, (a.shape[1], a.shape[0]))
        d = cv2.applyColorMap(np.clip(np.abs(a.astype(np.int16) - b.astype(np.int16)).max(axis=2) * 4, 0, 255).astype(np.uint8),
                              cv2.COLORMAP_INFERNO)
        for tag, im in (('a', a), ('b', b), ('d', d)):
            cv2.imwrite(os.path.join(out, f'{i:02d}{tag}.png'), im)
        h.append(f"<h3>{e(r['cut'])} #{r['rid']} '{e(r['name'])}': {e('; '.join(r['why'][:4]))}</h3>"
                 f"<img src='{i:02d}a.png'><img src='{i:02d}b.png'><img src='{i:02d}d.png'>")
    open(os.path.join(out, 'index.html'), 'w', encoding='utf-8').write('\n'.join(h))
    print('\n'.join(lines[:4]))
    print(f'report: {out}/rec_diff.txt, {out}/index.html')


if __name__ == '__main__':
    main()
