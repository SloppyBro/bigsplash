#!/usr/bin/env python3
"""stop_watch.py <log> <shots dir> <spec> <end file>: returns (exit 0) when a run with VG6_STOP_AT=<spec> has what
its verdict needs, after writing the reason to <end file> (OWNER: port; lead 11-28: early exit).
<spec>: f<frame> = a saved shot of that frame or later exists (shots come every few frames);
        world+<s> = <s> seconds after the first 3D frame ("the first frame of 500 draws" in the log).
The run then ends cleanly as a capped run does; the judge works on what was captured."""
import glob, os, re, sys, time

log, shots, spec, endf = sys.argv[1], sys.argv[2], sys.argv[3].strip(), sys.argv[4]
m_frame = re.fullmatch(r'f(\d+)', spec)
m_world = re.fullmatch(r'world\+(\d+(?:\.\d+)?)', spec)
if not (m_frame or m_world):
    print(f'stop_watch: spec {spec!r} is neither f<frame> nor world+<s>: not watching', flush=True)
    sys.exit(1)
world = None
while True:
    time.sleep(2)
    if m_frame:
        want = int(m_frame.group(1))
        top = 0
        for p in glob.glob(os.path.join(shots, 'frame-*.png')):
            m = re.search(r'frame-(\d+)\.png$', p)
            if m:
                top = max(top, int(m.group(1)))
        if top >= want:
            reason = f'stop at f{want} (shot frame-{top})'
            break
    else:
        if world is None:
            try:
                if 'the first frame of 500 draws' in open(log, encoding='utf-8', errors='replace').read():
                    world = time.time()
            except OSError:
                pass
            continue
        if time.time() >= world + float(m_world.group(1)):
            reason = f'stop at world+{m_world.group(1)}s'
            break
with open(endf, 'w') as f:
    f.write(reason + '\n')
print(f'stop_watch: {reason}', flush=True)
