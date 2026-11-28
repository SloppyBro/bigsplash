#!/usr/bin/env python3
"""deliverable_check.py <run label> <expect> [<expect> ...]: did the run deliver what it was for? (vg6_try.sh --job runs it
after the judge; a miss = rc 4 and a "DELIVERABLE MISSING" history line, so a run cannot "succeed" without it.)

<expect> (several may be given, or one comma-separated list):
  capsule:<dir>          the capsule closed (<dir>/closed, written during this run) with >= 1 dispatch, >= 1 after event,
                         as many after events as dispatches with declared writes, and no "read-backs skipped" label
  capsule:<dir>:inputs   a console-inputs capsule (VICTORY_CAPSULE_AFTER=0: no read-backs by design, the bridge replay
                         supplies before/after): closed, written during this run, >= 1 dispatch; no after events owed
  shot:<dir>[:one]       the shot was taken: vg6_run.sh's rule (no SHOT_NOT_TAKEN on the run's line; outside it, a
                         <dir>/shot-*/done), done during this run; ":one" (VICTORY_SHOT_ONE_FRAME=1): every shot's
                         pictures from one frame
  scene:<name>[:<n>]     the judge's "scn" part for the run has >= n (default 8) frames of scene <name> (scene_score.py)
  frames:<n>             the run saved a frame numbered >= n
Prints one line per expectation (DELIVERABLE OK / DELIVERABLE MISSING <kind> <why>); exit 0 if all hold, else 4."""
import csv
import glob
import os
import re
import sys

H = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, H)


def run_start(label):
    """The run's start time (epoch) from its log header ("start=YYYY-MM-DDTHH:MM:SS", local time), or None."""
    import datetime
    try:
        with open(os.path.join(H, '..', 'ext', f'vg6_{label}.log'), encoding='utf-8', errors='replace') as f:
            m = re.search(r' start=(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)', f.readline())
        return datetime.datetime.fromisoformat(m.group(1)).timestamp() if m else None
    except OSError:
        return None


def fresh(path, t0):
    """path was written by this run (REVIEW_CODE2 #2: a reused folder must not pass on an earlier run's files)."""
    return t0 is None or os.path.getmtime(path) >= t0 - 5


def capsule(label, d, inputs=False):
    if not os.path.isdir(d):
        return f'no folder {d}'
    closed = os.path.join(d, 'closed')
    if not os.path.exists(closed):
        return f'not closed (no {d}{os.sep}closed)'
    t0 = run_start(label)
    if not fresh(closed, t0):
        return f"{closed} is older than the run (an earlier run's capsule)"
    ev = os.path.join(d, 'events.jsonl')
    if not os.path.exists(ev):
        return 'no events.jsonl'
    disp = declared = after = 0
    skipped = None
    # Dispatches whose read-backs the capture did not take on purpose (VICTORY_CAPSULE_AFTER_ONLY:
    # host_bindings.jsonl "read_backs":false) are not owed after events.
    unread = set()
    hb = os.path.join(d, 'host_bindings.jsonl')
    if os.path.exists(hb):
        for line in open(hb, encoding='utf-8', errors='replace'):
            if '"read_backs":false' in line:
                m = re.search(r'"seq":(\d+)', line)
                if m:
                    unread.add(int(m.group(1)))
    with open(ev, encoding='utf-8', errors='replace') as f:
        for line in f:
            if '"type":"dispatch"' in line:
                disp += 1
                m = re.search(r'"seq":(\d+)', line)
                if '"declared_writes":[]' not in line and not (m and int(m.group(1)) in unread):
                    declared += 1
            elif '"type":"after"' in line or '"type":"texture"' in line:
                # Texture read-backs (before/after states of textures a dispatch writes) are after
                # events too: a capsule of texture-only passes (latchlut1, the LUT builders) has no other.
                after += 1
            elif 'read-backs skipped' in line:   # the capture's own "NOT VALID FOR VERDICTS" label (REVIEW_CODE2 #3/#21)
                m = re.search(r'read-backs skipped: (\d+)', line)
                skipped = int(m.group(1)) if m else -1
    if inputs:   # console-inputs capsule: after events are not owed (and none are expected)
        return None if disp else 'events.jsonl has 0 dispatch events'
    if not disp or not after:
        return f'events.jsonl has {disp} dispatch and {after} after events'
    if skipped:
        return f'{skipped} read-backs skipped (in-flight cap or memory guard): not valid for verdicts ({after} after events)'
    if after < declared:
        return f'after events {after} < dispatches with declared writes {declared}'
    return None


