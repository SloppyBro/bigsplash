#!/usr/bin/env python3
"""rec_contracts.py <rec2shot dir> [--c1] [--c4] [--c9]: image-based stage contracts (TECH_PLAN 5.4) on one replay's
dumps, as functions replay_gate imports (look lane, 2026-11-26). Each returns
    dict(contract, ok: True|False|None (None = could not be checked, with why), first, items, note)
and the CLI prints one line per contract and exits 1 if one fails.

  C1  no NaN or Inf in any float target a later pass reads. From the replay's own statistics (cut-*.txt: "N not
      numbers" per texture per cut). First offender = the earliest cut in frame order; "read later" = a later command
      binds the resource (bindings.jsonl from rec2shot's --flow), else unknown. Only true float formats count
      (FLOAT_FORMATS); typeless and depth-stencil textures (R16_TYPELESS f53 shadow atlases, "depth plane twin", flags
      0x2) are skipped: their 16-bit depth read as half floats shows 0xFC00+ as "not numbers" (2026-11-26 17:30).
      Each item carries nan_share (% of texels): a share near 100 % in a tiled R32/R16G16 target is more likely a
      sentinel bit pattern (0xFFFFFFFF / 0xFFFF) than a propagating NaN; the note says so.
  C4  G-buffer targets are written wherever depth is nearer than far: at the cut with the most full-size targets
      (the end of the G-buffer pass, or the frame end), a pixel with depth (reverse Z: far = 0) is a HOLE when it is
      black in EVERY 8-bit colour target the size of the depth target (no G-buffer target wrote it). Holes / pixels with
      depth fails above C4_MAX (0.5 %). Per-target black shares are info only: a sparse mask target (skin/hair
      material masks, emissive) is black over most of the picture by design (2026-11-26 17:30; it was per target and
      failed every golden on such masks). Pictures are rec2shot's (downsized, toned), enough for holes.
  C9  exposure / clipping of the presented frame: the share of pixels with a channel at 255 (blown) and at 0 in all
      channels (crushed) on THIS REPLAY's presented picture: the end cut's 8-bit target of the presented size (the
      capture's frame-0.png size; else the same aspect) closest to frame-0.png, else the largest; frame-0.png itself
      only when the replay has none. (17:45: it read frame-0.png first, which is the same file for every build, so a
      candidate could never fail C9 on its own.) frame-0.png's own shares are in the note as "recorded";
      fails above C9_BLOWN (2 %) or C9_CRUSHED (25 %) — set from the A/A baseline; any non-finite value in a 1-texel
      or small float target named like exposure/luminance/adapt (when dumped: rec2shot --least must be small).
Thresholds are module constants so replay_gate can pass the A/A-derived ones.
`rec_contracts.py --selftest`: the controls (TECH_PLAN 5.5): each contract on a synthetic broken case (must FAIL) and
clean / just-under-the-limit cases (must PASS); exit 1 if any control misbehaves (the contracts would be BLIND)."""
import argparse
import glob
import json
import os
import re
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rec_diff import load_side  # noqa: E402

C4_MAX = 0.5        # % of depth-covered pixels black in a G-buffer colour target
C9_BLOWN = 3.0      # % of pixels with a channel at 255 (2.0 -> 3.0 17:45: gs_cell's lamps are 2.06-2.13%; A/A spread 0.01)
C9_CRUSHED = 25.0   # % of pixels black in all channels
FLOAT_FORMATS = {2, 10, 16, 26, 34, 41, 54, 67}  # R32G32B32A32_F, R16G16B16A16_F, R32G32_F, R11G11B10_F, R16G16_F, R32_F,
#                                                  R16_F, R9G9B9E5
DEPTH_FORMATS = {39, 40, 41, 45, 53, 55, 57, 60}  # depth planes and typeless/float depth as the replay shows them
COLOUR8 = {24, 28, 29, 87, 91}                # R10G10B10A2, R8G8B8A8(_SRGB), B8G8R8A8(_SRGB)


def result(c, ok, first=None, items=None, note=''):
    return dict(contract=c, ok=ok, first=first, items=items or [], note=note)


def order_key(cut):
    return (10 ** 9, 0) if cut == 'end' else tuple(int(x) for x in cut.split(':'))


def readers(d):
    """{resource id: [(list, command)...]} of commands binding it, from bindings.jsonl, or None."""
    p = os.path.join(d, 'bindings.jsonl')
    if not os.path.exists(p):
        return None
    out = {}
    for line in open(p, encoding='utf-8', errors='replace'):
        try:
            b = json.loads(line)
        except ValueError:
            continue
        at = (int(b.get('list', -1)), int(b.get('command', -1)))
        for s in b.get('slots') or []:
            r = s.get('res')
            if r is not None and s.get('kind') not in ('RTV', 'DSV'):
                out.setdefault(int(r), []).append(at)
    return out


