#!/usr/bin/env python3
"""scene_score.py <ours> <ref> [--mode seq|pool] [--out DIR] [--top K] [--from-world S] [--to-world S]
Our frames vs the real console (the user's video %USERPROFILE%\\gta\\GTAVI-Prologue.mp4, 1080p60), per scene or shot,
with side-by-sides (ours | real) and index.html in harness/test_out/scene_<ref>_<ours>/ (or --out).

<ours>  a run label (ext/shots/vg6_<label>/frame-N.png, times from ext/vg6_<label>.log; world frames only), or a folder
        of PNG/JPG frames (a play recording: ext/playrec/<stamp>/frames; time = the number in the name, else mtime).
<ref>   a preset:  intro     = video 397-486 s at 10 fps, seq mode (M1 opening cutscene, ref/vg6_keys_intro.txt)
                   prologue  = video 462-700 s at 2 fps, pool mode (M2: window, cell, corridor, block, office)
                   all       = video 460-940 s at 2 fps, pool mode (prologue + flashback + outdoor)
        or video:<t0>-<t1>[@fps] (pool unless --mode seq), or a folder of stills (ref/real or ref/real/<scene>; the
        scene = the subfolder, the time = the number in the file name).
Modes
  seq   a cutscene: time runs the same way on both sides. Monotone path through (our frame, reference frame)
        maximising the structure score, penalised (LAMBDA per s) when the reference step differs from our clock step;
        each frame's match = best reference within +-TOL s of console time around its path point. Groups = shots
        (cuts found in the reference). Our cutscene runs ~1 fps but by the clock: save every world frame
        (VICTORY_CAPTURE_WORLD_EVERY=1).
  pool  gameplay: the camera is the player's, so there is no time alignment. Every frame of ours gets its best
        reference frame anywhere in the set (frames under MIN_MATCH are "unmatched"); groups = scenes (named video
        ranges, SCENES). Per scene the top K pairs (distinct reference moments >= 4 s apart) get a side-by-side.
Scores per pair: struct (vg6_judge.structure_score on 160x90, letterbox rows cut: shape only, lighting-insensitive),
ssim, dL (mean L* ours - real, 0-100), dLlo / dLhi (10th / 90th percentile L*: shadows / highlights), da, db (mean a*/b*
shift), dE (of the means), black (% black 16-px tiles, letterbox cut). Per group: means over every matched frame.
Reference frames are cached under ext/intro_ref (never in a repo). intro_score.py <label> = this with the intro preset."""
import argparse
import glob
import html
import json
import os
import re
import subprocess
import sys

import cv2
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vg6_judge as J  # noqa: E402

VIDEO = r'%USERPROFILE%\gta\GTAVI-Prologue.mp4'
CACHE = os.path.join(J.EXT, 'intro_ref')
TOL = 1.0          # seq: +- s of console time around the path point
LAMBDA = 0.08      # seq: path penalty per second of mismatch between reference and clock steps
CUT = 0.45         # seq: structure between consecutive reference frames below this = a cut
MIN_SHOT = 1.0     # seq: shorter shots (fades, flashes) merge into the previous one
CROP = 0.12        # letterbox rows cut top and bottom before scoring
FLAT = 8.0         # grey std under this = a flat frame (fade, white, black, loading)
MIN_MATCH = 0.2    # pool: best structure under this = unmatched
# Named video ranges (s): the scene library ref/scenes.tsv (scene, from, to, what), in story order.
SCENES_TSV = os.path.join(J.H, 'ref', 'scenes.tsv')


def load_scenes(path=SCENES_TSV):
    out = []
    for line in open(path, encoding='utf-8'):
        p = line.rstrip('\r\n').split('\t')
        if line.startswith('#') or len(p) < 3:
            continue
        out.append((float(p[1]), float(p[2]), p[0]))
    return out


SCENES = load_scenes()
PRESETS = {'intro': ('video', 397.0, 486.0, 10, 'seq'), 'prologue': ('video', 462.0, 700.0, 2, 'story'),
           'all': ('video', 380.0, 940.0, 2, 'story')}
W_STRUCT, W_HIST = 0.4, 0.6   # story: scene similarity = 0.4 structure + 0.6 colour/tone histogram (22/23 hand-labelled
#   session frames right with the story order; either alone 10-16/23)
POSE, POSE_AT = 1.0, 0.3   # story: a pose match (structure over POSE_AT) counts extra: same-pose frames (the scripted window view)
#   otherwise lose to a scene of similar colour (t71 window frames went to the office)
NULL = 0.45                   # story: frames whose best scene similarity is under this stay unassigned (loading, menus)