def run_line(label):
    """The run's own history line ("HH:MM vg6 <label> rc=..."), written by vg6_run.sh."""
    line = ''
    for l in open(os.path.join(H, 'vg6_history.txt'), encoding='utf-8', errors='replace'):
        if l.split()[1:3] == ['vg6', label]:
            line = l
    return line


def shot(label, d, one):
    """Taken or not is vg6_run.sh's verdict (SHOT_NOT_TAKEN on the run line: no shot-*/done), so there is one rule;
    this adds only the coherence of ":one" (all pictures from one frame)."""
    line = run_line(label)
    if 'SHOT_NOT_TAKEN' in line:
        return 'SHOT_NOT_TAKEN on the run line (vg6_run.sh: no shot-*/done in ' + d + ')'
    shots = sorted(os.path.dirname(p) for p in glob.glob(os.path.join(d, 'shot-*', 'done')))
    if not shots:   # no run line (a run outside vg6_run.sh): the same rule as vg6_run.sh
        return f'no complete shot (shot-*/done) in {d}'
    t0 = run_start(label)
    shots = [x for x in shots if fresh(os.path.join(x, 'done'), t0)]
    if not shots:
        return f"the complete shots in {d} are older than the run (an earlier run's)"
    if not one:
        return None
    why = []
    for s in shots:   # ":one": EVERY shot from one frame (REVIEW_CODE2 #21)
        p = os.path.join(s, 'snaps.txt')
        rows = list(csv.DictReader(open(p, encoding='utf-8'), delimiter=chr(9))) if os.path.exists(p) else []
        frames = sorted({str(r.get('frame')) for r in rows})
        if not rows or 'frame' not in rows[0]:
            why.append(f'{os.path.basename(s)}: snaps.txt has no frame column or no pictures')
        elif len(frames) > 1:
            why.append(f'{os.path.basename(s)}: pictures from {len(frames)} frames ({",".join(frames[:4])}) with ONE_FRAME')
    return '; '.join(why) or None


def scene(label, name, n):
    hist = os.path.join(H, 'vg6_history.txt')
    line = ''
    for l in open(hist, encoding='utf-8', errors='replace'):
        if l.split()[1:3] == ['JUDGE', label]:
            line = l
    if not line:
        return f'no JUDGE line for {label}'
    m = re.search(r'\| scn (.*?)(?: \||$)', line)
    if not m:
        return 'no per-scene scores on the JUDGE line (scn)'
    k = re.search(rf'(?:^| ){re.escape(name)}:n(\d+)/', m.group(1))
    got = int(k.group(1)) if k else 0
    return None if got >= n else f'{got} frames of scene {name} (want >= {n}); scn {m.group(1)[:120]}'


def frames(label, n):
    import vg6_judge as J
    p = os.path.join(J.EXT, f'vg6_{label}.log')
    if not os.path.exists(p):
        return f'no log {p}'
    last = max(J.parse_log(p)['saved'] or [0])
    return None if last >= n else f'last saved frame {last} < {n}'


def check(label, exp):
    kind, _, rest = exp.partition(':')
    if kind == 'capsule':
        inputs = rest.endswith(':inputs')
        return capsule(label, rest[:-7] if inputs else rest, inputs)
    if kind == 'shot':
        one = rest.endswith(':one')
        return shot(label, rest[:-4] if one else rest, one)
    if kind == 'scene':
        name, _, n = rest.partition(':')
        return scene(label, name, int(n or 8))
    if kind == 'frames':
        return frames(label, int(rest))
    return f'unknown expectation kind {kind!r}'


def main():
    args = sys.argv[1:]
    kinds = ('capsule:', 'shot:', 'scene:', 'frames:')
    # the run label may be left out (a folder check without a run): then nothing is compared with a run's start
    if args and args[0].startswith(kinds):
        args = ['-'] + args
    if len(args) < 2 or not all(a.startswith(kinds) for a in args[1:]):
        sys.exit(__doc__ + '\nusage error: deliverable_check.py [<run label>] <kind>:<arg> [...]')
    label = args[0]
    # a comma separates expectations, except inside a Windows drive path ("C:\...")
    exps = [e for a in args[1:] for e in re.split(r',(?=(?:capsule|shot|scene|frames):)', a) if e]
    bad = 0
    for e in exps:
        why = check(label, e)
        kind = e.partition(':')[0]
        if why:
            bad += 1
            print(f'DELIVERABLE MISSING {kind} {why}')
        else:
            print(f'DELIVERABLE OK {e}')
    sys.exit(4 if bad else 0)


if __name__ == '__main__':
    main()
