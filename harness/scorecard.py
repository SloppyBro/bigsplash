#!/usr/bin/env python3
"""scorecard.py: many-axis rating of a victory-gta6 run, and its delta against a baseline run.

  python scorecard.py <label...> [--base LABEL] [--set-base LABEL]   table of runs vs the baseline
vg6_judge.py imports it: every JUDGE line gets a SCORE line (score(r, L) + compare()).

Axes (kind: speed or correctness; lower or higher is better; threshold for "same"):
  speed:  ms (mean ms/frame), w90, gpu (GPU ms/frame)
  survival: alive (no crash/fatal/device loss), reach (seconds of the run that reached the scene/anchor; 1 if reached),
          last (last captured frame)
  image:  real_k16 / real_m (structure score vs the user video, best frame in +-2 s; real_m is info only: pose-
          dependent once the camera moves), r_<scene> (per real-still folder, best frame over the whole run; r_window
          counts, the later scenes are info until runs reach them), sharp (window Laplacian variance, info) and sharp_gap
          (|log2| distance to the real frosted glass of window_476; lower is better), right_gap (|right-third luma - real|),
          credits (mean), chg (changed
          tiles vs our refs, max of K16/32/48, %), glitch (garbage tiles max), black (black tiles max %)
  light:  luma (|mean luma of the K16/still frame - mean luma of ref/real/window stills|, the dark-interior gap),
          lvar (|luma std - real std|)
  work:   draws/f, disp/f (compute dispatches per frame, from the last two "frame presented" lines), drop/f (dropped
          without a host pipeline), making (pipelines being made at the end), drop_ind, refused_c / refused_g (host
          pipelines refused, compute / graphics), untrans (shaders the converter refused), notimpl (pipeline creation
          methods not implemented)
  log:    devlost, tdr, nocopy ("pages that had no copy" faults), warn/min, err/min, black_frames ("a black frame
          after"), null_views (buffer views left null), tex_wait (textures picked by index waiting)
Verdict vs the baseline: WORSE if any correctness axis is worse (whatever the speed), BETTER if something improved and
nothing got worse, SAME if nothing moved past its threshold, FASTER-ONLY / SLOWER-ONLY when only speed moved.
"""
import glob, json, os, re, statistics as st, sys

H = os.path.dirname(os.path.abspath(__file__))
EXT = os.path.join(H, '..', 'ext')
BASEF = os.path.join(H, 'ref', 'scorecard_base.txt')

# axis: (kind, better ('lo'|'hi'), threshold: absolute, or relative when it ends in %)
AXES = {
    'ms': ('speed', 'lo', '5%'), 'steady': ('speed', 'lo', '5%'), 'w90': ('speed', 'lo', '5%'), 'gpu': ('speed', 'lo', '8%'),
    'alive': ('corr', 'hi', 0.5), 'reach': ('corr', 'hi', 0.5), 'last': ('info', 'hi', '10%'),
    'real_k16': ('corr', 'hi', 0.05), 'real_m': ('info', 'hi', 0.05),
    # r_window: was corr; g_window (scene gap) replaces it: r_window spreads 0.35-0.44 on like builds
    'r_window': ('info', 'hi', 0.05), 'r_cell': ('info', 'hi', 0.05), 'r_corridor': ('info', 'hi', 0.05),
    'r_office': ('info', 'hi', 0.05), 'r_outdoor': ('info', 'hi', 0.05), 'sharp': ('info', 'hi', '20%'),
    'sharp_gap': ('corr', 'lo', 0.4), 'right_gap': ('corr', 'lo', 4.0), 'credits': ('corr', 'hi', 0.04),
    'chg': ('corr', 'lo', 5.0), 'glitch': ('corr', 'lo', 2), 'black': ('corr', 'lo', 2.0),
    'luma': ('corr', 'lo', 6.0), 'lvar': ('corr', 'lo', 6.0),
    'draws': ('corr', 'hi', '5%'), 'disp': ('corr', 'hi', '5%'), 'drop': ('corr', 'lo', 10),
    'making': ('info', 'lo', 50), 'drop_ind': ('corr', 'lo', 10),
    'refused_c': ('corr', 'lo', 0.5), 'refused_g': ('corr', 'lo', 0.5), 'untrans': ('corr', 'lo', 0.5),
    'notimpl': ('corr', 'lo', 0.5),
    'devlost': ('corr', 'lo', 0.5), 'tdr': ('corr', 'lo', 0.5), 'nocopy': ('corr', 'lo', 0.5),
    'warn_min': ('corr', 'lo', '25%'), 'err_min': ('corr', 'lo', 0.5), 'black_frames': ('corr', 'lo', '30%'),
    'null_views': ('corr', 'lo', '10%'), 'tex_wait': ('info', 'lo', '25%'),
}
# Per scene of ref/scenes.tsv (vg6_judge 'scenes2', scene_score.story_scores): g_<scene> = dE of the scene's mean
# L*a*b* against the video's scene median (luma and colour gap, pose-independent; lower is better; t71/shot1/cw1 agree
# within 0.6), s_<scene> = structure to the best reference frame (pose-dependent, information).
SCENE_AXES = ['intro', 'window', 'cell', 'corridor', 'block', 'corridor2', 'office', 'flashback', 'store', 'outdoor']
for _sc in SCENE_AXES:
    AXES['g_' + _sc] = ('corr', 'lo', 2.0)
    AXES['s_' + _sc] = ('info', 'hi', 0.05)


