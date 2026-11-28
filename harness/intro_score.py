#!/usr/bin/env python3
"""intro_score.py <label> [scene_score options]: M1, the opening cutscene of a run (keys ref/vg6_keys_intro.txt, every
world frame saved: VICTORY_CAPTURE_WORLD_EVERY=1) vs the real console video 397-486 s, per shot.
= scene_score.py <label> intro --out test_out/intro_<label> (seq mode; see scene_score.py)."""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scene_score  # noqa: E402

if __name__ == '__main__':
    if len(sys.argv) < 2 or sys.argv[1].startswith('-'):
        sys.exit(__doc__)
    label = sys.argv[1]
    rest = sys.argv[2:]
    if '--out' not in rest:
        rest += ['--out', os.path.join(os.path.dirname(os.path.abspath(__file__)), 'test_out', f'intro_{label}')]
    scene_score.main([label, 'intro'] + rest)
