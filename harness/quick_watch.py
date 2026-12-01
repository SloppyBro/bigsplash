#!/usr/bin/env python3
"""quick_watch.py <log> <shots dir> <secs after scene> <cap secs after world>: returns (exit 0) when a VG6_QUICK run
should be stopped: <secs> after the gameplay scene appeared, or <cap> after the first 3D frame. Scene = the first
captured frame >= world+20 s matching the window view (vg6_judge.scene_step: the window view matched, or bright after the loading screen)."""
import glob, os, re, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vg6_judge as J
log, shots, after, cap = sys.argv[1], sys.argv[2], float(sys.argv[3]), float(sys.argv[4])
ref = J.load(os.path.join(J.REF, 'K16.png'))
world = scene = None; seen = set(); st = {}
while True:
    time.sleep(2)
    now = time.time()
    if world is None:
        try:
            if 'the first frame of 500 draws' in open(log, encoding='utf-8', errors='replace').read():
                world = now
        except OSError:
            pass
        continue
    if now >= world + cap or (scene and now >= scene + after):
        sys.exit(0)
    if scene or now < world + 20:
        continue
    fs = sorted(glob.glob(os.path.join(shots, 'frame-*.png')), key=lambda p: int(re.search(r'(\d+)\.png$', p).group(1)))
    for p in fs[-3:]:
        if p in seen:
            continue
        seen.add(p)
        im = J.load(p)
        if im is not None and J.scene_step(st, im, ref):
            scene = now
            print(f'quick_watch: scene at world+{now - world:.0f}s ({os.path.basename(p)})', flush=True)
            break
