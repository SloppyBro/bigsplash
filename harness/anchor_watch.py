#!/usr/bin/env python3
"""anchor_watch.py <log> <reason file> <run secs> <alive file>: anchor-or-abort for every judged run (ARCH_V2 P3;
vg6_run.sh starts it, VG6_ANCHOR=0 leaves it out, warm-ups have none). When the run can no longer give a score it
writes "<reason>" to <reason file> and exits 0; vg6_run.sh then stops the game, writes "vg6run-abort <reason>" to the
log and "ENDED: ABORT <reason>" to the history line. It exits on its own once <alive file> (vg6_run.sh's T1F) is gone.
  anchor_watch.py --replay <log> <run secs>   the same rules over a finished log (its own timestamps): prints what
                                              it would have decided and when (a test; nothing is stopped).

All times come from the log's own line timestamps (UTC), so a replay decides as the live watcher would.
Frames: the log's frame=N and frame-N.png only (the world's captured frames come every 8; integrating the fps lines
ran 200 frames ahead in res-dirty21). ms/frame = time over frames between the newest frame number and the oldest one
inside the trailing window; without two numbers there, the mean of the fps lines' ms/frame. An fps line with frames
in it counts as progress for the stall rule (loading screens log few frame numbers).
Rules:
  stalled     no frame progress for max(VG6_STALL_MIN=120 s, 20 x ms/frame): "stalled at f=N for S s"; before the first
              frame number the limit is VG6_STALL_FIRST (default 300 s): a start that logs for minutes is not a stall
  no world    no "first frame of 500 draws" by frame VG6_WORLD_MAX (default 3200; labopt1's world came at f2359, and the
              fps-integrated count runs ahead): "no world by f=N". Only when the run logs that line at all, i.e. it has
              VICTORY_CAPTURE_WORLD set (vg6_try sets it; a vg6_run.sh queued by hand may not)
  no anchor   the judge's anchor (the window scene) comes 208-464 frames after the world in scored runs: the rule asks for
              world+VG6_ANCHOR_AFTER (default 200). Judged only from world+VG6_SLOW_AFTER
              (default 120 s: past the streaming and cutscene-skip phase, where frames run at 1-3 s for a while; t111
              was aborted falsely at world+30 s by the first version), at the ms/frame of a trailing window of at
              least VG6_SLOW_WINDOW (60) s, against the run's whole budget: abort when the projected time of the
              anchor passes VG6_ANCHOR_SLACK (2.5) x <run secs> (scored runs projected up to 2.07x at world+120 s: cf1; d11 1.6x, drops-blend2 1.3x; the hopeless ones 2.6-25x): "no anchor by f=T: at M ms/frame over W s, f=N,
              anchor projected at P s of a S s run (SLOW)".
              Quick runs (VG6_QUICK_KILL) skip this rule. Capture runs (VICTORY_CAPSULE set) use a frame-count anchor:
              VG6_ANCHOR_FRAME=<n> if given, else no anchor rule (their capture_watch ends them on progress).
"""
# REVIEW_CODE2 #11 (look lane, 2026-11-26): no-world rule only with VICTORY_CAPTURE_WORLD; a separate first-frame limit;
# frame numbers matched as whole fields (\bframe=) and absurd values (sentinels) ignored; a replay takes the run's own
# switches (VG6_QUICK_KILL, VICTORY_CAPSULE, VG6_ANCHOR_FRAME, VICTORY_CAPTURE_WORLD) from the log's header line.
import datetime
import os
import re
import sys
import time

env = os.environ.get
STALL_MIN = float(env('VG6_STALL_MIN', '120'))
STALL_FIRST = float(env('VG6_STALL_FIRST', '300'))
WORLD_MAX = int(env('VG6_WORLD_MAX', '3200'))
AFTER = int(env('VG6_ANCHOR_AFTER', '200'))
SLOW_AFTER = float(env('VG6_SLOW_AFTER', '120'))
WINDOW = float(env('VG6_SLOW_WINDOW', '60'))
SLACK = float(env('VG6_ANCHOR_SLACK', '2.5'))
MAX_FRAME = 10_000_000   # frame numbers above this are sentinels (u64::MAX), not progress

STAMP = re.compile(r'^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)Z')
FRAME = re.compile(r'\bframe=(\d+)|\bframe-(\d+)\.png')
FPS = re.compile(r'victory_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame')
WORLD = re.compile(r'the first frame of 500 draws or more.*?frame=(\d+)')


def stamp(line):
    m = STAMP.match(line)
    if not m:
        return None
    return datetime.datetime.fromisoformat(m.group(1)).replace(tzinfo=datetime.timezone.utc).timestamp()


def flags(envline=None):
    """The run's switches: from the environment (live) or from a log header's env= part (replay)."""
    if envline is None:
        get = env
    else:
        kv = dict(re.findall(r'\b(VG6_QUICK_KILL|VICTORY_CAPSULE|VG6_ANCHOR_FRAME|VICTORY_CAPTURE_WORLD)=(\S*)', envline))
        get = kv.get
    return dict(quick=bool(get('VG6_QUICK_KILL')), capture=bool(get('VICTORY_CAPSULE')),
                fixed=int(get('VG6_ANCHOR_FRAME') or 0), world_logged=bool(get('VICTORY_CAPTURE_WORLD')))


