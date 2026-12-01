#!/usr/bin/env python3
"""tile_score.py <run label> [<run label> ...] [--upto cell] [--frames]: before/after scoring of the TILE defects
(BET 1: Lucia's orange stripes / black silhouette, the bottom-edge blocks), per scene of the run.

Per saved world frame (scaled to the 2560x1440 render, whose lighting tiles are 8 px):
  stripes  long luminance edges (|step| > 20 over >= 32 px in a line) lying ON the 8-px tile grid (rows/columns 7|0 mod 8)
           minus the off-grid rate (rows 2-5 mod 8), above the bottom band, in thousands of edge pixels. Natural edges
           fall on any row, so they cancel; tile bands do not. Real console (video 476 s): 0.0; our window view 0-0.9;
           the cell view with the striped silhouette 0.7-1.3; tlfix1's lit Lucia 0.0.
  bottom   the same in the bottom band (render rows 1240-1440), edges both ways, |step| > 8 over >= 8 px (the blocks are
           8-16 px): the block garbage along the bottom edge. Real 0.04; window views 0.1-2.5 (rtoff1 1.1, t71 f1287
           2.5), cell views 0.8; tlfix1 0.07.
  lucia    mean L* of the figure box of the cell view (x 210-890, y 260-1080 of the 1920x1080 frame), only for frames
           labelled cell: the black silhouette reads low.
Scenes come from scene_score.story_scores (ref/scenes.tsv), up to --upto (default cell). Also printed from the run's
SCORE line: g_window, g_cell, r_cell. With two or more labels the first is the baseline and a delta line follows.
Images stay local (ext/shots); nothing is written but stdout."""
import argparse
import os
import re
import sys

import cv2
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scene_score as S  # noqa: E402

BOTTOM = 1240   # render rows from here down = the bottom band


def grid_edges(g, T, run, axis):
    """(on-grid, off-grid) long-edge pixels per line along <axis> (0: horizontal edges between rows) of a 2560-wide
    grey image."""
    d = (np.abs(np.diff(g, axis=axis)) > T).astype(np.uint8)
    if axis == 1:
        d = d.T
    per = cv2.erode(d, np.ones((1, run), np.uint8)).sum(axis=1).astype(np.float64)
    idx = np.arange(per.size) % 8
    return per[(idx == 7) | (idx == 0)].sum() / 2, per[(idx >= 2) & (idx <= 5)].sum() / 4


def frame_scores(im):
    g = cv2.resize(cv2.cvtColor(im, cv2.COLOR_BGR2GRAY), (2560, 1440), interpolation=cv2.INTER_CUBIC).astype(np.float32)
    top, bot = g[:BOTTOM], g[BOTTOM:]
    on_h, off_h = grid_edges(top, 20, 32, 0)
    on_v, off_v = grid_edges(top, 20, 32, 1)
    stripes = (max(0.0, on_h - off_h) + max(0.0, on_v - off_v)) / 1000
    on_b, off_b = grid_edges(bot, 8, 8, 1)
    on_bh, off_bh = grid_edges(bot, 8, 8, 0)
    bottom = (max(0.0, on_b - off_b) + max(0.0, on_bh - off_bh)) / 1000
    sm = cv2.resize(im, (1920, 1080))
    lucia = float(cv2.cvtColor(sm[260:1080, 210:890], cv2.COLOR_BGR2LAB)[..., 0].mean() * 100 / 255)
    return round(stripes, 2), round(bottom, 2), round(lucia, 1)


def score_line(label):
    from vg6_judge import H
    line = ''
    for l in open(os.path.join(H, 'vg6_history.txt'), encoding='utf-8', errors='replace'):
        if l.split()[1:3] == ['SCORE', label]:
            line = l
    return {k: v for k, v in re.findall(r'\b(g_window|g_cell|r_cell|r_window)=(\S+)', line)}


def run_scores(label, upto, show):
    frames = []
    S.story_scores(label, upto=upto, frames_out=frames)
    per = {}
    for name, path, scene in frames:
        im = cv2.imread(path)
        if im is None or scene is None:
            continue
        st, bo, lu = frame_scores(im)
        per.setdefault(scene, []).append((st, bo, lu if scene == 'cell' else None, name))
        if show:
            print(f'  {label} {name} {scene:8} stripes {st:5.2f} bottom {bo:5.2f}' + (f' lucia L* {lu:5.1f}' if scene == 'cell' else ''))
    out = {}
    for sc, v in per.items():
        lu = [x[2] for x in v if x[2] is not None]
        out[sc] = dict(n=len(v), stripes=round(float(np.mean([x[0] for x in v])), 2),
                       stripes_max=round(float(np.max([x[0] for x in v])), 2), bottom=round(float(np.mean([x[1] for x in v])), 2),
                       lucia=round(float(np.mean(lu)), 1) if lu else None)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('labels', nargs='+')
    ap.add_argument('--upto', default='cell')
    ap.add_argument('--frames', action='store_true', help='one line per frame too')
    a = ap.parse_args()
    res = {}
    for l in a.labels:
        res[l] = run_scores(l, a.upto, a.frames)
        sc = score_line(l)
        print(f'TILES {l} ' + ' | '.join(f"{s}: n{v['n']} stripes {v['stripes']} (max {v['stripes_max']}) bottom {v['bottom']}"
                                         + (f" lucia L* {v['lucia']}" if v['lucia'] is not None else '') for s, v in res[l].items())
              + (' | ' + ' '.join(f'{k}={v}' for k, v in sc.items()) if sc else ''))
    base = a.labels[0]
    for l in a.labels[1:]:
        parts = []
        for s in res[l]:
            if s in res[base]:
                b, x = res[base][s], res[l][s]
                parts.append(f"{s}: stripes {x['stripes'] - b['stripes']:+.2f} bottom {x['bottom'] - b['bottom']:+.2f}"
                             + (f" lucia {x['lucia'] - b['lucia']:+.1f}" if x['lucia'] is not None and b['lucia'] is not None else ''))
        print(f'DELTA {l} vs {base}: ' + ' | '.join(parts))


if __name__ == '__main__':
    main()