def c1(d):
    stats, _ = load_side(d)
    if not stats:
        return result('C1', None, note='no texture statistics (cut-*.txt)')
    def floaty(v):
        return v['fmt'] in FLOAT_FORMATS and 'flags 0x2' not in v['name'] and 'depth' not in v['name'].lower()
    skipped = sum(1 for v in stats.values() if v['bad'] > 0 and not floaty(v))
    bad = sorted(((k, v) for k, v in stats.items() if v['bad'] > 0 and floaty(v)),
                 key=lambda kv: (order_key(kv[0][0]), kv[0][1]))
    if not bad:
        return result('C1', True, note=f'{len(stats)} texture states checked, none holds NaN/Inf'
                      + (f' ({skipped} typeless/depth states with "not numbers" skipped)' if skipped else ''))
    rd = readers(d)
    items = []
    for (cut, rid, sub), v in bad:
        later = None
        if rd is not None:
            later = any(order_key(f'{l}:{c}') > order_key(cut) for l, c in rd.get(rid, []))
        try:
            w, h = (int(x) for x in v['size'].split('x')[:2])
            share = round(v['bad'] * 100 / (w * h), 1)
        except (ValueError, ZeroDivisionError):
            share = None
        items.append(dict(cut=cut, rid=rid, sub=sub, name=v['name'], fmt=v['fmt'], not_numbers=v['bad'],
                          nan_share=share, read_later=later))
    hard = [i for i in items if i['read_later'] is not False]
    first = hard[0] if hard else items[0]
    mostly = sorted({i['rid'] for i in hard if (i['nan_share'] or 0) >= 50})
    return result('C1', not hard, first, items,
                  f"{len(items)} texture states hold NaN/Inf, {len(hard)} read later or unknown"
                  + (f"; {len(mostly)} textures >= 50% NaN (sentinel bits?)" if mostly else '')
                  + (f'; {skipped} typeless/depth states skipped' if skipped else ''))


def _img(p):
    import cv2
    return cv2.imread(p) if p else None


def c4(d):
    stats, order = load_side(d)
    if not stats:
        return result('C4', None, note='no texture statistics (cut-*.txt)')
    cuts = {}
    for (cut, rid, sub), v in stats.items():
        cuts.setdefault(cut, []).append((rid, sub, v))
    # the cut with the most targets of the depth target's size
    best = None
    for cut, ts in cuts.items():
        deps = [t for t in ts if t[2]['fmt'] in DEPTH_FORMATS]
        for dep in deps:
            same = [t for t in ts if t[2]['size'] == dep[2]['size'] and t[2]['fmt'] in COLOUR8]
            if same and (best is None or len(same) > len(best[2])):
                best = (cut, dep, same)
    if not best:
        return result('C4', None, note='no cut with a depth target and same-size 8-bit colour targets')
    cut, dep, colour = best
    dimg = _img(dep[2]['png'])
    if dimg is None:
        return result('C4', None, note=f'no picture of depth #{dep[0]} at {cut}')
    covered = dimg.max(axis=2) > 0          # reverse Z: far plane = 0
    if covered.mean() < 0.01:
        return result('C4', None, note=f'depth #{dep[0]} at {cut} is far everywhere')
    items = []
    none_wrote = covered.copy()
    for rid, sub, v in colour:
        im = _img(v['png'])
        if im is None or im.shape[:2] != dimg.shape[:2]:
            continue
        black = im.max(axis=2) == 0
        none_wrote &= black
        share = float((black & covered).sum() * 100 / covered.sum())
        items.append(dict(cut=cut, rid=rid, sub=sub, name=v['name'], fmt=v['fmt'], black_pct=round(share, 3)))
    if not items:
        return result('C4', None, note='no colour picture of the depth size')
    holes = round(float(none_wrote.sum() * 100 / covered.sum()), 3)
    ys, xs = np.nonzero(none_wrote)
    first = dict(cut=cut, holes_pct=holes, targets=len(items),
                 box=[int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())] if len(xs) else None)
    return result('C4', holes <= C4_MAX, first, items,
                  f"cut {cut}, depth #{dep[0]} covers {covered.mean() * 100:.1f}% of the picture; {holes}% of it is black "
                  f"in all {len(items)} same-size colour targets (max {C4_MAX}%)")


