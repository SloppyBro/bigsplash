#!/usr/bin/env python3
"""vg6_judge.py <label...> [--quick] [--ref DIR] [--no-history] [--json] [--live-warm S] [--live-settle FRAMES]

Judge victory-gta6 runs made by run_vg6.sh (logs ext/vg6_<label>.log, frames ext/shots/vg6_<label>/).
Per run, one verdict line; then a summary over all runs given (pairwise image agreement, perf spread).

  anchor   first captured frame showing the prologue's gameplay hint box ("Move around / Move the camera"): template
           match against ref/vg6_prologue/anchor_hint.png (a crisp UI element, independent of rendering defects and
           camera drift). Reported too ("cell@"): the first frame whose local-contrast structure matches the cell view
           ref/vg6_prologue/anchor_cell.png (~50 s earlier, but the camera and the rendering vary between runs, so it is
           information only). Needs VICTORY_CAPTURE_WORLD=1 (every 8th frame captured after the first 3D frame).
  perf     the log's 5-s frame lines ("X fps, Y ms/frame (P preparing ...; G on the GPU; C copying back ...)") plus
           copystat/relay lines, from anchor+PERF_AFTER s (30) to the end: mean ms/frame (frame-weighted), worst and p90 of the 5-s
           windows (no per-frame times exist in the log: "w90"/"worst" are window values, not frame percentiles),
           preparing / GPU / copying back / settles / relay fetch waits / watches / snapshots / moves / guards.
  image    frames anchor+K (K = 16, 32, 48 frames; every 8th frame exists): black-tile %, block-garbage tiles
           (8-px grid discontinuities), vs ref/vg6_prologue/K<k>.png when present: SSIM (whole frame, information) and changed tiles
           (% of 24x24 tiles of a 480x270 copy whose mean |luma diff| > 12, animated tiles masked by mask.npy) =
           the DIFF criterion, and pairwise SSIM across runs.

Verdict: INVALID (a GPU reset/TDR in the Windows System log during the run), DEAD (crash/device loss/no frames), COLD or
REMAP (a slow run whose time went to pipeline creation or to the title's memory remapping: no verdict on the code), NOANCHOR, GLITCH (black or garbage over threshold), DIFF (SSIM vs ref under
threshold), else OK.
LIVE lines: runs with VICTORY_LIVE_AT / VICTORY_LIVE_FILE changes are split per side (live_split). Thresholds at the top (calibrated by the determinism baseline, see THRESH note).
Appends 'JUDGE ...' lines to harness/vg6_history.txt unless --no-history.
"""
import glob, json, os, re, statistics as st, sys
from datetime import datetime

import cv2
import numpy as np

EXT = r'%USERPROFILE%\gta\ext'
H = r'%USERPROFILE%\gta\harness'
REF = os.path.join(H, 'ref', 'vg6_prologue')
KS = (16, 32, 48)
# MOVED: the key script turns the camera and steps back at world+175..178 s (ref/vg6_keys.txt, after every anchor+K48 seen
# so far: anchor = world+77..135 s; mv1 moved at +135 before the hint and never got one); the moved frame is the first captured frame >= world+MOVED_AT s. Reported: its SSIM to
# the run's own K48 frame ("still" near 1 = the camera did not move) and to ref/vg6_prologue/M.png when present.
MOVED_AT = 236.0   # default since 2026-11-26 (turn at world+230 s); a run's own turn key sets it (turn_at): old runs +181
TURN_KEY = re.compile(r'w([\d.]+)\+[\d.]+:RS_LEFT')


def turn_at(L):
    """The world-relative time of the run's scripted camera turn (its VICTORY_KEYS on the log header), or None."""
    m = TURN_KEY.search(L.get('header', ''))
    return float(m.group(1)) if m else None
WIN = 2.0   # +- seconds around each expected reference moment (best frame wins)
# --quick (vg6_try.sh VG6_QUICK=1, game stopped at world+40 s): no anchor; the still frame is the first >= world+QUICK_STILL,
# the moved frame the first >= world+QUICK_MOVED (camera turn world+16, step back world+17.5); perf from world+10 s.
QUICK = False
IGNORE_TDR = {}   # label -> why: `--ignore-tdr <label>:<why>` (a TDR of another GPU user, e.g. a deliberate replay)
QUICK_STILL, QUICK_MOVED, QUICK_PERF = 8.0, 22.0, 0.0   # seconds after the gameplay scene (scene_start), not world:
# the first 3D frame is the opening cutscene; after its skip a loading screen (black) runs to ~world+65..80 s.
# credits: ref/real/credits/credits_w<o>.png = the user video's opening-credits frames, o = seconds after the first 3D
# scene (video 1:45). A run that has not skipped the cutscene yet is scored per still: the best structure score over
# captured frames in world+[o*0.8-8, o*1.6+8] s (the emulator may run the cutscene slower than real time).
REAL = os.path.join(H, 'ref', 'real')   # real-console stills, ref/real/<scene>/*.png|jpg (README there)
HIST_EDGES = [20.0, 25.0, 33.4, 40.0, 50.0, 66.7, 83.4, 100.0, 125.0, 150.0, 200.0, 250.0, 300.0, 350.0, 400.0, 500.0,
              600.0, 800.0, 1000.0, 1500.0, 2000.0]  # = FRAME_HIST_EDGES in victory-gpu host.rs (local/infra)
PERF_AFTER = 0
# THRESH: from the determinism baseline (5 runs of unchanged local/main, labels det1..det5); see FACTS.md.
T = dict(black_pct=8.0, garbage_tiles=4, tile_diff=12.0, chg_pct=12.0, anchor_cell=0.35, hint_match=0.80)

ANSI = re.compile(r'\x1b\[[0-9;]*m')
TS = re.compile(r'^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z')


def ts(line):
    m = TS.match(line)
    return datetime.fromisoformat(m.group(1) + '+00:00').timestamp() if m else None  # log times are UTC


def num(pat, s, default=None):
    m = re.search(pat, s)
    return float(m.group(1)) if m else default