class Watch:
    def __init__(self, secs, f=None):
        f = f or flags()
        self.quick, self.capture, self.fixed, self.world_logged = f['quick'], f['capture'], f['fixed'], f['world_logged']
        self.secs = secs
        self.start = None          # the game's first log line
        self.frame, self.moved = 0, None
        self.world = self.world_t = None
        self.marks = []            # (t, frame) whenever the frame number rose
        self.fps_hist = []         # (t, ms/frame) of the fps lines

    def line(self, t, line):
        """Feeds one log line with its timestamp."""
        if self.start is None:
            self.start = self.moved = t
        seen = self.frame
        for m in FRAME.finditer(line):
            v = int(m.group(1) or m.group(2))
            if v <= MAX_FRAME:
                seen = max(seen, v)
        m = FPS.search(line)
        if m:
            self.fps_hist.append((t, float(m.group(2))))
            if float(m.group(1)) > 0:
                self.moved = t
        m = WORLD.search(line)
        if m and self.world is None:
            self.world, self.world_t = int(m.group(1)), t
            seen = max(seen, self.world)
        if seen > self.frame:
            self.frame, self.moved = seen, t
            self.marks.append((t, seen))

    def mspf(self, now, span):
        """ms/frame over the trailing `span` s: (value, covered s), or (None, covered) without enough data."""
        if self.marks and now - self.marks[0][0] >= span:
            old = [m for m in self.marks if now - m[0] >= span]
            t0, f0 = old[-1]
            t1, f1 = self.marks[-1]
            if now - t0 >= span:
                frames = f1 - f0
                covered = now - t0
                if frames > 0:
                    return covered * 1000.0 / frames, covered
                # no number in the window (runs without VICTORY_CAPTURE_WORLD save every 300th frame only): the
                # fps lines say
        ms = [v for t, v in self.fps_hist if now - t <= span]
        covered = now - self.fps_hist[0][0] if self.fps_hist else 0.0
        if covered < span or not ms:
            return None, covered
        return sum(ms) / len(ms), span

    def check(self, now):
        """The abort reason at time `now`, or None."""
        if self.start is None:
            return None
        recent, _ = self.mspf(now, 15)
        stall = max(STALL_MIN, 20 * (recent or 0) / 1000.0) if self.frame > 0 else STALL_FIRST
        if now - self.moved >= stall:
            return f'stalled at f={self.frame} for {now - self.moved:.0f} s (ms/frame {recent or 0:.0f})'
        if self.world is None and self.frame >= WORLD_MAX and self.world_logged:
            return f'no world by f={self.frame} (VG6_WORLD_MAX={WORLD_MAX})'
        if self.quick and not self.fixed or self.capture and not self.fixed:
            return None
        if self.world is None and not self.fixed:
            return None
        target = self.fixed or self.world + AFTER
        if self.frame >= target:
            return None
        if now - (self.world_t if self.world_t is not None else self.start) < SLOW_AFTER:
            return None
        ms, covered = self.mspf(now, WINDOW)
        if ms is None:
            return None
        elapsed = now - self.start
        projected = elapsed + (target - self.frame) * ms / 1000.0
        if projected > SLACK * self.secs:
            return (f'no anchor by f={target}: at {ms:.0f} ms/frame over {covered:.0f} s, f={self.frame}, '
                    f'anchor projected at {projected:.0f} s of a {self.secs:.0f} s run (SLOW)')
        return None


def replay(log, secs):
    w = None
    last = None
    for raw in open(log, encoding='utf-8', errors='replace'):
        if w is None:   # the header line (vg6run label=... env=...) carries the run's switches
            w = Watch(secs, flags(raw if raw.startswith('vg6run ') else ''))
        t = stamp(raw)
        if t is None:
            continue
        # time-based rules between lines, as a live watcher polling every 3 s would see them
        if last is not None:
            probe = last + 3
            while probe < t:
                why = w.check(probe)
                if why:
                    return w, probe, why
                probe += 3
        w.line(t, raw)
        last = t
        why = w.check(t)
        if why:
            return w, t, why
    return w, last, None


def main():
    if sys.argv[1] == '--replay':
        w, t, why = replay(sys.argv[2], float(sys.argv[3]))
        rel = f'{t - w.start:.0f} s into the game' + (f', world+{t - w.world_t:.0f} s' if w.world_t else '')
        print(f'{"ABORT " + why if why else "no abort"} ({rel}; world f={w.world}, last f={w.frame})')
        return 0
    log, reason, secs, alive = sys.argv[1], sys.argv[2], float(sys.argv[3]), sys.argv[4]
    w = Watch(secs)
    at = 0
    while True:
        time.sleep(3)
        if not os.path.exists(alive):
            return 0
        try:
            with open(log, 'rb') as f:
                f.seek(at)
                chunk = f.read()
        except OSError:
            continue
        cut = chunk.rfind(b'\n') + 1
        at += cut
        for raw in chunk[:cut].decode('utf-8', 'replace').splitlines():
            t = stamp(raw)
            if t is not None:
                w.line(t, raw)
        why = w.check(time.time())
        if why:
            with open(reason, 'w', encoding='utf-8') as f:
                f.write(why + '\n')
            print(f'anchor_watch: {why}', flush=True)
            return 0


if __name__ == '__main__':
    sys.exit(main())