def _num(p, s, d=None):
    m = re.search(p, s)
    return float(m.group(1)) if m else d


def log_counts(path):
    c = dict(warn=0, err=0, nocopy=0, untrans=0, refused_c=0, refused_g=0, notimpl=0, black_frames=0, devlost=0)
    pres = []
    first = last = None
    fps_line = ''
    rc = None
    with open(path, encoding='utf-8', errors='replace') as f:
        for ln in f:
            if ln.startswith('vg6run-end '):
                rc = _num(r'rc=(\d+)', ln)
            if ' WARN ' in ln:
                c['warn'] += 1
                if 'had no copy' in ln:
                    c['nocopy'] += 1
                elif 'does not translate' in ln:
                    c['untrans'] += 1
                elif 'host pipeline refused' in ln:
                    c['refused_c' if 'compute' in ln else 'refused_g'] += 1
                elif 'not implemented: the title goes without' in ln:
                    c['notimpl'] += 1
                elif 'a black frame after' in ln:
                    c['black_frames'] += 1
            elif ' ERROR ' in ln:
                c['err'] += 1
            if re.search(r'device (removed|lost|hung)|DEVICE_REMOVED', ln, re.I):
                c['devlost'] += 1
            m = re.match(r'(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z', ln)
            if m:
                last = m.group(1)
                first = first or last
            if 'frame presented' in ln:
                pres.append((_num(r' frame=(\d+)', ln, 0), _num(r'dispatches=(\d+)', ln, 0), _num(r' draws=(\d+)', ln, 0)))
            elif ' fps, ' in ln and 'victory_gpu::host' in ln:
                fps_line = ln
    from datetime import datetime
    mins = 1.0
    if first and last:
        mins = max((datetime.fromisoformat(last) - datetime.fromisoformat(first)).total_seconds() / 60, 0.1)
    c['warn_min'] = round(c.pop('warn') / mins, 1)
    c['err_min'] = round(c.pop('err') / mins, 2)
    # cumulative lines at frames 1, 2, 4, .. 2048: only a pair past the first 3D frame (~1100) counts
    if len(pres) >= 2 and pres[-2][0] >= 1024 and pres[-1][0] > pres[-2][0]:
        c['disp'] = round((pres[-1][1] - pres[-2][1]) / (pres[-1][0] - pres[-2][0]), 1)
    c['draws'] = _num(r'\), (\d+) draws/frame', fps_line)
    c['drop'] = _num(r'dropped (\d+) without a host pipeline', fps_line)
    c['making'] = _num(r'\((\d+) being made\)', fps_line)
    c['drop_ind'] = _num(r'being made\) and (\d+) indirect', fps_line)
    c['null_views'] = _num(r'buffer views left null as the host would refuse them: (\d+)', fps_line)
    c['tex_wait'] = _num(r'(\d+) waiting', fps_line)
    c['rc'] = rc
    return c


_REAL_LUMA = None