def scene_of(t):
    return next((n for a, b, n in SCENES if a <= t < b), 'other')


def video_frames(t0, t1, fps):
    """[(t, image 480x270)] of the video over [t0, t1) at fps, from a cached extraction covering it (v<a>_<b>_<fps>)."""
    for d in sorted(glob.glob(os.path.join(CACHE, f'v*_*_{fps}'))):
        m = re.match(r'v([\d.]+)_([\d.]+)_\d+$', os.path.basename(d))
        if m and float(m.group(1)) <= t0 and float(m.group(2)) >= t1:
            a = float(m.group(1))
            break
    else:
        a = t0
        d = os.path.join(CACHE, f'v{t0:g}_{t1:g}_{fps}')
        os.makedirs(d, exist_ok=True)
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', str(t0), '-t', str(t1 - t0), '-i', VIDEO, '-vf',
                        f'fps={fps},scale=480:270', '-start_number', '0', os.path.join(d, 'r%04d.png')], check=True)
    out = []
    for i in range(int(round((t0 - a) * fps)), int(round((t1 - a) * fps))):
        im = cv2.imread(os.path.join(d, f'r{i:04d}.png'))
        if im is not None:
            out.append((round(a + i / fps, 2), im))
    return out


def ref_full(t):
    """The video frame at t s, 960x540 (cached)."""
    p = os.path.join(CACHE, 'full', f'r{t:.2f}.png')
    if not os.path.exists(p):
        os.makedirs(os.path.dirname(p), exist_ok=True)
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', f'{t:.3f}', '-i', VIDEO, '-frames:v', '1', '-vf',
                        'scale=960:540', p], check=True)
    return cv2.imread(p)


def crop(im):
    h = im.shape[0]
    return im[int(h * CROP):int(h * (1 - CROP))]


