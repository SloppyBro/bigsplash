"""Watch the live screenshot (LEONIDA_LIVE_SHOT) for a checkpoint and act on it (local tool).

  python screen_watch.py <live shot png> <checkpoint name> [--after s] [--touch file] [--timeout s] [--threshold d]

Polls the PNG (re-written atomically by the runtime every LEONIDA_LIVE_SHOT_EVERY presents), compares each new
version with the checkpoint's reference (harness/ref/checkpoints/<name>.png, checkpoints.py's distance or the movie
detector), and once it matches waits --after seconds and touches --touch (e.g. the file LEONIDA_DUMP_TARGETS=file:
watches). Prints one line when it fires (or when it times out).
"""
import argparse
import glob
import json
import os
import sys
import time

import importlib.util

from PIL import Image

H = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("checkpoints", os.path.join(H, "checkpoints.py"))
cp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cp)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("shot", help="live shot PNG, or with --newest a glob (newest file is checked)")
    ap.add_argument("--newest", action="store_true")
    ap.add_argument("name")
    ap.add_argument("--after", type=float, default=0.0)
    ap.add_argument("--touch")
    ap.add_argument("--timeout", type=float, default=900.0)
    ap.add_argument("--threshold", type=float)
    ap.add_argument("--stop-file", help="give up once this file exists (the run ended)")
    a = ap.parse_args()
    cfg = json.load(open(os.path.join(cp.REF_DIR, "refs.json")))
    thr = a.threshold if a.threshold is not None else cfg["threshold"].get(a.name, 25.0)
    movie = cfg.get("kind", {}).get(a.name) == "movie"
    ref = None if movie else cp.features(Image.open(os.path.join(cp.REF_DIR, a.name + ".png")).convert("RGB"))
    start, last = time.time(), None
    while time.time() - start < a.timeout and not (a.stop_file and os.path.exists(a.stop_file)):
        path = a.shot
        if a.newest:
            files = [f for f in glob.glob(a.shot) if os.path.getmtime(f) >= start]
            path = max(files, key=os.path.getmtime) if files else None
        try:
            m = (path, os.path.getmtime(path)) if path else None
        except OSError:
            m = None
        if m is not None and m != last:
            last = m
            try:
                time.sleep(0.2)  # a dump being written
                img = Image.open(path).convert("RGB")
                img = img.resize((960, int(960 * img.height / img.width)), Image.BILINEAR)
                f = cp.features(img)
                hit = cp.is_movie(f) if movie else cp.distance(f, ref) <= thr
            except Exception:
                hit = False  # a file being replaced: next round
            if hit:
                time.sleep(a.after)
                if a.touch:
                    with open(a.touch, "a"):
                        os.utime(a.touch, None)
                print(f"{time.strftime('%H:%M:%S')} {a.name} seen; touched {a.touch} after {a.after}s", flush=True)
                return 0
        time.sleep(0.5)
    print(f"{time.strftime('%H:%M:%S')} {a.name} not seen (timeout {a.timeout}s or the run ended)", flush=True)
    return 1


if __name__ == "__main__":
    sys.exit(main())
