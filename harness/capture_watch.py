#!/usr/bin/env python3
"""capture_watch.py <capsule dir> <log> <reason file> [stall secs=180] [max frame=0]: VG6_UNTIL=capture runs
(vg6_run.sh) end on progress, not on a wall clock. Returns (exit 0) as soon as one holds, after writing the reason
to <reason file>:
  capture done   the capsule wrote its done marker (<dir>/closed, victory-gpu capsule_cap) and 5 s passed
  max frame      VG6_MAX_FRAME=N: the frame reached N
  stalled        no frame progress for <stall> s (<dir>.progress, written every 10 frames, the frame lines of the
                 log before the game writes it): "stalled at frame N"
The hard cap (VG6_UNTIL_CAP, default 3600 s) is vg6_run.sh's timeout; then this watcher is simply killed."""
import os
import re
import sys
import time

cap, log, reason = sys.argv[1], sys.argv[2], sys.argv[3]
stall = float(sys.argv[4]) if len(sys.argv) > 4 else 180.0
max_frame = int(sys.argv[5]) if len(sys.argv) > 5 else 0
progress = cap.rstrip('/\\') + '.progress'
closed = os.path.join(cap, 'closed')
FRAME = re.compile(rb'frame[=-](\d+)')   # frame=N lines and saved frame-N.png paths


def say(text):
    with open(reason, 'w', encoding='utf-8') as f:
        f.write(text + '\n')
    print(f'capture_watch: {text}', flush=True)
    sys.exit(0)


for stale in (progress, closed):
    try:
        os.remove(stale)
    except OSError:
        pass
frame, moved, log_at = -1, time.time(), 0
while True:
    time.sleep(2)
    now = time.time()
    seen = -1
    try:
        seen = int(open(progress, encoding='utf-8').read().strip() or -1)
    except (OSError, ValueError):
        pass
    try:  # the log's frame= lines, read from where the last look stopped
        with open(log, 'rb') as f:
            f.seek(log_at)
            chunk = f.read()
            log_at += len(chunk)
        for m in FRAME.finditer(chunk):
            seen = max(seen, int(m.group(1)))
    except OSError:
        pass
    if seen > frame:
        frame, moved = seen, now
    if os.path.exists(closed):
        time.sleep(5)
        try:
            what = open(closed, encoding='utf-8').read().strip()
        except OSError:
            what = ''
        say(f'capture done ({what})')
    if max_frame and frame >= max_frame:
        say(f'max frame {max_frame} reached')
    if now - moved >= stall:
        say(f'stalled at frame {frame}' + (' (no frame seen)' if frame < 0 else '') + f' for {stall:.0f} s')