def parse_log(path):
    r = dict(tdr=None, end=None, frames=[], saved={}, start=None, commit='?', world=None, crash=[], devlost=0, header='', keys='')
    cur = {}
    with open(path, encoding='utf-8', errors='replace') as f:
        for raw in f:
            line = ANSI.sub('', raw.rstrip('\n'))
            if line.startswith('vg6run '):
                r['header'] = line
                r['commit'] = num_str(r' commit=(\S+)', line) or '?'
                continue
            if line.startswith('console ') and 'profile' not in r:   # the run's console profile (port, 2026-11-26)
                r['profile'] = 'S' if 'Series S' in line else ('X' if 'Series X' in line else line.split()[-1])
            if line.startswith('Build ') and r['commit'] == '?':
                r['commit'] = 'exe:' + line.split('(')[-1][:8]
            if line.startswith('vg6run-end '):
                r['tdr'] = num_str(r'tdr=(\S+)', line)
            if line.startswith('VIctory: first-chance exception') and not r.get('fatal'):
                r['fatal'] = line.split('exception ')[1][:60]
            t = ts(line)
            if t is None:
                continue
            if 'BacktraceBreakpad' in line:
                r['breakpad'] = True
            if r['start'] is None:
                r['start'] = t
            r['end'] = t
            if 'frame saved path=' in line:
                m = re.search(r'frame-(\d+)\.png', line)
                if m:
                    r['saved'][int(m.group(1))] = t
            elif 'the first frame of 500 draws or more' in line:
                r['world'] = (t, int(num(r'frame=(\d+)', line, -1)))
            elif ' fps, ' in line and 'ms/frame' in line and 'victory_gpu::host' in line:
                m = re.search(r'([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) preparing.*?; ([\d.]+) on the GPU; ([\d.]+) copying back', line)
                if m:
                    fr = dict(t=t, fps=float(m.group(1)), ms=float(m.group(2)), prep=float(m.group(3)),
                              gpu=float(m.group(4)), back=float(m.group(5)),
                              draws=num(r'\), (\d+) draws/frame', line, 0),
                              dropped=num(r'dropped (\d+) without a host pipeline', line, 0),
                              making=num(r'\((\d+) being made\)', line, 0))
                    fr.update(cur)
                    cur = {}
                    r['frames'].append(fr)
            elif 'frame times (VICTORY_FRAME_HIST)' in line:
                m = re.search(r'(\d+) frames, p50 ([\d.]+) p90 ([\d.]+) p99 ([\d.]+) worst ([\d.]+) ms; buckets ([\d,]+)', line)
                if m:
                    h = dict(t=t, n=int(m.group(1)), p99=float(m.group(4)), worst=float(m.group(5)),
                             b=[int(x) for x in m.group(6).split(',')])
                    mt = re.search(r'; times ([\d.,]+)', line)   # every present-to-present time (cpu lane 11-30 builds)
                    if mt:
                        h['times'] = [float(x) for x in mt.group(1).split(',') if x]
                    r.setdefault('hist', []).append(h)
            elif ' live: ' in line:   # in-run switch changes (VICTORY_LIVE_AT / VICTORY_LIVE_FILE, victory-gpu live.rs)
                m = re.search(r'live: frame=(\d+) (VICTORY_\w+) (\S+)->(\S+)', line)
                if m:
                    r.setdefault('live', []).append(dict(t=t, frame=int(m.group(1)), name=m.group(2), old=m.group(3), new=m.group(4)))
                elif 'live: start ' in line:
                    r['live_start'] = dict(re.findall(r'(VICTORY_\w+)=(\S+)', line.split('live: start ', 1)[1].split(' (')[0]))
            elif "the card's clock per frame" in line:   # ~1 s lines (the live split's card busy)
                r.setdefault('sec', []).append(dict(t=t, kind='card', idle=num(r'nothing of ours queued ([\d.]+) ms', line)))
            elif 'preparing per frame, the submitting thread' in line:
                # (prep1 = the line's own parts summed; refr = refreshes inside the lists' steps: cpu lane 11-30)
                parts = [num(x, line) for x in (r': ([\d.]+) ms asking the write watch', r'\), ([\d.]+) putting the title',
                                                 r'([\d.]+) in the lists. steps', r'([\d.]+) snapshots', r'([\d.]+) for copies in the card',
                                                 r'([\d.]+) sending the lists', r'([\d.]+) waiting for the submission lock',
                                                 r'([\d.]+) planning steps', r'([\d.]+) waiting for flights',
                                                 r'([\d.]+) the heaps. records', r'([\d.]+) waiting for the heaps. records')]
                r.setdefault('sec', []).append(dict(t=t, kind='prep', wait=num(r'([\d.]+) waiting for flights', line),
                                                    refr=num(r'\(refreshes ([\d.]+) in', line),
                                                    prep1=sum(x for x in parts if x is not None)))
            elif 'steps done on the card instead of waiting for flights' in line:   # refused = waited (e.g. BEHIND_PLACED)
                r.setdefault('sec', []).append(dict(t=t, kind='steps', refused=num(r'([\d.]+) submissions refused and waited', line)))
            elif 'submissions sent ahead per frame' in line:
                cur['settle'] = num(r'([\d.]+) ms waiting for the card in them', line)
            elif 'card profile (VICTORY_PROFILE) per frame over' in line:   # local/prof: card time by kind (5 s)
                m = re.search(r'over (\d+) frames \(([\d.]+) timed\): ([\d.]+) ms in the stretches of ([\d.]+) title lists '
                              r'\(([\d.]+) ms from their first stamp to their end\), ([\d.]+) stamps left out; by kind: (.*)$', line)
                if m:
                    kinds = {k.strip(): float(v) for k, v, _ in re.findall(r'([^,]+?) ([\d.]+) ms \(([\d.]+)\)', m.group(7))}
                    r.setdefault('prof', []).append(dict(t=t, frames=int(m.group(1)), timed=float(m.group(2)), all=float(m.group(3)),
                                                         lists=float(m.group(4)), span=float(m.group(5)),
                                                         dropped=float(m.group(6)), kinds=kinds))
            elif 'card profile (VICTORY_PROFILE), the passes that took the card longest' in line:
                tail = line.split('shader sets): ', 1)[-1]
                passes = []
                for item in tail.split(' | '):
                    m = re.match(r'([\d.]+) ms x([\d.]+) (' + '|'.join(PROF_KINDS) + r') ?(.*)$', item.strip())
                    if m:
                        passes.append((float(m.group(1)), float(m.group(2)), m.group(3), m.group(4)))
                if r.get('prof') and 'passes' not in r['prof'][-1]:
                    r['prof'][-1]['passes'] = passes
            elif 'card memory by holder (VICTORY_PROFILE)' in line:
                nums = [int(x) for x in re.findall(r'(\d+) MB', line)]
                keys = ('used', 'budget', 'ours', 'textures', 'fills', 'targets', 'tiles', 'copies', 'hashes', 'windows',
                        'mapped', 'free', 'blocks', 'profile', 'other', 'shared', 'staging')
                if len(nums) == len(keys):
                    r.setdefault('pmem', []).append(dict(t=t, **dict(zip(keys, nums))))
            elif 'texture refreshes per frame, all threads' in line:
                cur['remap'] = num(r'([\d.]+) ms waiting for title memory to hold still', line, 0)
            elif 'the relay per frame' in line:
                cur['fetch'] = num(r'([\d.]+) ms for fetches', line)
            elif 'copystat: copies per frame' in line:
                cur['watch'] = num(r'watches ([\d.]+) ms', line)
                cur['moves'] = num(r'moves ([\d.]+) ms', line)
            elif 'copystat: recording per frame' in line:
                cur['snap'] = num(r'snapshots ([\d.]+) ms', line)
                cur['guards'] = num(r'guards ([\d.]+) ms', line)
            elif 'copystat: memory: ' in line:
                cur['priv'] = num(r'memory: (\d+) MB private', line)
            elif 'copystat: memory of textures' in line:
                cur['vram'] = num(r'the card: (\d+) MB in use', line)
            if re.search(r'device (removed|lost|hung)|DEVICE_REMOVED|DXGI_ERROR_DEVICE', line, re.I):
                r['devlost'] += 1
            if re.search(r' (ERROR|panicked)|access violation', line) and len(r['crash']) < 3:
                r['crash'].append(line[:160])
    return r


# The kinds of command of the card profile (crates/victory-gpu/src/host/prof.rs NAMES), longest first for the regex.
PROF_KINDS = sorted(['draws', 'indexed draws', 'mesh', 'indirect draws', 'indirect dispatches', 'dispatches', 'copies',
                     'resolves', 'clears', 'full waits', 'ours: argument clamps', 'ours: copies at their place',
                     'ours: card steps'], key=len, reverse=True)


def prof_lines(label, L, t_from, perf):
    """PROF lines (VICTORY_PROFILE=1 builds, local/prof): over the perf window, the card's time per frame in the title
    lists by kind and the 10 passes (shader sets) that took it longest, frame-weighted over the 5-s profile lines; beside
    them the gpu stage and the card's busy time by the 1-s clock line (frame ms - 'nothing of ours queued'); and the
    card's memory by holder at the window's peak use."""
    ps = [p for p in L.get('prof', []) if p['t'] >= t_from and p['frames'] > 0]
    out = []
    if ps:
        n = sum(p['timed'] for p in ps)
        wm = lambda f: sum(f(p) * p['timed'] for p in ps) / n
        kinds = {}
        for p in ps:
            for k, v in p['kinds'].items():
                kinds[k] = kinds.get(k, 0.0) + v * p['timed'] / n
        idle = [x['idle'] for x in L.get('sec', []) if x.get('kind') == 'card' and x['t'] >= t_from and x.get('idle') is not None]
        busy = (f"card busy ~{perf['ms'] - st.mean(idle):.1f} of {perf['ms']} ms/f by the clock line"
                if idle and perf else 'card busy ?')
        gpu = f"gpu stage {perf['gpu']} ms/f" if perf else 'gpu stage ?'
        out.append(f"PROF {label} card {wm(lambda p: p['all']):.1f} ms/f in title-list stretches ({wm(lambda p: p['span']):.1f} "
                   f"first stamp to end, {wm(lambda p: p['lists']):.0f} lists/f, {wm(lambda p: p['dropped']):.1f} stamps left out) "
                   f"vs {gpu}, {busy}; over {len(ps)} lines | by kind: "
                   + ', '.join(f"{k} {v:.2f}" for k, v in sorted(kinds.items(), key=lambda kv: -kv[1])))
        passes = {}
        for p in ps:
            for ms, calls, kind, name in p.get('passes', []):
                e = passes.setdefault((kind, name), [0.0, 0.0])
                e[0] += ms * p['timed'] / n
                e[1] += calls * p['timed'] / n
        top = sorted(passes.items(), key=lambda kv: -kv[1][0])[:10]
        if top:
            out.append(f"PROF {label} top passes (card ms/f, calls/f, kind, shader set): "
                       + ' | '.join(f"{v[0]:.2f} x{v[1]:.0f} {k[0]} {k[1][:90]}" for k, v in top))
    ms_ = [m for m in L.get('pmem', []) if m['t'] >= t_from] or L.get('pmem', [])[-1:]
    if ms_:
        m = max(ms_, key=lambda m: m['used'])
        out.append(f"PROF {label} card memory by holder (peak, MB): in use {m['used']} of {m['budget']}; ours {m['ours']}: "
                   f"textures {m['textures']} (fills {m['fills']}, targets {m['targets']}), tiles {m['tiles']}, title-memory "
                   f"copies {m['copies']} (+hashes {m['hashes']}), windows {m['windows']}, mapped windows {m['mapped']}, "
                   f"free texture blocks {m['free']} (blocks {m['blocks']}), profile {m['profile']}; not ours {m['other']}; "
                   f"PC shared {m['shared']} (staging {m['staging']})")
    return out


def num_str(pat, s):
    m = re.search(pat, s)
    return m.group(1) if m else None