def real_luma():
    global _REAL_LUMA
    if _REAL_LUMA is None:
        import cv2
        v = []
        for p in glob.glob(os.path.join(H, 'ref', 'real', 'window', '*.png')):
            g = cv2.imread(p, 0)
            if g is not None:
                g = g[int(g.shape[0] * 0.12):int(g.shape[0] * 0.88)]   # the letterbox bars of the cutscene stills
                v.append((float(g.mean()), float(g.std())))
        _REAL_LUMA = (st.mean(x for x, _ in v), st.mean(y for _, y in v)) if v else (None, None)
    return _REAL_LUMA


def score(r, logpath):
    """The axes of one judged run (r from vg6_judge.judge_run)."""
    import cv2
    s = {}
    p = r.get('perf') or {}
    s['ms'], s['w90'], s['gpu'] = p.get('ms'), p.get('w90'), p.get('gpu')
    s['steady'] = (r.get('steady') or {}).get('ms')   # window-view ms/frame, anchor-independent
    c = log_counts(logpath)
    s.update({k: c.get(k) for k in ('disp', 'drop', 'making', 'drop_ind', 'refused_c', 'refused_g', 'untrans', 'notimpl',
                                    'devlost', 'nocopy', 'warn_min', 'err_min', 'black_frames', 'null_views', 'tex_wait')})
    s['tdr'] = r.get('tdr') or 0
    s['alive'] = 0 if r.get('verdict') in ('DEAD', 'INVALID') or c['devlost'] else 1
    s['reach'] = 1 if (r.get('anchor') or r.get('scene_s') is not None) else 0
    s['last'] = r.get('last_frame')
    rl = r.get('real') or {}
    s['real_k16'] = rl.get('K16', (None,))[0]
    s['real_m'] = rl.get('M', (None,))[0]
    for sc_, (v, _) in (r.get('real_scene') or {}).items():
        s['r_' + sc_] = v
    for sc_, v in (r.get('scenes2') or {}).items():
        if v['n'] >= 8:   # a few frames (the intro before a skip: 3-7) are too noisy to compare
            s['g_' + sc_] = v['dE']
        s['s_' + sc_] = v['struct']
    s['sharp'] = r.get('sharp')
    s['sharp_gap'] = r.get('sharp_gap')
    s['right_gap'] = r.get('right_gap')
    cr = r.get('credits') or []
    s['credits'] = round(st.mean(v for _, v in cr), 3) if cr else None
    img = r.get('img') or {}
    s['chg'] = max((e['chg_ref'] for e in img.values() if 'chg_ref' in e), default=None)
    s['glitch'] = max((e['garbage'] for e in img.values()), default=None)
    s['black'] = max((e['black'] for e in img.values()), default=None)
    k = img.get(16)
    rm, rs = real_luma()
    if k and rm is not None:
        g = cv2.imread(k['path'], 0)
        if g is not None:
            s['luma'] = round(abs(float(g.mean()) - rm), 1)
            s['lvar'] = round(abs(float(g.std()) - rs), 1)
            s['luma_raw'] = round(float(g.mean()), 1)
    s['draws'] = c.get('draws')
    return s


def _same_thr(a, thr, base):
    if isinstance(thr, str):
        return abs(base) * float(thr[:-1]) / 100 if base else 0
    return thr


def compare(s, b):
    """{axis: 'better'|'worse'|'same'|'n/a'} and the overall verdict."""
    d = {}
    for ax, (kind, best, thr) in AXES.items():
        x, y = s.get(ax), b.get(ax)
        if x is None or y is None:
            d[ax] = 'n/a'
            continue
        t = _same_thr(x, thr, y)
        diff = x - y
        if abs(diff) <= t:
            d[ax] = 'same'
        else:
            d[ax] = 'better' if (diff < 0) == (best == 'lo') else 'worse'
    worse_c = [a for a, v in d.items() if v == 'worse' and AXES[a][0] == 'corr']
    better_c = [a for a, v in d.items() if v == 'better' and AXES[a][0] == 'corr']
    # speed verdict: "steady" (window-view ms/frame, anchor-independent) is the primary number when both runs have it;
    # otherwise ms and w90 as before (look lane, 2026-11-26; lead's decision)
    prim = ('steady',) if d.get('steady') not in (None, 'n/a') else ('ms', 'w90')
    sp = [d[a] for a in prim if d[a] != 'n/a']
    faster, slower = 'better' in sp and 'worse' not in sp, 'worse' in sp
    if worse_c:
        v = 'WORSE'
    elif better_c and not slower:
        v = 'BETTER'
    elif faster:
        v = 'FASTER-ONLY'
    elif slower:
        v = 'SLOWER-ONLY' if not better_c else 'MIXED'
    else:
        v = 'SAME'
    return d, v, worse_c, better_c