def c9(d, capture=None):
    import cv2
    pic = None
    for p in ([os.path.join(capture, 'frame-0.png')] if capture else []) + glob.glob(os.path.join(d, 'frame-0.png')):
        if os.path.exists(p):
            pic = cv2.imread(p)
            break
    stats, _ = load_side(d)
    src = 'frame-0.png'
    recorded = ''
    if pic is not None:
        recorded = (f"; recorded frame-0.png blown {float((pic.max(axis=2) >= 255).mean() * 100):.2f}% crushed "
                    f"{float((pic.max(axis=2) == 0).mean() * 100):.2f}%")
    ends = [(rid, v) for (cut, rid, sub), v in (stats or {}).items()
            if cut == 'end' and v['fmt'] in COLOUR8 and v['png']]

    def wh(v):
        return tuple(int(x) for x in v['size'].split('x')[:2])
    if ends:
        if pic is not None:
            H, W = pic.shape[:2]
            same = [e for e in ends if wh(e[1]) == (W, H)] or \
                [e for e in ends if abs(wh(e[1])[0] / wh(e[1])[1] - W / H) < 0.01]
        else:
            same = []
        if same and pic is not None:
            ref = cv2.resize(pic, (240, 135)).astype(float)

            def dist(e):
                im = cv2.imread(e[1]['png'])
                return float(np.abs(cv2.resize(im, (240, 135)).astype(float) - ref).mean()) if im is not None else 1e9
            rid, v = min(same, key=dist)
        else:
            rid, v = max(ends, key=lambda e: wh(e[1])[0] * wh(e[1])[1])
        got = cv2.imread(v['png'])
        if got is not None:
            pic, src = got, f"replay #{rid} '{v['name']}' at end"
    items, bad_exposure = [], []
    for (cut, rid, sub), v in (stats or {}).items():
        if re.search(r'expos|lumin|adapt|eye', v['name'], re.I) and v['fmt'] in FLOAT_FORMATS:
            vals = v['least'][:1] + v['most'][:1]
            finite = v['bad'] == 0 and all(abs(x) < 1e29 for x in vals)
            items.append(dict(cut=cut, rid=rid, name=v['name'], least=v['least'][0], greatest=v['most'][0], finite=finite))
            if not finite:
                bad_exposure.append(items[-1])
    if pic is None:
        return result('C9', None if not bad_exposure else False, bad_exposure[0] if bad_exposure else None, items,
                      'no presented picture (frame-0.png) and no end-cut colour picture')
    blown = float((pic.max(axis=2) >= 255).mean() * 100)
    crushed = float((pic.max(axis=2) == 0).mean() * 100)
    ok = blown <= C9_BLOWN and crushed <= C9_CRUSHED and not bad_exposure
    first = bad_exposure[0] if bad_exposure else dict(blown_pct=round(blown, 2), crushed_pct=round(crushed, 2))
    return result('C9', ok, first, items, f'{src}: blown {blown:.2f}% (max {C9_BLOWN}), crushed {crushed:.2f}% '
                  f'(max {C9_CRUSHED}); exposure-like targets {len(items)}, non-finite {len(bad_exposure)}{recorded}')


def _fake(d, hole=None, nan_read=False, nan_unread=False, blown_rows=0, mask=False, depth_nan=False,
          end_blown_rows=None):
    """A synthetic rec2shot folder: depth (f40) + albedo (f28) at cut 5:3, a float lighting target (f10) at 5:3 and end,
    a presented picture. hole = (rows, cols) black in albedo under depth; nan_*: NaN in the lighting target, read by a
    later pass or not; blown_rows: rows of the presented picture at 255."""
    import cv2
    os.makedirs(os.path.join(d, 'cut-5-3'), exist_ok=True)
    os.makedirs(os.path.join(d, 'cut-end'), exist_ok=True)
    lines = {'cut-5-3': [], 'cut-end': []}

    def add(cut, rid, name, fmt, bad, img):
        lines[cut].append(f"  #{rid} '{name}' 2560x1440x1 m1 f{fmt}.0: 2560x1440x1 least [0.0, 0.0, 0.0, 0.0] "
                          f"mean [0.4, 0.4, 0.4, 1.0] greatest [1.0, 1.0, 1.0, 1.0], 1.0% zero, {bad} not numbers")
        cv2.imwrite(os.path.join(d, cut, f'{rid:05d}.0_{name}.png'), img)
    dep = np.zeros((90, 160, 3), np.uint8)
    dep[20:80, :] = 120                                   # 60 x 160 = 9600 covered pixels
    alb = np.full((90, 160, 3), 90, np.uint8)
    if hole:
        alb[30:30 + hole[0], 50:50 + hole[1]] = 0
    add('cut-5-3', 11, 'SceneDepth', 40, 0, dep)
    add('cut-5-3', 12, 'GBufferAlbedo', 28, 0, alb)
    if mask:   # a sparse material mask: black over most of the picture by design
        m = np.zeros((90, 160, 3), np.uint8)
        m[40:50, 60:70] = 200
        add('cut-5-3', 15, 'SkinMask', 28, 0, m)
    if depth_nan:   # 16-bit typeless depth (shadow atlas) read as halves: "not numbers", read later
        add('cut-5-3', 16, 'texture 1280x5120 f53 flags 0x2', 53, 999, dep)
    add('cut-5-3', 13, 'Lighting', 10, 17 if (nan_read or nan_unread) else 0, alb)
    add('cut-end', 13 if not nan_unread else 14, 'Lighting' if not nan_unread else 'Other', 10, 0, alb)
    if end_blown_rows is not None:   # the replay's own presented picture (8-bit, presented aspect)
        e = np.full((90, 160, 3), 120, np.uint8)
        e[:end_blown_rows, :] = 255
        add('cut-end', 17, 'Present', 28, 0, e)
    for cut, ls in lines.items():
        open(os.path.join(d, cut + '.txt'), 'w').write('\n'.join(ls) + '\n')
    reader = 13 if not nan_unread else 99
    open(os.path.join(d, 'bindings.jsonl'), 'w').write(
        '{"list": 6, "command": 1, "slots": [{"res": %d, "kind": "SRV"}, {"res": 16, "kind": "SRV"}]}\n' % reader)
    f = np.full((90, 160, 3), 120, np.uint8)
    f[:blown_rows, :] = 255
    cv2.imwrite(os.path.join(d, 'frame-0.png'), f)