def tdr_events(t0, t1):
    """GPU resets (Windows System log: nvlddmkm / Display, e.g. 153 and 4101) between two UTC epoch times."""
    import subprocess
    a = datetime.fromtimestamp(t0 - 5).strftime('%Y-%m-%dT%H:%M:%S')   # local time for Get-WinEvent
    b = datetime.fromtimestamp(t1 + 60).strftime('%Y-%m-%dT%H:%M:%S')
    ps = (f"@(Get-WinEvent -FilterHashtable @{{LogName='System'; StartTime=[datetime]'{a}'; EndTime=[datetime]'{b}'}} "
          f"-ErrorAction SilentlyContinue | Where-Object {{ $_.ProviderName -in 'Display','nvlddmkm' -or $_.Id -eq 4101 }}).Count")
    try:
        out = subprocess.run(['powershell', '-NoProfile', '-c', ps], capture_output=True, text=True, timeout=60).stdout
        return int(out.strip() or 0)
    except Exception:
        return None


def load(path, size=(1920, 1080)):
    im = cv2.imread(path)
    if im is None:
        return None
    if (im.shape[1], im.shape[0]) != size:
        im = cv2.resize(im, size, interpolation=cv2.INTER_AREA)
    return im


_REAL = None


SCENE_MATCH = 0.5


REAL_WINDOW = 'window/window_476.png'   # the real still in the K16 pose (frosted, pebbled glass in the window)


def window_sharpness(im):
    """Laplacian variance inside the cell window on a 480x270 copy (x 150-312, y 15-120: the yard through the mesh and
    the glass). Not "higher is better": the real glass is frosted (window_476: 331); upstream builds, which miss the
    pane, read ~5300-5900, train/5 (pane drawn) ~790. Scored as the log2 distance to the real still."""
    sm = cv2.resize(im, (480, 270), interpolation=cv2.INTER_AREA)
    g = cv2.cvtColor(sm[15:120, 150:312], cv2.COLOR_BGR2GRAY)
    return round(float(cv2.Laplacian(g, cv2.CV_64F).var()), 1)


