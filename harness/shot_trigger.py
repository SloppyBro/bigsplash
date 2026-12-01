#!/usr/bin/env python3
"""shot_trigger.py <shot dir> <capture dir> <log> (--scene NAME [--frames K] | --event loading-end) [--file F] [--replay]
Takes a frame shot at a CONTENT moment instead of a frame count: world-relative counts drift between runs (world at
f1103 vs f1135; key input is timed by the clock), so VICTORY_SHOT_AT misses scenes. Runs beside the game (vg6_run.sh
starts it with VG6_SHOT_SCENE / VG6_SHOT_EVENT and VICTORY_SHOT), reads the frames the run saves into <capture dir>
(frame-N.png; VICTORY_CAPTURE_WORLD_EVERY sets how often) and, when the trigger holds, drops <shot dir>/<F> (default
`take`: the layer takes the shot at its next frame; with `--file go` and <shot dir> = VICTORY_RECORD, a CGBJ record
starts). Then it exits.

  --scene NAME[,NAME2...]  a list fires in order: the next target is looked for once the layer has taken the previous
                 shot (one more <shot dir>/shot-*/done, at most 15 min), starting from the previous target's scene.
                 Each target: the scene library (ref/scenes.tsv, scene_score.py) recognises NAME for K (default 2) saved world frames
                 in a row: per frame, the scene scores (structure + colour histogram + pose bonus, mean of the 3 best
                 reference frames) over the scenes up to NAME in story order, centred; NAME must be the best and the
                 frame's best similarity >= scene_score.NULL.
  --event loading-end   the first bright frame (mean luma > 25) after a black one (< 8) after the world started
                 (the frame after a skip's loading screen; vg6_judge.scene_step's rule).
  --replay       offline check on a finished run: go through the saved frames in order, print where it would trigger.
  --ref R        the reference set (default env VG6_SHOT_REF, else all = video 380-940 s). The user-save scenes after
                 940 s (station, lucia, counselor, montage, bridge, montage2, boat; golden frames gs2_counsel/bridge/boat)
                 need --ref video:940-1240 (vg6_run passes the env through).
Prints "shot_trigger: take at frame N (...)" (vg6_run.sh keeps it in <log>.trigger)."""
import argparse
import glob
import os
import re
import sys
import time

import cv2
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scene_score as S  # noqa: E402
import vg6_judge as J  # noqa: E402


class SceneRule:
    """Online story order: candidates are the scenes from the latest one recognised (K frames in a row) up to NAME,
    so a dark cell view cannot fall back to the (dark) intro once the window was seen; NAME must lead the next one by
    MARGIN for K frames in a row."""
    MARGIN = 0.02

    def __init__(self, name, k, start=None, ref='all', lead=None):
        names = [n for _, _, n in S.SCENES]
        for n in (name, start):
            if n is not None and n not in names:
                sys.exit(f'shot_trigger: unknown scene {n} (ref/scenes.tsv: {", ".join(names)})')
        refs, fr, sr, hr = S.library(ref)
        if not any(r[2] == name for r in refs):
            sys.exit(f'shot_trigger: scene {name} has no reference frames in {ref} (use --ref / VG6_SHOT_REF)')
        lo = names.index(start) if start else 0   # a list's next target starts from the previous one
        keep = [i for i, r in enumerate(refs) if r[2] in names[lo:names.index(name) + 1]]
        self.scenes = [c for c in dict.fromkeys(refs[i][2] for i in keep)]
        self.fr, self.hr = np.array([fr[i] for i in keep]), np.array([hr[i] for i in keep])
        lab = [refs[i][2] for i in keep]
        self.idx = {c: np.array([j for j, l in enumerate(lab) if l == c]) for c in self.scenes}
        self.name, self.k, self.floor, self.last, self.run = name, k, 0, None, 0
        if lead is not None:
            self.MARGIN = lead
        self.last_scores = str()

    def __call__(self, im):
        if S.stats(im)['std'] < S.FLAT:
            return None   # fades and loading screens neither count nor break a run
        st = self.fr @ S.feat(im)
        sim = S.W_STRUCT * st + S.W_HIST * (self.hr @ S.hist(im)) + S.POSE * np.maximum(st - S.POSE_AT, 0)
        m = {c: float(np.sort(sim[self.idx[c]])[-3:].mean()) for c in self.scenes[self.floor:]}
        order = sorted(m, key=m.get, reverse=True)
        best = order[0]
        self.last_scores = ' '.join(f'{c}:{m[c]:.3f}' for c in order[:3])
        lead = m[best] - (m[order[1]] if len(order) > 1 else 0)
        if max(m.values()) < S.NULL or (best == self.name and lead < self.MARGIN):
            self.last, self.run = None, 0
            return None
        self.run = self.run + 1 if best == self.last else 1
        self.last = best
        if self.run >= self.k:
            if best == self.name:
                why = ' '.join(f'{c}:{m[c]:.3f}' for c in order[:3])
                return f'scene {self.name} x{self.run} (floor {self.scenes[self.floor]}; {why})'
            self.floor = max(self.floor, self.scenes.index(best))
        return None


class LoadingEnd:
    def __init__(self):
        self.dark = False

    def __call__(self, im):
        m = float(cv2.cvtColor(im, cv2.COLOR_BGR2GRAY)[::4, ::4].mean())
        if m < 8:
            self.dark = True
            return None
        return f'first bright frame after loading (mean luma {m:.0f})' if self.dark and m > 25 else None