def selftest():
    """Controls (TECH_PLAN 5.5): every contract must FAIL on its broken case and PASS on its clean one. Returns the
    number of controls that did not behave."""
    import tempfile
    cases = [  # (contract, fake args, expected ok)
        ('C1', dict(), True),
        ('C1', dict(nan_read=True), False),           # NaN in a target a later pass reads
        ('C1', dict(nan_unread=True), True),          # NaN in a target nothing reads later: allowed
        ('C4', dict(), True),
        ('C4', dict(hole=(4, 10)), True),             # 40 px = 0.42 % of 9600: under C4_MAX
        ('C4', dict(hole=(20, 40)), False),           # 800 px = 8.3 %: a hole well over the limit
        ('C4', dict(mask=True), True),                # a sparse mask target beside an intact albedo: no hole
        ('C4', dict(mask=True, hole=(20, 40)), False),  # the hole is black in the mask too: still a hole
        ('C1', dict(depth_nan=True), True),           # typeless depth "not numbers": skipped
        ('C9', dict(), True),
        ('C9', dict(blown_rows=2), True),             # 2.2 % blown: under C9_BLOWN
        ('C9', dict(blown_rows=10), False),           # 11 % blown
        ('C9', dict(end_blown_rows=10), False),       # the REPLAY's picture blown, the recording's clean: FAIL
        ('C9', dict(blown_rows=10, end_blown_rows=0), True),  # the recording blown, the replay's clean: PASS
    ]
    bad = 0
    with tempfile.TemporaryDirectory() as t:
        for i, (c, kw, want) in enumerate(cases):
            d = os.path.join(t, f'case{i}')
            _fake(d, **kw)
            r = {'C1': c1, 'C4': c4, 'C9': c9}[c](d)
            ok = r['ok'] is want
            bad += not ok
            print(f"control {c} {kw or 'clean'}: want {'PASS' if want else 'FAIL'}, got "
                  f"{ {True: 'PASS', False: 'FAIL', None: 'NOT CHECKED'}[r['ok']] } {'ok' if ok else 'WRONG'} ({r['note'][:110]})")
    print(f'selftest: {len(cases) - bad}/{len(cases)} controls behave' + ('' if not bad else ': the contracts are BLIND'))
    return bad


def main():
    if '--selftest' in sys.argv:
        sys.exit(1 if selftest() else 0)
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('dir')
    ap.add_argument('--capture', help='the capture folder (for frame-0.png)')
    ap.add_argument('--c1', action='store_true')
    ap.add_argument('--c4', action='store_true')
    ap.add_argument('--c9', action='store_true')
    a = ap.parse_args()
    which = [c for c in ('c1', 'c4', 'c9') if getattr(a, c)] or ['c1', 'c4', 'c9']
    fail = False
    for c in which:
        r = c9(a.dir, a.capture) if c == 'c9' else globals()[c](a.dir)
        tag = {True: 'PASS', False: 'FAIL', None: 'NOT CHECKED'}[r['ok']]
        print(f"{r['contract']} {tag}: {r['note']}" + (f"; first {r['first']}" if r['ok'] is False else ''))
        fail |= r['ok'] is False
    sys.exit(1 if fail else 0)


if __name__ == '__main__':
    main()