def feat(im):
    """vg6_judge.structure_score's feature map, flattened and normalised: dot product of two = structure_score."""
    g = cv2.cvtColor(cv2.resize(crop(im), (160, 90), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(np.float32)
    g = cv2.GaussianBlur(g, (3, 3), 0)
    m = cv2.GaussianBlur(g, (15, 15), 0)
    f = (g - m) / (np.sqrt(cv2.GaussianBlur((g - m) ** 2, (15, 15), 0)) + 4)
    f = (f - f.mean()) / (f.std() + 1e-6)
    return f.ravel() / np.sqrt(f.size)


def stats(im):
    sm = cv2.resize(crop(im), (240, 104), interpolation=cv2.INTER_AREA)
    lab = cv2.cvtColor(sm, cv2.COLOR_BGR2LAB).astype(np.float32)
    L, a, b = lab[..., 0] * 100 / 255, lab[..., 1] - 128, lab[..., 2] - 128
    return dict(L=float(L.mean()), Llo=float(np.percentile(L, 10)), Lhi=float(np.percentile(L, 90)),
                a=float(a.mean()), b=float(b.mean()), std=float(cv2.cvtColor(sm, cv2.COLOR_BGR2GRAY).std()))


def hist(im):
    """Colour and tone: a*/b* 12x12 + L* 16-bin histograms (Hellinger-normalised; dot product = similarity)."""
    sm = cv2.resize(crop(im), (160, 70), interpolation=cv2.INTER_AREA)
    lab = cv2.cvtColor(sm, cv2.COLOR_BGR2LAB)
    h = cv2.calcHist([lab], [1, 2], None, [12, 12], [96, 160, 96, 160]).ravel()
    lh = cv2.calcHist([lab], [0], None, [16], [0, 256]).ravel()
    v = np.sqrt(np.concatenate([h / (h.sum() + 1e-6), lh / (lh.sum() + 1e-6)]))
    return v / (np.linalg.norm(v) + 1e-9)


def pair(im, rf):
    """Scores of one (ours, real) pair."""
    so, sr = stats(im), stats(rf)
    d = {k: round(so[k] - sr[k], 1) for k in ('L', 'Llo', 'Lhi', 'a', 'b')}
    return dict(struct=round(float(feat(im) @ feat(rf)), 3), ssim=round(J.ssim(im, cv2.resize(rf, (im.shape[1], im.shape[0]))), 3),
                dL=d['L'], dLlo=d['Llo'], dLhi=d['Lhi'], da=d['a'], db=d['b'],
                dE=round(float(np.sqrt(d['L'] ** 2 + d['a'] ** 2 + d['b'] ** 2)), 1),
                black=round(J.black_pct(crop(cv2.resize(im, (1920, 1080)))), 1), L_ours=round(so['L'], 1), L_ref=round(sr['L'], 1))


def caption(im, text, h=34):
    bar = np.zeros((h, im.shape[1], 3), np.uint8)
    cv2.putText(bar, text, (8, h - 11), cv2.FONT_HERSHEY_SIMPLEX, 0.6, (255, 255, 255), 1, cv2.LINE_AA)
    return np.vstack([bar, im])


def side_by_side(path, im, rf, left, right, p, extra=''):
    sbs = np.hstack([caption(cv2.resize(im, (960, 540), interpolation=cv2.INTER_AREA), left), caption(cv2.resize(rf, (960, 540)), right)])
    foot = np.zeros((30, sbs.shape[1], 3), np.uint8)
    cv2.putText(foot, f"struct {p['struct']:.2f}  ssim {p['ssim']:.2f}  dL {p['dL']:+.1f} (shadows {p['dLlo']:+.1f}, highlights "
                f"{p['dLhi']:+.1f})  da {p['da']:+.1f}  db {p['db']:+.1f}  black {p['black']}%  {extra}",
                (8, 21), cv2.FONT_HERSHEY_SIMPLEX, 0.55, (0, 255, 255), 1, cv2.LINE_AA)
    cv2.imwrite(path, np.vstack([sbs, foot]))


# ---------------------------------------------------------------- inputs
def ours_frames(src, w_from, w_to):
    """[(name, t, path)], t = s after the first 3D frame (runs) or from the name / mtime (folders)."""
    if os.path.isdir(src):
        fs = sorted(glob.glob(os.path.join(src, '*.png')) + glob.glob(os.path.join(src, '*.jpg')))
        out = []
        for p in fs:
            m = re.findall(r'\d+', os.path.basename(p))
            out.append((os.path.splitext(os.path.basename(p))[0], float(m[-1]) if m else os.path.getmtime(p), p))
        out.sort(key=lambda x: x[1])
        # a play recording (ext/playrec/<stamp>/frames + run.log): menus and loading before the first 3D frame left out
        log = os.path.join(os.path.dirname(os.path.normpath(src)), 'run.log')
        if os.path.exists(log):
            L = J.parse_log(log)
            first = L['world'][1] if L['world'] else None
            if first is None:   # no VICTORY_CAPTURE_WORLD: the first 5-s window of >= 500 draws/frame, then its first saved frame
                t3d = next((f['t'] - 5 for f in L['frames'] if f['draws'] >= 500), None)
                first = min((n for n, t in L['saved'].items() if t3d is not None and t >= t3d), default=None)
            if first is not None:
                out = [o for o in out if o[1] >= first]
        return out
    L = J.parse_log(os.path.join(J.EXT, f'vg6_{src}.log'))
    if not L['world']:
        sys.exit(f'{src}: no world frame in the log')
    tw, fw = L['world']
    d = os.path.join(J.EXT, 'shots', f'vg6_{src}')
    return [(f'f{n}', round(t - tw, 2), os.path.join(d, f'frame-{n}.png')) for n, t in sorted(L['saved'].items())
            if n >= fw and w_from <= t - tw <= w_to and os.path.exists(os.path.join(d, f'frame-{n}.png'))]


def ref_set(ref):
    """(mode, [(t, image, scene)], label, full(t, scene) -> 960x540 image)."""
    if ref in PRESETS:
        _, t0, t1, fps, mode = PRESETS[ref]
        return mode, [(t, im, scene_of(t)) for t, im in video_frames(t0, t1, fps)], ref, lambda t, s: ref_full(t)
    m = re.match(r'video:([\d.]+)-([\d.]+)(?:@(\d+))?$', ref)
    if m:
        t0, t1, fps = float(m.group(1)), float(m.group(2)), int(m.group(3) or 2)
        return 'pool', [(t, im, scene_of(t)) for t, im in video_frames(t0, t1, fps)], f'v{t0:g}-{t1:g}', lambda t, s: ref_full(t)
    if os.path.isdir(ref):
        items, paths = [], {}
        for p in sorted(glob.glob(os.path.join(ref, '**', '*.*'), recursive=True)):
            if not p.lower().endswith(('.png', '.jpg', '.jpeg')):
                continue
            im = cv2.imread(p)
            n = re.findall(r'\d+', os.path.basename(p))
            if im is None:
                continue
            t = float(n[-1]) if n else float(len(items))
            scene = os.path.basename(os.path.dirname(p))
            items.append((t, cv2.resize(im, (480, 270), interpolation=cv2.INTER_AREA), scene))
            paths[(t, scene)] = p
        return 'pool', items, os.path.basename(os.path.normpath(ref)), lambda t, s: cv2.resize(cv2.imread(paths[(t, s)]), (960, 540))
    sys.exit(f'unknown reference {ref}')


# ---------------------------------------------------------------- seq mode
def sim_matrix(fo, so, fr, sr):
    """Structure when both have texture; with a flat frame (fades) only luma agreement counts, at half weight."""
    S = np.asarray(fo) @ np.asarray(fr).T
    Lo = np.array([s['L'] for s in so])[:, None]
    Lr = np.array([s['L'] for s in sr])[None, :]
    flat = (np.array([s['std'] for s in so])[:, None] < FLAT) | (np.array([s['std'] for s in sr])[None, :] < FLAT)
    return np.where(flat, 0.5 * np.clip(1 - np.abs(Lo - Lr) / 25, -1, 1), S)


def align(S, t_ours, t_ref):
    n, m = S.shape
    r = np.asarray(t_ref)
    upper = np.triu_indices(m, 1)
    score = S[0].copy()
    back = np.zeros((n, m), int)
    for i in range(1, n):
        cand = score[None, :] - LAMBDA * np.abs((r[:, None] - r[None, :]) - (t_ours[i] - t_ours[i - 1]))
        cand[upper] = -np.inf
        back[i] = cand.argmax(1)
        score = S[i] + cand.max(1)
    j = [int(score.argmax())]
    for i in range(n - 1, 0, -1):
        j.append(int(back[i, j[-1]]))
    return j[::-1]


def cut_shots(t_ref, fr):
    cuts = [0] + [k for k in range(1, len(fr)) if float(fr[k] @ fr[k - 1]) < CUT] + [len(fr)]
    step = t_ref[1] - t_ref[0] if len(t_ref) > 1 else 0.1
    out = []
    for a, b in zip(cuts, cuts[1:]):
        if out and t_ref[b - 1] - t_ref[a] + step < MIN_SHOT:
            out[-1] = (out[-1][0], b)
        else:
            out.append((a, b))
    if len(out) > 1 and t_ref[out[0][1] - 1] - t_ref[out[0][0]] + step < MIN_SHOT:
        out[1] = (out[0][0], out[1][1])
        out.pop(0)
    return [(t_ref[a], round(t_ref[b - 1] + step, 2)) for a, b in out]


def run_seq(ours, imo, fo, so, refs, fr, sr, full, out):
    t_ref = [t for t, _, _ in refs]
    S = sim_matrix(fo, so, fr, sr)
    path = align(S, [t for _, t, _ in ours], t_ref)
    rows = []
    for i, (name, t, _) in enumerate(ours):
        j0 = path[i]
        j = max((k for k in range(len(t_ref)) if abs(t_ref[k] - t_ref[j0]) <= TOL + 1e-6), key=lambda k: S[i, k])
        sim = round(float(S[i, j]), 3)
        edge = (j0 == 0 or j0 == len(t_ref) - 1) and sim < 0.3   # before / after the cutscene
        rows.append(dict(i=i, name=name, t=t, path_t=t_ref[j0], ref_t=t_ref[j], sim=sim, struct=round(float(fo[i] @ fr[j]), 3),
                         flat=bool(so[i]['std'] < FLAT), inside=not edge))
    groups = []
    for k, (s0, s1) in enumerate(cut_shots(t_ref, fr)):
        mine = [r for r in rows if r['inside'] and s0 <= r['ref_t'] < s1]
        g = dict(k=k, name=f'shot {k}', t0=s0, t1=s1, n=len(mine), pairs=[])
        if mine:
            best = max(mine, key=lambda r: (not r['flat'], r['sim']))
            g['pairs'].append(emit(out, f'shot_{k:02d}.png', imo[best['i']], full(best['ref_t'], None), best['name'], best['t'],
                                   best['ref_t'], f"shot {k} [{s0:.1f}-{s1:.1f}]", f'frames in shot {len(mine)}'))
            g['mean_struct'] = round(float(np.mean([r['struct'] for r in mine])), 3)
        groups.append(g)
    return groups, rows


# ---------------------------------------------------------------- pool mode
def run_pool(ours, imo, fo, so, refs, fr, sr, full, out, top, hints=None):
    S = np.asarray(fo) @ np.asarray(fr).T
    tr = np.array([t for t, _, _ in refs])
    rows = []
    for i, (name, t, _) in enumerate(ours):
        h = (hints or {}).get(name)
        if hints is not None and h is None:
            continue
        if h:   # a hand-given video window for this frame: best match inside it, kept whatever its score
            sel = np.where((tr >= h[0]) & (tr <= h[1]))[0]
            j = int(sel[S[i, sel].argmax()])
            ok = True
        else:
            j = int(S[i].argmax())
            ok = so[i]['std'] >= FLAT and S[i, j] >= MIN_MATCH
        rows.append(dict(i=i, name=name, t=t, ref_t=refs[j][0], scene=refs[j][2] if ok else '-', struct=round(float(S[i, j]), 3),
                         flat=bool(so[i]['std'] < FLAT), dL=round(so[i]['L'] - sr[j]['L'], 1), dLlo=round(so[i]['Llo'] - sr[j]['Llo'], 1)))
    groups = []
    for k, scene in enumerate(dict.fromkeys(s for _, _, s in refs)):
        mine = sorted((r for r in rows if r['scene'] == scene), key=lambda r: -r['struct'])
        g = dict(k=k, name=scene, t0=min(t for t, _, s in refs if s == scene), t1=max(t for t, _, s in refs if s == scene),
                 n=len(mine), pairs=[])
        if mine:
            g['mean_struct'] = round(float(np.mean([r['struct'] for r in mine])), 3)
            g['mean_dL'] = round(float(np.mean([r['dL'] for r in mine])), 1)
            g['mean_dLlo'] = round(float(np.mean([r['dLlo'] for r in mine])), 1)
            used = []
            for r in mine:
                if len(g['pairs']) >= top:
                    break
                if any(abs(r['ref_t'] - u) < 4 for u in used):
                    continue
                used.append(r['ref_t'])
                g['pairs'].append(emit(out, f"{scene}_{len(g['pairs'])}.png", imo[r['i']], full(r['ref_t'], scene), r['name'], r['t'],
                                       r['ref_t'], scene, f"{len(mine)} frames matched {scene}"))
        groups.append(g)
    return groups, rows


# ---------------------------------------------------------------- story mode
def story_labels(fo, ho, so, refs, fr, hr):
    """Scene of every frame of ours (None = unassigned), in story order: per frame and scene, the mean of its 3 best
    similarities (W_STRUCT structure + W_HIST histogram) to that scene's reference frames; then a monotone path over
    the scenes (gameplay only moves forward) maximising the scene scores centred per frame. Flat frames and frames whose
    best similarity is under NULL stay unassigned and do not move the path. Returns (labels, per-frame best ref index)."""
    scenes = [c for c in dict.fromkeys(s for _, _, s in refs) if c != 'other']   # outside the library: never a label
    idx = {c: np.array([k for k, r in enumerate(refs) if r[2] == c]) for c in scenes}
    St = np.asarray(fo) @ np.asarray(fr).T
    Sim = W_STRUCT * St + W_HIST * (np.asarray(ho) @ np.asarray(hr).T) + POSE * np.maximum(St - POSE_AT, 0)
    M = np.array([[np.sort(Sim[i, idx[c]])[-3:].mean() for c in scenes] for i in range(len(fo))])
    live = [i for i in range(len(fo)) if so[i]['std'] >= FLAT and M[i].max() >= NULL]
    labels, best = [None] * len(fo), [int(Sim[i].argmax()) for i in range(len(fo))]
    if not live:
        return labels, best
    C = M[live] - M[live].mean(1, keepdims=True)
    n, m = C.shape
    sc, back = C[0].copy(), np.zeros((n, m), int)
    for i in range(1, n):
        arg = np.array([int(np.argmax(sc[:j + 1])) for j in range(m)])
        back[i] = arg
        sc = C[i] + sc[arg]
    j = [int(sc.argmax())]
    for i in range(n - 1, 0, -1):
        j.append(int(back[i, j[-1]]))
    for i, k in zip(live, j[::-1]):
        labels[i] = scenes[k]
        best[i] = int(idx[scenes[k]][Sim[i, idx[scenes[k]]].argmax()])
    return labels, best


def scene_stats(labels, best, imo, so, refs, sr, fo, fr):
    """Per scene: frames of ours, mean structure to their best reference frame, and our mean stats minus the median of
    the scene's reference frames (pose-independent: dL, shadows dLlo, highlights dLhi, da, db), mean black %."""
    out = {}
    for c in dict.fromkeys(s for _, _, s in refs):
        mine = [i for i, l in enumerate(labels) if l == c]
        if not mine:
            continue
        rs = [sr[k] for k, r in enumerate(refs) if r[2] == c and sr[k]['std'] >= FLAT]
        med = {k: float(np.median([x[k] for x in rs])) for k in ('L', 'Llo', 'Lhi', 'a', 'b')}
        mo = {k: float(np.mean([so[i][k] for i in mine])) for k in ('L', 'Llo', 'Lhi', 'a', 'b')}
        d = {k: round(mo[k] - med[k], 1) for k in med}
        out[c] = dict(n=len(mine), struct=round(float(np.mean([fo[i] @ fr[best[i]] for i in mine])), 3), dL=d['L'],
                      dLlo=d['Llo'], dLhi=d['Lhi'], da=d['a'], db=d['b'],
                      dE=round(float(np.sqrt(d['L'] ** 2 + d['a'] ** 2 + d['b'] ** 2)), 1),
                      black=round(float(np.mean([J.black_pct(crop(cv2.resize(imo[i], (1920, 1080)))) for i in mine])), 1))
    return out


def run_story(ours, imo, fo, so, refs, fr, sr, full, out, top):
    ho, hr = [hist(im) for im in imo], [hist(im) for _, im, _ in refs]
    labels, best = story_labels(fo, ho, so, refs, fr, hr)
    agg = scene_stats(labels, best, imo, so, refs, sr, fo, fr)
    rows = [dict(i=i, name=ours[i][0], t=ours[i][1], scene=labels[i] or '-', ref_t=refs[best[i]][0],
                 struct=round(float(fo[i] @ fr[best[i]]), 3), flat=bool(so[i]['std'] < FLAT)) for i in range(len(ours))]
    groups = []
    for k, c in enumerate(dict.fromkeys(s for _, _, s in refs)):
        mine = sorted((r for r in rows if r['scene'] == c), key=lambda r: -r['struct'])
        ts = [t for t, _, s in refs if s == c]
        g = dict(k=k, name=c, t0=min(ts), t1=max(ts), n=len(mine), pairs=[], agg=agg.get(c))
        used = []
        for r in mine:
            if len(g['pairs']) >= top:
                break
            if any(abs(r['ref_t'] - u) < 4 for u in used):
                continue
            used.append(r['ref_t'])
            a = agg[c]
            g['pairs'].append(emit(out, f"{c}_{len(g['pairs'])}.png", imo[r['i']], full(r['ref_t'], c), r['name'], r['t'], r['ref_t'], c,
                                   f"scene {c}: n {a['n']} dL {a['dL']:+} da {a['da']:+} db {a['db']:+}"))
        groups.append(g)
    return groups, rows


def story_scores(src, ref='all', upto=None, frames_out=None):
    """For vg6_judge: {scene: dict(n, struct, dL, dLlo, dLhi, da, db, dE, black)} of a run label or frames folder (no
    pictures written). At most 200 world frames (evenly thinned). upto: the last scene the run can reach (scripted runs:
    'cell'); without it a dark render of one scene can be labelled as a later scene of similar colour. frames_out (a
    list): filled with (frame name, path, scene or None) of the frames scored (tile_score.py)."""
    refs, fr, sr, hr = library(ref)
    if upto:   # the scenes a run can reach (its key script): the library up to and including <upto>
        names = [n for _, _, n in SCENES]
        if upto in names:
            keep = [k for k, r in enumerate(refs) if r[2] in names[:names.index(upto) + 1]]
            refs, fr, sr, hr = [refs[k] for k in keep], [fr[k] for k in keep], [sr[k] for k in keep], [hr[k] for k in keep]
    ours = ours_frames(src, -2.0, 1e9)
    ours = ours[::-(-len(ours) // 200)] if ours else ours
    imo = [cv2.imread(p) for _, _, p in ours]
    keep = [i for i, im in enumerate(imo) if im is not None]
    ours, imo = [ours[i] for i in keep], [imo[i] for i in keep]
    if not imo:
        return {}
    fo, so = [feat(im) for im in imo], [stats(im) for im in imo]
    labels, best = story_labels(fo, [hist(im) for im in imo], so, refs, fr, hr)
    if frames_out is not None:
        frames_out.extend((o[0], o[2], l) for o, l in zip(ours, labels))
    return scene_stats(labels, best, imo, so, refs, sr, fo, fr)


_LIB = {}


def library(ref):
    """(refs, structure features, stats, histograms) of a reference set without flat frames, cached per process and on
    disk (ext/intro_ref/lib_<ref>.npz, rebuilt when ref/scenes.tsv or this file is newer)."""
    if ref in _LIB:
        return _LIB[ref]
    _, refs, _, _ = ref_set(ref)
    p = os.path.join(CACHE, f'lib_{re.sub(r"[^A-Za-z0-9.-]", "_", ref)}.npz')
    fresh = os.path.exists(p) and os.path.getmtime(p) > max(os.path.getmtime(SCENES_TSV), os.path.getmtime(__file__))
    if fresh:
        z = np.load(p, allow_pickle=True)
        if len(z['t']) == len(refs):
            keep = list(z['keep'])
            out = ([refs[k] for k in keep], list(z['fr']), list(z['sr']), list(z['hr']))
            _LIB[ref] = out
            return out
    sr_all = [stats(im) for _, im, _ in refs]
    keep = [k for k in range(len(refs)) if sr_all[k]['std'] >= FLAT]
    refs = [refs[k] for k in keep]
    fr, sr, hr = [feat(im) for _, im, _ in refs], [sr_all[k] for k in keep], [hist(im) for _, im, _ in refs]
    np.savez(p, t=np.array([0] * len(sr_all)), keep=np.array(keep), fr=np.array(fr), sr=np.array(sr, dtype=object), hr=np.array(hr))
    _LIB[ref] = (refs, fr, sr, hr)
    return _LIB[ref]


def emit(out, png, im, rf, name, t, ref_t, what, extra):
    p = pair(im, rf)
    side_by_side(os.path.join(out, png), im, rf, f'ours {name} +{t:.1f}s', f'real {ref_t:.1f}s  {what}', p, extra)
    p.update(png=png, ours=name, t=t, ref_t=ref_t)
    return p


# ---------------------------------------------------------------- report
def report(out, title, summ, groups, rows):
    e = html.escape
    h = [f'<!doctype html><meta charset="utf-8"><title>{e(title)}</title>',
         '<style>body{font:14px sans-serif;background:#111;color:#ddd}td,th{padding:2px 6px;border-bottom:1px solid #333}'
         'img{max-width:100%}table{border-collapse:collapse}a{color:#8cf}</style>',
         f'<h2>{e(title)}</h2><pre>{e(json.dumps(summ))}</pre>']
    if os.path.exists(os.path.join(out, 'align.png')):
        h.append('<img src="align.png">')
    h.append('<table><tr><th>group</th><th>video s</th><th>our frames</th><th>pair</th><th>struct</th><th>ssim</th><th>dL</th>'
             '<th>shadows</th><th>highlights</th><th>da</th><th>db</th><th>black%</th></tr>')
    for g in groups:
        if not g['pairs']:
            h.append(f"<tr><td>{e(g['name'])}</td><td>{g['t0']:.1f}-{g['t1']:.1f}</td><td>0</td><td colspan=9>not seen</td></tr>")
        for p in g['pairs']:
            h.append(f"<tr><td><a href='#{e(p['png'])}'>{e(g['name'])}</a></td><td>{g['t0']:.1f}-{g['t1']:.1f}</td><td>{g['n']}</td>"
                     f"<td>{e(p['ours'])} / {p['ref_t']:.1f}s</td><td>{p['struct']}</td><td>{p['ssim']}</td><td>{p['dL']:+}</td>"
                     f"<td>{p['dLlo']:+}</td><td>{p['dLhi']:+}</td><td>{p['da']:+}</td><td>{p['db']:+}</td><td>{p['black']}</td></tr>")
    h.append('</table>')
    for g in groups:
        for p in g['pairs']:
            h.append(f"<h3 id='{e(p['png'])}'>{e(g['name'])}: {e(p['ours'])} vs {p['ref_t']:.1f} s</h3><img src='{e(p['png'])}'>")
    h.append('<h3>frames</h3><table><tr>' + ''.join(f'<th>{k}</th>' for k in rows[0] if k != 'i') + '</tr>')
    for r in rows:
        h.append('<tr>' + ''.join(f'<td>{e(str(v))}</td>' for k, v in r.items() if k != 'i') + '</tr>')
    h.append('</table>')
    with open(os.path.join(out, 'index.html'), 'w', encoding='utf-8') as f:
        f.write('\n'.join(h))


def align_plot(out, rows, t0, t1, cuts):
    W, Hh = 900, 360
    pl = np.full((Hh, W, 3), 255, np.uint8)
    lo, hi = min(0, rows[0]['t']), max(r['t'] for r in rows) + 1
    X = lambda t: int(40 + (t - lo) / (hi - lo) * (W - 60))
    Y = lambda r: int(Hh - 30 - (r - t0) / (t1 - t0) * (Hh - 60))
    for c in cuts:
        cv2.line(pl, (40, Y(c)), (W - 20, Y(c)), (225, 225, 225), 1)
    for r in rows:
        cv2.circle(pl, (X(r['t']), Y(r['ref_t'])), 3, (0, 160, 0) if r['inside'] and not r['flat'] else (160, 160, 160), -1)
    cv2.putText(pl, 'x: our seconds after the first 3D frame   y: video seconds (grey lines = reference cuts)', (40, Hh - 8),
                cv2.FONT_HERSHEY_SIMPLEX, 0.45, (0, 0, 0), 1, cv2.LINE_AA)
    cv2.imwrite(os.path.join(out, 'align.png'), pl)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('ours')
    ap.add_argument('ref')
    ap.add_argument('--mode', choices=('seq', 'pool', 'story'))
    ap.add_argument('--out')
    ap.add_argument('--top', type=int, default=3, help='pool: side-by-sides per scene (default 3)')
    ap.add_argument('--hints', help='pool: file of "<frame name> <t0> <t1>" lines: only these frames, each matched inside its video '
                    'window (s); for player-camera footage where the best match anywhere picks the wrong place')
    ap.add_argument('--from-world', type=float, default=-2.0)
    ap.add_argument('--to-world', type=float, default=1e9)
    a = ap.parse_args(argv)
    mode, refs, rname, full = ref_set(a.ref)
    mode = a.mode or mode
    oname = os.path.basename(os.path.normpath(os.path.dirname(a.ours) if os.path.basename(os.path.normpath(a.ours)) == 'frames' else a.ours))
    out = a.out or os.path.join(J.H, 'test_out', f'scene_{rname}_{oname}')
    os.makedirs(out, exist_ok=True)
    ours = ours_frames(a.ours, a.from_world, a.to_world)
    if len(ours) < 1:
        sys.exit(f'{a.ours}: no frames')
    imo = [cv2.imread(p) for _, _, p in ours]
    keep = [i for i, im in enumerate(imo) if im is not None]
    ours, imo = [ours[i] for i in keep], [imo[i] for i in keep]
    fo, so = [feat(im) for im in imo], [stats(im) for im in imo]
    fr, sr = [feat(im) for _, im, _ in refs], [stats(im) for _, im, _ in refs]
    if mode == 'story':
        groups, rows = run_story(ours, imo, fo, so, refs, fr, sr, full, out, a.top)
    elif mode == 'seq':
        groups, rows = run_seq(ours, imo, fo, so, refs, fr, sr, full, out)
        align_plot(out, rows, refs[0][0], refs[-1][0], [g['t0'] for g in groups])
    else:
        hints = None
        if a.hints:
            hints = {}
            for line in open(a.hints, encoding='utf-8'):
                p = line.split('#')[0].split()
                if len(p) == 3:
                    hints[p[0]] = (float(p[1]), float(p[2]))
        groups, rows = run_pool(ours, imo, fo, so, refs, fr, sr, full, out, a.top, hints)
    seen = [g for g in groups if g['pairs']]
    allp = [p for g in seen for p in g['pairs']]
    summ = dict(ours=a.ours, ref=a.ref, mode=mode, frames=len(ours), groups=len(groups), seen=len(seen),
                struct=round(float(np.mean([p['struct'] for p in allp])), 3) if allp else None,
                ssim=round(float(np.mean([p['ssim'] for p in allp])), 3) if allp else None,
                dL=round(float(np.mean([p['dL'] for p in allp])), 1) if allp else None,
                dLlo=round(float(np.mean([p['dLlo'] for p in allp])), 1) if allp else None)
    with open(os.path.join(out, 'scene.json'), 'w') as f:
        json.dump(dict(summary=summ, groups=groups, frames=rows), f, indent=1)
    report(out, f'{oname} vs the real console ({a.ref}, {mode})', summ, groups, rows)
    print(f"SCENE {oname} vs {a.ref} ({mode}) frames={summ['frames']} seen {summ['seen']}/{summ['groups']} struct={summ['struct']} "
          f"ssim={summ['ssim']} dL={summ['dL']} shadows={summ['dLlo']} out={out}")
    for g in groups:
        if g.get('agg'):
            a_ = g['agg']
            print(f"  {g['name']:>10} SCENE n={a_['n']} struct {a_['struct']:.2f} dL {a_['dL']:+.1f} shadows {a_['dLlo']:+.1f} "
                  f"highlights {a_['dLhi']:+.1f} da {a_['da']:+.1f} db {a_['db']:+.1f} dE {a_['dE']} black {a_['black']}")
        if not g['pairs']:
            print(f"  {g['name']:>10} {g['t0']:6.1f}-{g['t1']:6.1f} not seen")
        for p in g['pairs']:
            print(f"  {g['name']:>10} {g['t0']:6.1f}-{g['t1']:6.1f} n={g['n']:3d} {p['ours']:>8} @{p['t']:7.1f} ~{p['ref_t']:6.1f} struct {p['struct']:.2f} "
                  f"ssim {p['ssim']:.2f} dL {p['dL']:+5.1f} shadows {p['dLlo']:+5.1f} highlights {p['dLhi']:+5.1f} da {p['da']:+5.1f} db {p['db']:+5.1f} black {p['black']}")


if __name__ == '__main__':
    main()