def fmt(v):
    if v is None:
        return '-'
    return f'{v:g}' if isinstance(v, (int, float)) else str(v)


SHOW = ['ms', 'steady', 'w90', 'gpu', 'alive', 'reach', 'last', 'real_k16', 'real_m', 'r_window', 'r_cell', 'r_corridor',
        'r_office', 'r_outdoor', 'g_intro', 'g_window', 'g_cell', 'g_corridor', 'g_block', 'g_office', 's_window', 's_cell',
        'sharp', 'sharp_gap', 'right_gap', 'credits', 'chg', 'glitch', 'black', 'luma',
        'lvar', 'draws', 'disp', 'drop', 'making', 'drop_ind', 'refused_c', 'refused_g', 'untrans', 'notimpl', 'devlost',
        'tdr', 'nocopy', 'warn_min', 'err_min', 'black_frames', 'null_views', 'tex_wait']


def score_line(label, s, base_label=None, b=None):
    out = f"SCORE {label} " + ' '.join(f"{a}={fmt(s.get(a))}" for a in SHOW)
    if b is not None:
        d, v, w, bt = compare(s, b)
        out += f" | vs {base_label}: {v}"
        if w:
            out += ' worse[' + ','.join(f"{a} {fmt(s.get(a))}<-{fmt(b.get(a))}" for a in w) + ']'
        if bt:
            out += ' better[' + ','.join(f"{a} {fmt(s.get(a))}<-{fmt(b.get(a))}" for a in bt) + ']'
        sp = [a for a in ('ms', 'steady', 'w90', 'gpu') if d[a] in ('better', 'worse')]
        if sp:
            out += ' speed[' + ','.join(f"{a} {d[a]} {fmt(s.get(a))}<-{fmt(b.get(a))}" for a in sp) + ']'
    return out


def base_label():
    try:
        return open(BASEF).read().split()[0]
    except (OSError, IndexError):
        return None


_BASE = {}


def base_score(judge_run):
    """The baseline run's axes (judged once per process)."""
    bl = base_label()
    if not bl:
        return None, None
    if bl not in _BASE:
        r = judge_run(bl)
        _BASE[bl] = score(r, os.path.join(EXT, f'vg6_{bl}.log'))
    return bl, _BASE[bl]


def main():
    sys.path.insert(0, H)
    import vg6_judge as J
    args = sys.argv[1:]
    if '--set-base' in args:
        i = args.index('--set-base')
        open(BASEF, 'w').write(args[i + 1] + '\n')
        del args[i:i + 2]
    if '--quick' in args:
        J.QUICK = True
    labels = [a for a in args if not a.startswith('--')]
    bl, b = base_score(J.judge_run)
    rows = {}
    for l in labels:
        r = J.judge_run(l)
        rows[l] = (score(r, os.path.join(EXT, f'vg6_{l}.log')), r['verdict'])
    # table: axis rows, run columns, with a delta mark vs the baseline
    w = 13
    print('axis'.ljust(12) + ''.join(l[:w].rjust(w + 2) for l in labels))
    for a in SHOW:
        cells = []
        for l in labels:
            s = rows[l][0]
            mark = ''
            if b is not None and l != bl:
                d = compare(s, b)[0][a]
                mark = {'better': '+', 'worse': '!', 'same': ' ', 'n/a': ' '}[d]
            cells.append((fmt(s.get(a)) + mark).rjust(w + 2))
        print(a.ljust(12) + ''.join(cells))
    print('verdict'.ljust(12) + ''.join(rows[l][1][:w].rjust(w + 2) for l in labels))
    if b is not None:
        print(f'vs {bl}'.ljust(12) + ''.join((compare(rows[l][0], b)[1] if l != bl else 'BASE')[:w].rjust(w + 2) for l in labels))
    print("(+ better, ! worse than the baseline past the axis threshold)")


if __name__ == '__main__':
    main()