def world_frame(log):
    try:
        L = J.parse_log(log)
    except OSError:
        return None
    if L['world']:
        return L['world'][1]
    # no VICTORY_CAPTURE_WORLD (a play recording): the first 5-s window of >= 500 draws/frame, its first saved frame
    t3d = next((f['t'] - 5 for f in L['frames'] if f['draws'] >= 500), None)
    first = min((n for n, t in L['saved'].items() if t3d is not None and t >= t3d), default=None)
    return first - 1 if first is not None else None


def frames_in(d):
    out = []
    for p in glob.glob(os.path.join(d, 'frame-*.png')):
        m = re.match(r'frame-(\d+)\.png$', os.path.basename(p))
        if m:
            out.append((int(m.group(1)), p))
    return sorted(out)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('shot_dir')
    ap.add_argument('capture_dir')
    ap.add_argument('log')
    ap.add_argument('--scene')
    ap.add_argument('--frames', type=int, default=2)
    ap.add_argument('--event', choices=('loading-end',))
    ap.add_argument('--replay', action='store_true')
    ap.add_argument('--file', default='take', help='the trigger file dropped into <shot dir> (default take; CGBJ records: go)')
    ap.add_argument('--ref', default=os.environ.get('VG6_SHOT_REF') or 'all',
                    help="the reference set the scenes are recognised in (scene_score.ref_set; default env VG6_SHOT_REF, "
                         "else 'all' = video 380-940 s, the prologue from save_menu_v1). User-save scenes (after 940 s: "
                         "station, counselor, bridge, boat): video:940-1240")
    ap.add_argument('--lead', type=float, default=float(os.environ.get('VG6_SHOT_LEAD') or SceneRule.MARGIN),
                    help='how far the target scene must lead the next one, per frame (default env VG6_SHOT_LEAD, else '
                         '0.02). User-save goldens use 0.1: true counselor/bridge frames lead by 0.2-0.4, the two false '
                         'fires seen offline (p9us1 f1133, brlc3 f4271) by 0.02-0.06')
    a = ap.parse_args()
    if not a.scene and not a.event:
        sys.exit('shot_trigger: --scene or --event')
    targets = a.scene.split(',') if a.scene else [None]
    ti = 0

    def make(i):
        return SceneRule(targets[i], a.frames, targets[i - 1] if i else None, a.ref, a.lead) if a.scene else LoadingEnd()

    def shots_done():
        return len(glob.glob(os.path.join(a.shot_dir, 'shot-*', 'done')))

    rule, seen, w, waiting = make(0), set(), None, None
    deadline = 0.0
    beat = time.time()
    while True:
        if waiting is not None:   # a list: the next target only after the layer took the shot (or 15 min)
            # the next target once the shot is done (one more shot-*/done), or the trigger file was consumed and no
            # shot-* folders are made at all (CGBJ records), or after 15 min
            consumed = not os.path.exists(os.path.join(a.shot_dir, a.file)) and not glob.glob(os.path.join(a.shot_dir, 'shot-*'))
            if shots_done() > waiting or consumed or time.time() > deadline:
                waiting = None
                # frames saved while the shot was taken are old by now: the next target looks only at new ones
                # (REVIEW_CODE2 #22)
                seen.update(n for n, _ in frames_in(a.capture_dir))
            else:
                time.sleep(1.0)
                continue
        if w is None:
            w = world_frame(a.log)
        if w is not None:
            for n, p in frames_in(a.capture_dir):
                if n in seen or n <= w:
                    continue
                if not a.replay:   # let the writer finish the PNG: wait only for a file younger than 0.3 s
                    # (verify 11-30: a fixed 0.3 s per frame, with frames saved every ~0.3 s, put the trigger 5 s
                    # behind the game by f1657 of gs2_counsel1, and the record missed a 3-s shot)
                    age = time.time() - os.path.getmtime(p)
                    if age < 0.3:
                        time.sleep(0.3 - age)
                im = cv2.imread(p)
                if im is None:
                    continue
                seen.add(n)
                why = rule(im)
                if why:
                    if not a.replay:
                        os.makedirs(a.shot_dir, exist_ok=True)
                        waiting, deadline = shots_done(), time.time() + 900
                        open(os.path.join(a.shot_dir, a.file), 'w').write(f'frame {n}: {why}\n')
                    print(f'shot_trigger: take at frame {n} (world+{n - w} frames): {why}', flush=True)
                    ti += 1
                    if ti == len(targets):
                        return
                    rule = make(ti)
                    if waiting is not None:
                        break   # wait for the shot before looking at more frames
        if not a.replay and time.time() - beat >= 60:   # heartbeat (look lane, 2026-11-26: shotc1's log was empty)
            beat = time.time()
            last = max(seen) if seen else None
            print(f'shot_trigger: alive: world frame {w}, {len(seen)} saved frames looked at, last f{last}, looking for '
                  f'{targets[ti] or a.event}' + (f', floor {rule.scenes[rule.floor]}, scores {rule.last_scores}'
                                                 if a.scene else ''), flush=True)
        if a.replay and waiting is None and all(n in seen or n <= (w or 0) for n, _ in frames_in(a.capture_dir)):
            print(f'shot_trigger: never ({targets[ti] or a.event}; {len(seen)} world frames looked at)')
            return
        time.sleep(0.25 if not a.replay else 0)   # poll (was 1 s; verify 11-30: latency for short shots)

if __name__ == '__main__':
    main()