def right_luma(im):
    """Mean luma of the right third (bunk and poster wall), letterbox rows left out, on a 480x270 copy. The real still
    reads 48; our builds 15-17 (near black)."""
    g = cv2.cvtColor(cv2.resize(im, (480, 270), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY)
    return round(float(g[35:235, 320:].mean()), 1)


def scene_start(L, files, w0):
    """Time of the first captured frame >= world+20 s whose structure matches the window view ref K16.png (>= 0.5).
    Runs before it score <= 0.31, the scene 0.61-0.88 (refw1/3, mv2, drops-phi1). The loading screen is not always
    there (drops-phi1 played the cutscene unskipped, no black), so luma is not used. Same rule in quick_watch.py."""
    ref = load(os.path.join(REF, 'K16.png'))
    st = {}
    for n in sorted(files):
        t = L['saved'].get(n)
        if n <= w0 or t is None or t < L['world'][0] + 20:
            continue
        im = load(files[n])
        if im is not None and scene_step(st, im, ref):
            return t
    return None


def scene_step(st, im, ref):
    """One frame of the scene rule: matches the window view, or the first bright frame (mean luma > 25) after a dark one
    (< 8; the loading screen after a skipped cutscene: q21 skipped it and the player moved the camera before any frame
    matched the window view)."""
    m = float(cv2.cvtColor(im, cv2.COLOR_BGR2GRAY)[::4, ::4].mean())
    if m < 8:
        st['dark'] = True
        return False
    return (st.get('dark') and m > 25) or structure_score(im, ref) >= SCENE_MATCH


def real_stills():
    """[(scene/file, image)] from ref/real/<scene>/, loaded once."""
    global _REAL
    if _REAL is None:
        _REAL = []
        for p in sorted(glob.glob(os.path.join(REAL, '*', '*.*'))):
            if p.lower().endswith(('.png', '.jpg', '.jpeg')):
                im = load(p)
                if im is not None:
                    _REAL.append((os.path.relpath(p, REAL).replace(os.sep, '/'), im))
    return _REAL


_TPL = None


def anchor_score(im):
    global _TPL
    if _TPL is None:
        _TPL = cv2.imread(os.path.join(REF, 'anchor_hint.png'), 0)
    g = cv2.cvtColor(im, cv2.COLOR_BGR2GRAY)[150:500, 0:600]
    return float(cv2.minMaxLoc(cv2.matchTemplate(g, _TPL, cv2.TM_CCOEFF_NORMED))[1])


def black_pct(im):
    g = cv2.cvtColor(im, cv2.COLOR_BGR2GRAY).astype(np.float32)
    h, w = (g.shape[0] // 16) * 16, (g.shape[1] // 16) * 16
    t = g[:h, :w].reshape(h // 16, 16, w // 16, 16)
    mean, std = t.mean(axis=(1, 3)), t.std(axis=(1, 3))
    return float(((mean < 3) & (std < 1.5)).mean() * 100)


def garbage_tiles(im):
    """64x64 tiles (in the title's 2560x1440 pixel grid; captures are 1920x1080, so they are scaled back first) whose
    luminance jumps sit on the 8-px grid: block garbage (detile/format errors) is made of 8/16-px title blocks;
    natural content and HUD have no grid. A block edge, blurred by the scaling, lands on columns 7 and 8 mod 8."""
    g = cv2.resize(cv2.cvtColor(im, cv2.COLOR_BGR2GRAY), (2560, 1440), interpolation=cv2.INTER_CUBIC).astype(np.float32)
    dx = np.abs(np.diff(g, axis=1))
    dy = np.abs(np.diff(g, axis=0))
    n = 0
    H_, W_ = g.shape
    ys = list(range(0, H_ - 64 + 1, 64)) + ([H_ - 64] if (H_ - 64) % 64 else [])
    for y in ys:
        for x in range(0, W_ - 64 + 1, 64):
            cx = dx[y:y + 64, x:x + 64].mean(axis=0)   # cx[i] = jump between columns x+i and x+i+1
            cy = dy[y:y + 64, x:x + 64].mean(axis=1) if y + 64 < H_ else dy[y:y + 63, x:x + 64].mean(axis=1)
            on = np.concatenate([cx[7::8], cx[8::8], cy[7::8], cy[8::8]])
            off = np.concatenate([cx[2::8], cx[3::8], cx[4::8], cy[2::8], cy[3::8], cy[4::8]])
            if on.mean() > 6 and on.mean() > 2.5 * (off.mean() + 0.5):
                n += 1
    return n


def ssim(a, b, size=(480, 270)):
    a = cv2.cvtColor(cv2.resize(a, size, interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(np.float64)
    b = cv2.cvtColor(cv2.resize(b, size, interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(np.float64)
    C1, C2 = (0.01 * 255) ** 2, (0.03 * 255) ** 2
    k = (7, 7)
    mu_a, mu_b = cv2.GaussianBlur(a, k, 1.5), cv2.GaussianBlur(b, k, 1.5)
    va = cv2.GaussianBlur(a * a, k, 1.5) - mu_a ** 2
    vb = cv2.GaussianBlur(b * b, k, 1.5) - mu_b ** 2
    cov = cv2.GaussianBlur(a * b, k, 1.5) - mu_a * mu_b
    m = ((2 * mu_a * mu_b + C1) * (2 * cov + C2)) / ((mu_a ** 2 + mu_b ** 2 + C1) * (va + vb + C2))
    return float(m.mean())


TILE = 24  # tile size in the 480x270 compare image (20 x 11 tiles)


def _small(im):
    g = cv2.cvtColor(cv2.resize(im, (480, 270), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(np.float32)
    return cv2.GaussianBlur(g, (5, 5), 0)[:264, :480]


def tile_diff(a, b):
    """mean |luminance difference| per 24x24 tile of the 480x270 images (11 x 20 array)."""
    return np.abs(_small(a) - _small(b)).reshape(11, TILE, 20, TILE).mean(axis=(1, 3))


_MASK = None


def mask():
    """tiles that animate on their own (hint box fade, people in the yard): 1 = ignored. ref/vg6_prologue/mask.npy"""
    global _MASK
    if _MASK is None:
        p = os.path.join(REF, 'mask.npy')
        _MASK = np.load(p) if os.path.exists(p) else np.zeros((11, 20), bool)
    return _MASK


def changed_pct(a, b):
    m = ~mask()
    return float(((tile_diff(a, b) > T['tile_diff']) & m).sum() * 100 / max(1, m.sum()))


def structure_score(a, b):
    def feat(im):
        g = cv2.cvtColor(cv2.resize(im, (160, 90), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(np.float32)
        g = cv2.GaussianBlur(g, (3, 3), 0)
        m = cv2.GaussianBlur(g, (15, 15), 0)
        f = (g - m) / (np.sqrt(cv2.GaussianBlur((g - m) ** 2, (15, 15), 0)) + 4)
        return (f - f.mean()) / (f.std() + 1e-6)
    return float((feat(a) * feat(b)).mean())


def scene_score(a, b):
    """structure_score without the letterbox rows (top/bottom 12%): the cutscene stills and fades carry black bars,
    and their edges alone made a white fade match the window still at 0.52 (t51 f1322)."""
    h = a.shape[0]
    return structure_score(a[int(h * .12):int(h * .88)], b[int(b.shape[0] * .12):int(b.shape[0] * .88)])


def load_resources(label, log_start_utc):
    """ext/res_<label>.csv and ext/pcie_<label>.txt (vg6_run.sh / res_sampler.sh) as lists of (epoch, dict)."""
    import csv
    res, gpu = [], []
    p = os.path.join(EXT, f'res_{label}.csv')
    if os.path.exists(p):
        with open(p, encoding='ascii', errors='replace') as f:
            for row in csv.DictReader(f):
                try:
                    t = datetime.fromisoformat(row['t']).timestamp()
                except Exception:
                    continue
                res.append((t, {k: float(v) for k, v in row.items() if k != 't' and v not in ('', None)}))
    p = os.path.join(EXT, f'pcie_{label}.txt')
    if os.path.exists(p) and log_start_utc:
        day = datetime.fromtimestamp(log_start_utc).date()
        cols = None
        with open(p, encoding='ascii', errors='replace') as f:
            for line in f:
                w = line.split()
                if not w:
                    continue
                if w[0] == '#Time':
                    cols = w[1:]
                    continue
                if w[0].startswith('#') or cols is None:
                    continue
                try:
                    t = datetime.combine(day, datetime.strptime(w[0], '%H:%M:%S').time()).timestamp()
                except ValueError:
                    continue
                d = {}
                for k, v in zip(cols, w[1:]):
                    try:
                        d[k] = float(v)
                    except ValueError:
                        pass
                gpu.append((t, d))
    return res, gpu


def med(xs):
    xs = [x for x in xs if x is not None]
    return st.median(xs) if xs else None


def resource_summary(res, gpu, t_from, t_to):
    r = {}
    g = [d for t, d in gpu if t_from <= t <= t_to]
    q = [d for t, d in res if t_from <= t <= t_to]
    if g:
        r['sm'] = med(d.get('sm') for d in g)
        r['pwr'] = med(d.get('pwr') for d in g)
        rx = sorted(d.get('rxpci', 0) for d in g)
        r['rx'] = med(rx)
        r['rx90'] = rx[int(0.9 * (len(rx) - 1))]
        r['fb'] = max(d.get('fb', 0) for d in g)
    if q:
        r['ded'] = max(d.get('gpu_ded_mb', 0) for d in q)
        r['shr'] = max(d.get('gpu_shr_mb', 0) for d in q)
        r['cpu'] = med(d.get('proc_cpu_core') for d in q)
        r['thr'] = med(d.get('proc_thread_max') for d in q)
        r['coremax'] = med(d.get('core_max') for d in q)
        r['avail'] = min(d.get('avail_mb', 1e9) for d in q)
        r['private'] = max(d.get('private_mb', 0) for d in q)
        r['builds'] = sum(1 for d in q if d.get('builds', 0) > 0)
    return r


LIVE_WARM = 60.0   # live split: s after the first 3D frame before segment 0 counts (world load); --live-warm <s>
LIVE_SETTLE = 60   # live split: frames after each change left out (its own transient); --live-settle <frames>
LIVE_SEG0 = 20.0   # live split: segment 0 (before the first change, next to the world load) counts only if this long (s)


def live_split(r, L, files):
    """In-run A/B (VICTORY_LIVE_AT / VICTORY_LIVE_FILE, victory-gpu live.rs): the run is cut at its
    'live: frame=N VICTORY_X old->new' lines into segments; segments with the same switch values are one side (A = the
    values at start, then B, C in the order seen). Per segment and side: ms/f from the saved frames' times (exact frame
    numbers, every 8th frame) with median/p90 of the 8-frame steps; card busy = that ms/f minus the 1-s lines' "nothing
    of ours queued"; waits = the 1-s preparing lines' "waiting for flights"; prep/gpu/back/settle/watch of the 5-s lines
    lying wholly inside; black % and luma of up to 12 saved frames; best real-scene scores (window, cell, ...). Left out:
    frames before world+LIVE_WARM s, the first LIVE_SETTLE frames after each change, and a segment 0 shorter than LIVE_SEG0 s. Sets r['live_lines']."""
    ch = L.get('live') or []
    if not ch or not L['world'] or not L['saved']:
        return
    w_t, w_f = L['world']
    saved = sorted((n, t) for n, t in L['saved'].items() if n > w_f)
    if len(saved) < 4:
        return
    state = dict(L.get('live_start') or {})
    for c in ch:
        state.setdefault(c['name'], c['old'])
    warm_f = next((n for n, t in saved if t >= w_t + LIVE_WARM), saved[-1][0])
    segs, lo, cur = [], warm_f, dict(state)
    for f in sorted({c['frame'] for c in ch}):
        segs.append((lo, f, dict(cur)))
        for c in ch:
            if c['frame'] == f:
                cur[c['name']] = c['new']
        lo = max(f + LIVE_SETTLE, warm_f)
    segs.append((lo, saved[-1][0] + 1, dict(cur)))
    sides = {}
    for _, _, s in segs:
        sides.setdefault(tuple(sorted(s.items())), chr(ord('A') + len(sides)))
    sec = L.get('sec') or []
    # every frame's present time (end) and length from the 5-s frame-time lines ('; times'): line time = last frame's end
    ends = []
    for h in L.get('hist') or []:
        te = h['t']
        for x in reversed(h.get('times') or []):
            ends.append((te, x))
            te -= x / 1000

    def stats(parts):
        """parts: lists of saved frames [(n, t)], one per segment -> dict."""
        span = sum(p[-1][1] - p[0][1] for p in parts)
        nfr = sum(p[-1][0] - p[0][0] for p in parts)
        if nfr <= 0:
            return None
        steps = sorted((b[1] - a[1]) * 1000 / (b[0] - a[0]) for p in parts for a, b in zip(p, p[1:]) if b[0] > a[0])
        d = dict(ms=span * 1000 / nfr, med=steps[len(steps) // 2], p90=steps[min(len(steps) - 1, int(0.9 * len(steps)))],
                 frames=nfr, secs=span)

        def inside(t, dur):
            return any(p[0][1] + dur <= t <= p[-1][1] for p in parts)
        idle = [x['idle'] for x in sec if x['kind'] == 'card' and x['idle'] is not None and inside(x['t'], 1.0)]
        wait = [x['wait'] for x in sec if x['kind'] == 'prep' and x['wait'] is not None and inside(x['t'], 1.0)]
        refused = [x['refused'] for x in sec if x['kind'] == 'steps' and x['refused'] is not None and inside(x['t'], 1.0)]
        d['refused'] = st.mean(refused) if refused else None
        d['card'] = d['ms'] - st.mean(idle) if idle else None
        d['waits'] = st.mean(wait) if wait else None
        for k in ('prep1', 'refr'):
            v = [x[k] for x in sec if x['kind'] == 'prep' and x.get(k) is not None and inside(x['t'], 1.0)]
            d[k] = st.mean(v) if v else None
        fl = [f for f in L['frames'] if inside(f['t'], 5.0)]
        if fl:
            tot = sum(f['fps'] for f in fl) or 1
            for k in ('prep', 'gpu', 'back', 'settle', 'watch'):
                d[k] = sum(f['fps'] * (f.get(k) or 0) for f in fl) / tot
        d['n5'] = len(fl)
        ts_ = sorted(x for te, x in ends if any(p[0][1] <= te <= p[-1][1] for p in parts))
        if len(ts_) >= 20:
            k = max(1, -(-len(ts_) // 100))
            d.update(tn=len(ts_), tp99=ts_[round((len(ts_) - 1) * 0.99)], tlow=1000 * k / sum(ts_[-k:]),
                     t50=sum(1 for x in ts_ if x > 50), t100=sum(1 for x in ts_ if x > 100))
        ns = [n for p in parts for n, _ in p]
        pick = ns[::max(1, len(ns) // 12)][:12]
        ims = [im for im in (load(files[n]) for n in pick if n in files) if im is not None]
        if ims:
            d['black'] = st.mean(black_pct(im) for im in ims)
            d['luma'] = st.mean(float(cv2.cvtColor(im, cv2.COLOR_BGR2GRAY)[::4, ::4].mean()) for im in ims)
        sc = {}
        for n in ns:
            for k, v in (L.get('scn_by_frame') or {}).get(n, {}).items():
                sc[k] = max(sc.get(k, -1), v)
        d['scn'] = sc
        return d

    def fmt(d):
        if not d:
            return 'no frames'

        def g(k, f='.1f'):
            return '-' if d.get(k) is None else format(d[k], f)
        s = (f"{g('ms')} ms/f (med {g('med')} p90 {g('p90')}, {d['frames']} frames {d['secs']:.0f}s) | card {g('card')} "
             f"waits {g('waits')} refused/f {g('refused', '.2f')} | 1-s prep {g('prep1')} refreshes {g('refr')} | prep {g('prep')} gpu {g('gpu')} back {g('back')} settle {g('settle')} watch {g('watch')} "
             f"({d['n5']} 5-s lines) | black {g('black', '.2f')}% luma {g('luma')}")
        if d.get('tn'):
            s += f" | frames {d['tn']}: p99 {d['tp99']:.1f} ms, 1% low {d['tlow']:.1f} fps, >50ms {d['t50']} >100ms {d['t100']}"
        if d['scn']:
            s += ' | scn ' + ' '.join(f"{k}:{v:.3f}" for k, v in sorted(d['scn'].items()))
        return s

    lines, per_side = [], {}
    names = {c['name'] for c in ch}
    for i, (lo, hi, s) in enumerate(segs):
        part = [x for x in saved if lo <= x[0] < hi]
        side = sides[tuple(sorted(s.items()))]
        if len(part) < 3 or (i == 0 and part[-1][1] - part[0][1] < LIVE_SEG0):
            lines.append(f"LIVE {r['label']} seg{i} {side} f{lo}-{hi}: too short (left out; segment 0 needs {LIVE_SEG0:.0f} s)")
            continue
        per_side.setdefault(side, []).append(part)
        t0, t1 = part[0][1] - w_t, part[-1][1] - w_t
        lines.append(f"LIVE {r['label']} seg{i} {side} f{part[0][0]}-{part[-1][0]} (world+{t0:.0f}..{t1:.0f}s): {fmt(stats([part]))}")
    res = {}
    for key, side in sides.items():
        if side not in per_side:
            continue
        res[side] = stats(per_side[side])
        vals = ' '.join(f"{k}={v}" for k, v in key if k in names)
        lines.append(f"LIVE {r['label']} side {side} [{vals}] {len(per_side[side])} seg: {fmt(res[side])}")
    if res.get('A') and res.get('B'):
        a, b = res['A'], res['B']

        def dd(k):
            return '-' if a.get(k) is None or b.get(k) is None else f"{b[k] - a[k]:+.1f}"
        lines.append(f"LIVE {r['label']} B-A: ms/f {dd('ms')} med {dd('med')} p90 {dd('p90')} card {dd('card')} "
                     f"waits {dd('waits')} refused/f {dd('refused')} prep {dd('prep')} gpu {dd('gpu')} black {dd('black')} luma {dd('luma')} "
                     f"p99 {dd('tp99')} 1%low {dd('tlow')} 1-s prep {dd('prep1')} refreshes {dd('refr')}")
    r['live_sides'] = {k: {kk: (round(vv, 2) if isinstance(vv, float) else vv) for kk, vv in v.items()}
                       for k, v in res.items() if v}
    r['live_lines'] = lines


def judge_run(label):
    logp = os.path.join(EXT, f'vg6_{label}.log')
    shots = os.path.join(EXT, 'shots', f'vg6_{label}')
    r = dict(label=label)
    if not os.path.exists(logp):
        r['verdict'] = 'DEAD'
        r['why'] = 'no log'
        return r
    L = parse_log(logp)
    r['commit'] = L['commit']
    if L.get('profile'):
        r['profile'] = L['profile']
    # timestamps in the log are UTC
    tdr = L['tdr']
    if tdr in (None, '?') and L['start']:
        tdr = tdr_events(L['start'], L['end'])
    r['tdr'] = int(tdr) if tdr not in (None, '?') else None
    if r['tdr'] and label in IGNORE_TDR:
        r['tdr_ignored'] = f"{r['tdr']} TDR ignored: {IGNORE_TDR[label]}"
        r['tdr'] = 0
    r['devlost'] = L['devlost']
    start = L['start'] or 0
    r['world_s'] = round(L['world'][0] - start, 1) if L['world'] else None
    r['world_frame'] = L['world'][1] if L['world'] else None
    # anchor: scan captured frames in order after the world began
    files = {int(re.search(r'frame-(\d+)\.png', p).group(1)): p for p in glob.glob(os.path.join(shots, 'frame-*.png'))}
    r['last_frame'] = max(files) if files else 0
    r['run_s'] = round(L['frames'][-1]['t'] - start, 1) if L['frames'] else 0
    anchor = cell = None
    w0 = r['world_frame'] or 0
    cref = load(os.path.join(REF, 'anchor_cell.png'))
    for n in ([] if QUICK else sorted(files)):
        if n <= w0 or (r['world_frame'] and (n - w0) % 8):
            continue
        im = load(files[n])
        if im is None:
            continue
        if cell is None and structure_score(im, cref) >= T['anchor_cell']:
            cell = n
        if anchor_score(im) >= T['hint_match']:
            anchor = n
            break
    r['anchor'] = anchor
    r['anchor_s'] = round(L['saved'][anchor] - start, 1) if anchor and anchor in L['saved'] else None
    r['cell_s'] = round(L['saved'][cell] - start, 1) if cell and cell in L['saved'] else None
    # perf from anchor+10 s (or, without an anchor, the last 60 s)
    if QUICK and L['world']:
        t_from = (scene_start(L, files, w0) or L['world'][0]) + QUICK_PERF
    else:
        t_from = (L['saved'][anchor] + PERF_AFTER) if r['anchor_s'] is not None else (L['frames'][-1]['t'] - 60 if L['frames'] else 0)
    win = [f for f in L['frames'] if f['t'] >= t_from]
    if len(win) >= 2:
        dts = [b['t'] - a['t'] for a, b in zip(win, win[1:])]
        w = win[1:]
        frames = [d * f['fps'] for d, f in zip(dts, w)]
        tot = sum(frames) or 1
        wm = lambda k: round(sum(fr * (f.get(k) or 0) for fr, f in zip(frames, w)) / tot, 1)
        mss = sorted(f['ms'] for f in w)
        r['perf'] = dict(ms=round(sum(dts) * 1000 / tot, 1), w90=mss[min(len(mss) - 1, int(0.9 * len(mss)))],
                         worst=mss[-1], n=len(w), secs=round(sum(dts)),
                         prep=wm('prep'), gpu=wm('gpu'), back=wm('back'), settle=wm('settle'), fetch=wm('fetch'),
                         watch=wm('watch'), snap=wm('snap'), moves=wm('moves'), guards=wm('guards'),
                         dropped=wm('dropped'), priv=max((f.get('priv') or 0) for f in w),
                         vram=max((f.get('vram') or 0) for f in w))
    # steady: ms/frame in the window scene itself, independent of the anchor (look lane, 2026-11-26). Runs of one
    # commit differ by when the scene starts (world+60..140 s: loading after the skip varies with the remap waits),
    # and the key script's camera turn is at a fixed world+175 s, so the hint (anchor) may come after the turn and
    # the anchored window then does not exist (t12c1). steady = frame-weighted ms/frame from scene start+30 s to the
    # earlier of scene start+90 s and world+174 s (before the turn), if that is >= 20 s.
    if not QUICK and L['world']:
        sc0 = scene_start(L, files, w0)
        if not sc0:
            # the K16 template is a render of the old base: a base that renders the room differently (cgbase: structure
            # 0.2-0.3 against it) never "matches". Then the scene library decides: the first saved frame the story
            # labelling puts in the window scene (scene_score.py, ref/scenes.tsv).
            try:
                import scene_score as scene_lib
                fr_out = []
                scene_lib.story_scores(label, upto='window', frames_out=fr_out)
                wins = [int(n[1:]) for n, _, sc_ in fr_out if sc_ == 'window' and n[1:].isdigit()]
                if wins and min(wins) in L['saved']:
                    sc0 = L['saved'][min(wins)]
            except Exception as e:
                r['scene_err'] = f'{type(e).__name__}: {e}'[:80]
        r['scene_s'] = round(sc0 - L['world'][0], 1) if sc0 else None
        if sc0:
            ta = turn_at(L)
            turn = L['world'][0] + ta - 1 if ta is not None else float('inf')   # no turn key: no limit
            a0, a1 = sc0 + 30, min(sc0 + 90, turn)
            sw = [f for f in L['frames'] if a0 <= f['t'] <= a1]
            if a1 - a0 >= 20 and len(sw) >= 3:
                d2 = [b['t'] - a['t'] for a, b in zip(sw, sw[1:])]
                fr2 = sum(d * f['fps'] for d, f in zip(d2, sw[1:])) or 1
                r['steady'] = dict(ms=round(sum(d2) * 1000 / fr2, 1), secs=round(sum(d2)), at=round(a0 - L['world'][0]))
    # BUILDING (look lane, 2026-11-26; drops: Series X variance came from builds beside the run, cg3 157 s, cgpair1
    # 122 s): the share of the speed window during which a build ran beside the game (res sampler's builds column,
    # ext/res_<label>.csv, one row a second) or host pipelines were being made (the log's "being made" counts). From
    # BUILD_SHARE on, the run gets no speed verdict (SCORE "NO SPEED VERDICT (BUILDING ...)"), on both profiles.
    win0, win1 = ((L['world'][0] + r['steady']['at'], L['world'][0] + r['steady']['at'] + r['steady']['secs'])
                  if r.get('steady') else (t_from, L['frames'][-1]['t'] if L['frames'] else t_from))
    if win1 > win0:
        bsec = res_builds(label, win0, win1)
        making = [f for f in L['frames'] if win0 <= f['t'] <= win1]
        mk = sum(1 for f in making if f.get('making', 0) >= 20) / len(making) if making else 0.0
        share = max(bsec if bsec is not None else 0.0, mk)
        r['building'] = dict(share=round(share * 100), builds=None if bsec is None else round(bsec * 100),
                             making=round(mk * 100), window=f"world+{win0 - L['world'][0]:.0f}..{win1 - L['world'][0]:.0f}s"
                             if L['world'] else '')
    # true frame times (VICTORY_FRAME_HIST=1 builds): merged buckets over the perf window
    hs = [h for h in L.get('hist', []) if h['t'] >= t_from]
    if hs and r.get('perf'):
        edges = HIST_EDGES + [float('inf')]
        tot = [sum(h['b'][i] for h in hs if len(h['b']) == len(edges)) for i in range(len(edges))]
        n = sum(tot)
        def q(x):
            c = 0
            for e, k in zip(edges, tot):
                c += k
                if c >= x * n:
                    return e
            return edges[-1]
        r['perf'].update(hn=n, hp50=q(0.5), hp99=q(0.99), hworst=max(h['worst'] for h in hs),
                         h100=sum(k for e, k in zip(edges, tot) if e > 100))
        # exact, from the times themselves (lines with '; times'): avg fps, p99, 1% low (fps over the slowest 1%)
        ts_ = sorted(x for h in hs for x in h.get('times', []))
        if len(ts_) >= 20:
            k = max(1, -(-len(ts_) // 100))
            r['perf'].update(tn=len(ts_), tavg=round(1000 * len(ts_) / sum(ts_), 2),
                             tp50=ts_[round((len(ts_) - 1) * 0.5)], tp99=ts_[round((len(ts_) - 1) * 0.99)],
                             tlow=round(1000 * k / sum(ts_[-k:]), 2), tworst=ts_[-1],
                             t50=sum(1 for x in ts_ if x > 50), t100=sum(1 for x in ts_ if x > 100))
    # resources (vg6_run.sh samplers): from the perf window start (anchor) to the end
    res, gpu = load_resources(label, L['start'])
    if res or gpu:
        r['res'] = resource_summary(res, gpu, t_from, (L['end'] or 0) + 2)
        r['res_all_builds'] = sum(1 for t, d in res if d.get('builds', 0) > 0)
    # the load phase: world -> anchor
    if L['world'] and anchor:
        lw = [f for f in L['frames'] if L['world'][0] <= f['t'] <= L['saved'].get(anchor, 0)]
        if lw:
            r['load_prep'] = round(st.mean(f['prep'] for f in lw), 1)
    # images
    r['img'] = {}
    # Low fps puts the reference moment +-1 s or more off a fixed frame: every reference is matched against the best
    # captured frame within +-WIN s of the expected time (fewest changed tiles, then highest SSIM).
    def window(t0):
        return [n for n in sorted(files) if n > w0 and abs(L['saved'].get(n, -1e9) - t0) <= WIN]

    def best(t0, refp, fallback=None):
        cand = window(t0) or ([fallback] if fallback in files else [])
        if not cand:
            return None
        rim = load(refp) if refp and os.path.exists(refp) else None
        scored = []
        for n in cand:
            im = load(files[n])
            if im is None:
                continue
            if rim is None:
                return n, im, None
            scored.append((changed_pct(im, rim), -ssim(im, rim), n, im))
        if not scored:
            return None
        c, ns, n, im = min(scored, key=lambda x: x[:2])
        return n, im, (round(-ns, 3), round(c, 1))

    if anchor:
        for k in KS:
            n0 = anchor + k
            t0 = L['saved'].get(n0)
            got = best(t0, os.path.join(REF, f'K{k}.png'), n0) if t0 is not None else (
                (n0, load(files[n0]), None) if n0 in files else None)
            if not got or got[1] is None:
                continue
            n, im, sc = got
            e = dict(path=files[n], frame=n, black=round(black_pct(im), 1), garbage=garbage_tiles(im))
            if sc:
                e['ssim_ref'], e['chg_ref'] = sc
            r['img'][k] = e
    # the moved frame (scripted camera turn + step back)
    base = L['world'][0] if L['world'] else 0
    if QUICK and L['world']:
        sc = scene_start(L, files, w0)
        r['scene_s'] = round(sc - L['world'][0], 1) if sc else None
        base = sc or L['world'][0] + 1e9

    def after(secs):
        return [n for n in sorted(files) if n > w0 and n in L['saved'] and L['saved'][n] >= base + secs]
    if QUICK and L['world']:
        st_ = after(QUICK_STILL)
        im = load(files[st_[0]]) if st_ else None
        if im is not None:   # stands in for K48 (the still side of the moved check, and the real-ref K16 slot)
            r['img'][48] = r['img'][16] = dict(path=files[st_[0]], frame=st_[0], black=round(black_pct(im), 1), garbage=garbage_tiles(im))
    if L['world']:
        ta = turn_at(L)
        mv = after(QUICK_MOVED if QUICK else (ta + 6 if ta is not None else MOVED_AT))
        refp = os.path.join(REF, 'M.png')
        got = best(L['saved'][mv[0]], None if QUICK else refp, mv[0]) if mv else None
        im = got[1] if got else None
        if im is not None:
            e = dict(frame=got[0], black=round(black_pct(im), 1), garbage=garbage_tiles(im))
            k48 = r['img'].get(48)
            if k48:
                e['still'] = round(ssim(im, load(k48['path'])), 3)
            if got[2]:
                e['ssim_ref'], e['chg_ref'] = got[2]
            r['moved'] = e
    # similarity to the real console (information): best structure score of K16 and the moved frame over all stills
    real = real_stills()
    if real:
        for key, n in (('K16', r['img'].get(16, {}).get('frame')), ('M', r.get('moved', {}).get('frame'))):
            t0 = L['saved'].get(n)
            ims = [load(files[m]) for m in (window(t0) if t0 is not None else [n] if n in files else [])]
            ims = [im for im in ims if im is not None]
            if ims:
                sc = max(((structure_score(im, ri), name) for im in ims for name, ri in real), key=lambda x: x[0])
                r.setdefault('real', {})[key] = (round(sc[0], 3), sc[1])
    # per scene: each real-still folder (window, cell, corridor, office, outdoor) against the best frame of the whole
    # run after the first 3D frame (every 2nd captured frame, at most 150): speed and pose no longer decide which frame
    # is compared. Plus, on the K16 frame (same pose as the real still window_476): window sharpness vs the real frosted
    # glass, and the right third's luma vs the real still (window_sharpness, right_luma).
    if L['world'] and real:
        after_w = [n for n in sorted(files) if n > w0 and n in L['saved']][::2]
        if len(after_w) > 150:
            after_w = after_w[::len(after_w) // 150 + 1]
        best_s = {}
        for n in after_w:
            im = load(files[n])
            if im is None or float(cv2.cvtColor(im, cv2.COLOR_BGR2GRAY)[130:950:4, ::4].std()) < 12:
                continue   # fades and loading screens
            for name, ri in real:
                scene = name.split('/')[0]
                if scene == 'credits':
                    continue
                v = scene_score(im, ri)
                pf = L.setdefault('scn_by_frame', {}).setdefault(n, {})   # (the live split's per-side scene scores)
                pf[scene] = max(pf.get(scene, -1), v)
                if v > best_s.get(scene, (-1,))[0]:
                    best_s[scene] = (round(v, 3), n)
        r['real_scene'] = best_s
    # per-scene scores vs the video's scene library (scene_score.py story mode, ref/scenes.tsv): frames labelled by scene
    # in story order, then structure and luma/colour gaps vs the scene's reference median. A run reaches up to
    # VG6_SCENES_UPTO=<scene> (from its env line; default cell: the fixed key scripts stop in the cell).
    if L['world']:
        try:
            import scene_score as scene_lib   # (the module; scene_score() above is the judge's own)
            m = re.search(r'VG6_SCENES_UPTO=(\S+)', L.get('header', ''))
            r["scenes2"] = scene_lib.story_scores(label, upto=m.group(1) if m else 'cell')
        except Exception as e:   # never lose a verdict to the scene scorer
            r['scenes2_err'] = f'{type(e).__name__}: {e}'[:120]
    k16 = r['img'].get(16)
    if k16:   # the anchored window view (same pose in every run; the best-matching window frame varies in pose)
        im = load(k16['path'])
        rw = load(os.path.join(REAL, REAL_WINDOW))
        if im is not None and rw is not None:
            import math
            r['sharp'] = window_sharpness(im)
            r['sharp_gap'] = round(abs(math.log2(max(r['sharp'], 1) / max(window_sharpness(rw), 1))), 2)
            r['right_luma'] = right_luma(im)
            r['right_gap'] = round(abs(r['right_luma'] - right_luma(rw)), 1)
    # opening credits vs the user video (frames before the cutscene was skipped)
    if L['world']:
        cs = []
        for name, ri in real_stills():
            m = re.match(r'credits/credits_w(\d+)\.png$', name)
            if not m:
                continue
            o = int(m.group(1))
            lo, hi = L['world'][0] + o * 0.8 - 8, L['world'][0] + o * 1.6 + 8
            cand = [n for n in sorted(files) if n > w0 and lo <= L['saved'].get(n, 0) <= hi][::3][:12]
            sc = [structure_score(im, ri) for im in (load(files[n]) for n in cand) if im is not None]
            if sc:
                cs.append((o, round(max(sc), 3)))
        if cs:
            r['credits'] = cs
    if L.get('prof') or L.get('pmem'):   # VICTORY_PROFILE=1 (local/prof): never lose a verdict to it
        try:
            r['prof_lines'] = prof_lines(label, L, t_from, r.get('perf'))
        except Exception as e:
            r['prof_lines'] = [f"PROF {label} failed: {type(e).__name__}: {e}"[:200]]
    if L.get('live'):   # in-run A/B: per-side stats (never lose a verdict to it)
        try:
            live_split(r, L, files)
        except Exception as e:
            r['live_lines'] = [f"LIVE {label} split failed: {type(e).__name__}: {e}"[:200]]
    # verdict
    why = []
    if L['devlost']:
        why.append(f'devlost={L["devlost"]}')
    if not L['frames'] or r['last_frame'] == 0:
        why.append('no frames')
    if L['crash'] and not L['frames']:
        why.append('crash')
    if L.get('breakpad') or L.get('fatal'):
        why.append(f"title fatal {L.get('fatal', '(crash reporter ran)')}")
    if r['tdr']:
        r['verdict'] = 'INVALID'
        why.append(f"{r['tdr']} GPU reset event(s) (TDR) in the System log during the run: another GPU user or a hang")
    elif why and not anchor or L['devlost'] or L.get('breakpad'):
        r['verdict'] = 'DEAD'
    elif QUICK:
        m = r.get('moved')
        bl = max([e['black'] for e in r['img'].values()] + [m['black'] if m else 0])
        ga = max([e['garbage'] for e in r['img'].values()] + [m['garbage'] if m else 0])
        if not m or not r['img']:
            r['verdict'] = 'NOFRAMES'
            why.append('no still/moved frame (world never reached or killed early)')
        elif bl > T['black_pct'] or ga > T['garbage_tiles']:
            r['verdict'] = 'GLITCH'
            why.append(f'black={bl} garbage={ga}')
        else:
            # still is information only: the scene opens with a scripted camera move (refw1/3, mv2 without input:
            # still 0.40-0.73), and the player gets control only ~50 s after the scene starts (the hint box).
            r['verdict'] = 'QOK'
    elif not anchor:
        r['verdict'] = 'NOANCHOR'
    else:
        bl = max((e['black'] for e in r['img'].values()), default=0)
        ga = max((e['garbage'] for e in r['img'].values()), default=0)
        sr = [e['ssim_ref'] for e in r['img'].values() if 'ssim_ref' in e]
        tr = [e['chg_ref'] for e in r['img'].values() if 'chg_ref' in e]
        if bl > T['black_pct'] or ga > T['garbage_tiles']:
            r['verdict'] = 'GLITCH'
            why.append(f'black={bl} garbage={ga}')
        elif tr and max(tr) > T['chg_pct']:
            r['verdict'] = 'DIFF'
            why.append(f'changed tiles vs ref {max(tr)}% (ssim {min(sr)})')
        else:
            r['verdict'] = 'OK'
    # No verdict for a run whose speed says nothing about its code (look lane, 2026-11-26):
    #   COLD   >= 500 host pipelines being made at once between world-90 s and world+120 s: the pipeline cache was
    #          cold for this exe (i1/main11: 1600 from world-30 to +35, then ~100 s of slow loading; warm runs: 0)
    #   REMAP  after world+60 s, the title's memory remapping takes >= half the frame time in >= half the 5-s lines,
    #          i.e. loading never settles (t12b1 08:56: 2.2-11 s a frame "waiting for title memory to hold still",
    #          card idle, no pipelines made; shotc1 08:29 the same; in good and cold runs it settles by world+~140 s)
    # Only for slow runs (no anchor, or > 400 ms/frame), so a good run never loses its verdict.
    r['cold'] = r['remap'] = None
    if L['world'] and r['verdict'] not in ('INVALID', 'DEAD') and (r['verdict'] == 'NOANCHOR' or (r.get('perf') or {}).get('ms', 0) > 400):
        w0t = L['world'][0]
        near = [f for f in L['frames'] if w0t - 90 <= f['t'] <= w0t + 120 and f.get('making', 0) >= 500]
        if near:
            r['cold'] = (int(max(f['making'] for f in near)), round(near[0]['t'] - w0t))
        late = [f for f in L['frames'] if f['t'] >= w0t + 60 and f.get('ms')]
        if late:
            storm = sum(1 for f in late if f.get('remap', 0) >= 0.5 * f['ms'])
            if storm >= 0.5 * len(late):
                r['remap'] = (round(100 * storm / len(late)), round(max(f.get('remap', 0) for f in late)))
        cold_txt = (f"{r['cold'][0]} pipelines being made at world{r['cold'][1]:+d} s (cold pipeline cache)" if r['cold'] else '')
        if r['remap']:
            r['verdict'] = 'REMAP'
            why.append(f"the title's memory remapping took >= half the frame time in {r['remap'][0]}% of the lines after "
                       f"world+60 s (max {r['remap'][1]} ms a frame): loading never settled, no verdict on the code"
                       + (f"; also {cold_txt}" if cold_txt else ''))
        elif r['cold']:
            r['verdict'] = 'COLD'
            why.append(cold_txt + ': no verdict on the code')
    if r.get('tdr_ignored'):
        why.append(f"({r['tdr_ignored']})")
    r['why'] = ' '.join(why)
    return r


def line(r):
    s = f"JUDGE {r['label']} {r['verdict']}"
    s += f" commit={r.get('commit', '?')}"
    if r.get('anchor'):
        s += f" anchor=f{r['anchor']}@{r['anchor_s']}s world=f{r['world_frame']}@{r['world_s']}s cell@{r.get('cell_s')}s"
    else:
        s += f" anchor=none world={r.get('world_frame')}@{r.get('world_s')}s last=f{r.get('last_frame')}"
    p = r.get('perf')
    if p:
        s += (f" | {p['ms']} ms/f ({1000 / p['ms']:.2f} fps) w90 {p['w90']} worst {p['worst']} over {p['secs']}s"
              f" | prep {p['prep']} gpu {p['gpu']} back {p['back']} settle {p['settle']} fetch {p['fetch']}"
              f" watch {p['watch']} snap {p['snap']} moves {p['moves']} guards {p['guards']} dropped {p['dropped']:.0f}"
              f" | priv {p['priv']:.0f}MB vram {p['vram']:.0f}MB")
        if p.get('tn'):
            s += (f" | frames {p['tn']}: avg {p['tavg']} fps, p50 {p['tp50']} p99 {p['tp99']} worst {p['tworst']} ms,"
                  f" 1% low {p['tlow']} fps, >50ms {p['t50']} >100ms {p['t100']}")
        elif p.get('hn'):
            s += f" | frames {p['hn']}: p50<={p['hp50']} p99<={p['hp99']} worst {p['hworst']} ms, >100ms {p['h100']}"
    q = r.get('res')
    if q:
        f = lambda k, fmt: (fmt.format(q[k]) if q.get(k) is not None else '?')
        s += (f" | res sm {f('sm', '{:.0f}')}% pwr {f('pwr', '{:.0f}')}W rxpci {f('rx', '{:.0f}')}/{f('rx90', '{:.0f}')}MB/s fb {f('fb', '{:.0f}')}MB"
              f" gpumem ded {f('ded', '{:.0f}')} shr {f('shr', '{:.0f}')}MB cpu {f('cpu', '{:.0f}')}% thr {f('thr', '{:.0f}')}%"
              f" coremax {f('coremax', '{:.0f}')}% avail {f('avail', '{:.0f}')}MB builds {q.get('builds', 0)}s/{r.get('res_all_builds', 0)}s")
    if r.get('load_prep') is not None:
        s += f" | load prep {r['load_prep']}"
    if r.get('img'):
        s += ' | img ' + ' '.join(
            f"K{k}:b{e['black']}/g{e['garbage']}" + (f"/s{e['ssim_ref']}/c{e['chg_ref']}%" if 'ssim_ref' in e else '')
            for k, e in sorted(r['img'].items()))
    m = r.get('moved')
    if m:
        s += f" | moved f{m['frame']}:b{m['black']}/g{m['garbage']}"
        if 'still' in m:
            s += f"/still{m['still']}"
        if 'ssim_ref' in m:
            s += f"/s{m['ssim_ref']}/c{m['chg_ref']}%"
    if r.get('real'):
        s += ' | real ' + ' '.join(f"{k}:{v[0]}({v[1]})" for k, v in r['real'].items())
    if r.get('real_scene'):
        s += ' | scenes ' + ' '.join(f"{k}:{v[0]}@f{v[1]}" for k, v in sorted(r['real_scene'].items()))
    if r.get('scenes2'):   # n frames / structure / luma gap / a* b* gaps / black % per scene (scene_score.py)
        s += ' | scn ' + ' '.join(f"{k}:n{v['n']}/s{v['struct']}/dL{v['dL']:+}/da{v['da']:+}/db{v['db']:+}/k{v['black']}"
                                  for k, v in r['scenes2'].items())
    elif r.get('scenes2_err'):
        s += f" | scn error {r['scenes2_err']}"
    if r.get('sharp') is not None:
        s += f" | window sharp {r['sharp']} (gap {r['sharp_gap']}) right third luma {r['right_luma']} (gap {r['right_gap']})"
    if r.get('scene_s') is not None or QUICK:
        s += f" | scene world+{r.get('scene_s')}s"
    if r.get('steady'):
        s += f" | steady {r['steady']['ms']} ms/f over {r['steady']['secs']}s from world+{r['steady']['at']}s (window view)"
    b = r.get('building')
    if b and b['share'] >= BUILD_SHARE * 100:
        s += f" | BUILDING {b['share']}% of the speed window {b['window']} (builds beside {b['builds']}%, pipelines being made {b['making']}%): no speed verdict"
    if r.get('credits'):
        c = r['credits']
        s += f" | credits n{len(c)} mean {sum(v for _, v in c) / len(c):.3f} " + ' '.join(f"w{o}:{v}" for o, v in c)
    if r.get('why'):
        s += f" | {r['why']}"
    if r.get('profile'):
        s += f" | profile {r['profile']}"
    return s


def summary(rs):
    ok = [r for r in rs if r.get('anchor')]
    out = [f"JUDGE-SUM n={len(rs)} anchored={len(ok)} " +
           ' '.join(f"{v}={sum(1 for r in rs if r['verdict'] == v)}" for v in ('OK', 'DIFF', 'GLITCH', 'NOANCHOR', 'DEAD', 'INVALID') + (('QOK', 'QSTILL', 'NOFRAMES') if QUICK else ()))]
    if ok:
        a = [r['anchor_s'] for r in ok if r['anchor_s'] is not None]
        if a:
            out.append(f"  anchor time {st.mean(a):.1f}s (min {min(a)} max {max(a)}) frame {min(r['anchor'] for r in ok)}..{max(r['anchor'] for r in ok)}")
    ms = [r['perf']['ms'] for r in ok if r.get('perf')]
    if len(ms) >= 1:
        sd = st.pstdev(ms) if len(ms) > 1 else 0
        out.append(f"  ms/frame mean {st.mean(ms):.1f} sd {sd:.1f} ({100 * sd / st.mean(ms):.1f}%) range {min(ms)}..{max(ms)}")
        for k in ('prep', 'gpu', 'back', 'settle', 'fetch'):
            v = [r['perf'][k] for r in ok if r.get('perf')]
            out.append(f"    {k:6s} mean {st.mean(v):.1f} range {min(v)}..{max(v)}")
    for k in KS:
        ims = [(r['label'], load(r['img'][k]['path'])) for r in ok if k in r.get('img', {})]
        if len(ims) >= 2:
            ss = [ssim(a[1], b[1]) for i, a in enumerate(ims) for b in ims[i + 1:]]
            worst = min(((ssim(a[1], b[1]), a[0], b[0]) for i, a in enumerate(ims) for b in ims[i + 1:]))
            cs = [changed_pct(a[1], b[1]) for i, a in enumerate(ims) for b in ims[i + 1:]]
            out.append(f"  K{k} pairwise changed tiles max {max(cs):.1f}% median {st.median(cs):.1f}%; SSIM min {min(ss):.3f} median {st.median(ss):.3f} (worst pair {worst[1]}~{worst[2]}); "
                       f"black max {max(r['img'][k]['black'] for r in ok if k in r['img'])} garbage max {max(r['img'][k]['garbage'] for r in ok if k in r['img'])}")
    return out


BUILD_SHARE = 0.2   # a speed window with a build beside the game for >= 20 % of it gets no speed verdict


def res_builds(label, t0, t1):
    """Share of the seconds in [t0, t1] (epoch) with a build running beside the game, from ext/res_<label>.csv (local
    times, column builds), or None without the file."""
    import csv
    p = os.path.join(EXT, f'res_{label}.csv')
    if not os.path.exists(p):
        return None
    n = b = 0
    try:
        for row in csv.DictReader(open(p, encoding='utf-8', errors='replace')):
            try:
                t = datetime.fromisoformat(row['t']).timestamp()   # local time, as the sampler wrote it
            except (ValueError, KeyError):
                continue
            if t0 <= t <= t1:
                n += 1
                b += (row.get('builds') or '0').strip() not in ('', '0')
    except OSError:
        return None
    return b / n if n else None


def make_ref(ref_label, labels):
    """--make-ref <ref_label> <labels...>: K frames of ref_label become ref/vg6_prologue/K<k>.png; tiles that change
    within a run between K16 and K48 in any of labels (own animation) become mask.npy."""
    import shutil
    rs = {l: judge_run(l) for l in [ref_label] + labels}
    m = np.zeros((11, 20), bool)
    for l, r in rs.items():
        if r.get('img') and 16 in r['img'] and 48 in r['img']:
            m |= tile_diff(load(r['img'][16]['path']), load(r['img'][48]['path'])) > T['tile_diff']
    m[1:4, 0:4] = True  # the hint box (fades out)
    np.save(os.path.join(REF, 'mask.npy'), m)
    for k, e in rs[ref_label]['img'].items():
        shutil.copy(e['path'], os.path.join(REF, f'K{k}.png'))
    with open(os.path.join(REF, 'SOURCE.txt'), 'w') as f:
        f.write(f"K frames from run {ref_label} (commit {rs[ref_label].get('commit')}), mask from {' '.join(rs)}: {int(m.sum())}/220 tiles masked\n")
    print(f"ref <- {ref_label}; mask {int(m.sum())}/220 tiles")


def main():
    args = sys.argv[1:]
    if args and args[0] == '--make-ref':
        make_ref(args[1], args[2:])
        return
    global QUICK
    QUICK = '--quick' in args
    global LIVE_WARM, LIVE_SETTLE
    for opt in ('--live-warm', '--live-settle'):   # the live split's warm-up (s after world) and settle (frames)
        if opt in args:
            i = args.index(opt)
            if opt == '--live-warm':
                LIVE_WARM = float(args[i + 1])
            else:
                LIVE_SETTLE = int(args[i + 1])
            del args[i:i + 2]
    while '--ignore-tdr' in args:   # --ignore-tdr <label>:<why>
        i = args.index('--ignore-tdr')
        lab, _, why = args[i + 1].partition(':')
        IGNORE_TDR[lab] = why or 'by request'
        del args[i:i + 2]
    hist = '--no-history' not in args
    js = '--json' in args
    labels = [a for a in args if not a.startswith('--')]
    if not labels:
        print(__doc__)
        sys.exit(1)
    rs = [judge_run(l) for l in labels]
    lines = []
    for r in rs:
        lines.append(line(r))
        try:   # the scorecard (scorecard.py): many axes, delta vs the baseline run (ref/scorecard_base.txt)
            import scorecard as SC
            bl, b = SC.base_score(judge_run)
            sc = SC.score(r, os.path.join(EXT, f"vg6_{r['label']}.log"))
            r['score'] = sc
            bld = r.get('building')
            if bld and bld['share'] >= BUILD_SHARE * 100 and r['verdict'] not in ('COLD', 'REMAP'):
                # correctness still compared; speed axes left out (a build beside the run moved them)
                quiet = {k: (None if k in ('ms', 'steady', 'w90', 'gpu') else v) for k, v in sc.items()}
                lines.append(SC.score_line(r['label'], sc).split(' | ')[0] + ' | vs ' + str(bl) + ': '
                             + SC.score_line(r['label'], quiet, bl, b if bl != r['label'] else None).split(' | vs ' + str(bl) + ': ', 1)[-1]
                             + f" | NO SPEED VERDICT (BUILDING {bld['share']}% of the speed window)")
            elif r['verdict'] in ('COLD', 'REMAP'):   # no comparison: the run's speed says nothing about its code
                lines.append(SC.score_line(r['label'], sc) + f" | vs {bl}: NO VERDICT ({r['verdict']})")
            else:
                lines.append(SC.score_line(r['label'], sc, bl, b if bl != r['label'] else None))
        except Exception as e:
            lines.append(f"SCORE {r['label']} failed: {e!r}")
        lines += r.get('live_lines', [])
        lines += r.get('prof_lines', [])
    lines += (summary(rs) if len(rs) > 1 else [])
    for l in lines:
        print(l)
    if js:
        print(json.dumps(rs, default=str, indent=1))
    if hist:
        with open(os.path.join(H, 'vg6_history.txt'), 'a', encoding='utf-8') as f:
            stamp = datetime.now().strftime('%H:%M')
            for l in lines:
                f.write(f'{stamp} {l}\n')


if __name__ == '__main__':
    main()
