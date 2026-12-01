"""rdc_report.py <capture.rdc> [--out DIR] [--top 50] [--targets 6]

One-shot report of a RenderDoc capture of the host D3D12 stream (made with rdc_capture.sh):
  1. per-event GPU durations (EventGPUDuration counter), top N, with the event name, pass and pipeline/shader names
  2. passes: consecutive actions with the same output targets (draws) or consecutive dispatches; per pass the
     number of draws/dispatches, GPU ms, targets
  3. render targets: every texture written as an output, with size/format and how many events write it
  4. images: the final presented image, plus the last output of the N passes with the most GPU time, as PNG
Writes everything to DIR (default <capture>_report/): report.txt (also printed), events.tsv (every event with GPU
time), passes.tsv, PNGs. Run via rdc_report.sh (it sets the RenderDoc Python module path).
"""
import os
import sys
from collections import defaultdict

sys.path.insert(0, r'%USERPROFILE%\gta\tools\renderdoc-py')
import renderdoc as rd  # noqa: E402


def main():
    args = sys.argv[1:]
    if not args:
        print(__doc__)
        sys.exit(1)
    path = args[0]
    out = path + '_report'
    top, ntarg = 50, 6
    if '--out' in args:
        out = args[args.index('--out') + 1]
    if '--top' in args:
        top = int(args[args.index('--top') + 1])
    if '--targets' in args:
        ntarg = int(args[args.index('--targets') + 1])
    os.makedirs(out, exist_ok=True)
    lines = []

    def say(s=''):
        print(s)
        lines.append(s)

    rd.InitialiseReplay(rd.GlobalEnvironment(), [])
    cap = rd.OpenCaptureFile()
    if cap.OpenFile(path, '', None) != rd.ResultCode.Succeeded:
        sys.exit(f'cannot open {path}')
    if not cap.LocalReplaySupport():
        sys.exit('capture cannot be replayed locally')
    res, ctl = cap.OpenCapture(rd.ReplayOptions(), None)
    if res != rd.ResultCode.Succeeded:
        sys.exit(f'replay failed: {res}')
    sf = ctl.GetStructuredFile()
    names = {r.resourceId: r.name for r in ctl.GetResources()}
    texs = {t.resourceId: t for t in ctl.GetTextures()}

    # flatten actions in order
    acts = []

    def walk(a, depth=0):
        for c in a:
            if c.children:
                walk(c.children, depth + 1)
            else:
                acts.append(c)
    walk(ctl.GetRootActions())
    F = rd.ActionFlags
    say(f'capture {path}: {len(acts)} actions, {sum(1 for a in acts if a.flags & F.Drawcall)} draws, '
        f'{sum(1 for a in acts if a.flags & F.Dispatch)} dispatches, {sum(1 for a in acts if a.flags & F.Copy)} copies, '
        f'{sum(1 for a in acts if a.flags & F.Clear)} clears')

    # GPU durations
    dur = {}
    if rd.GPUCounter.EventGPUDuration in ctl.EnumerateCounters():
        for r in ctl.FetchCounters([rd.GPUCounter.EventGPUDuration]):
            dur[r.eventId] = r.value.d * 1000.0  # s -> ms
    total = sum(dur.values())
    say(f'GPU time over all events: {total:.2f} ms (EventGPUDuration; replay timing, not in-game)')

    # passes
    def key(a):
        if a.flags & F.Dispatch:
            return ('compute',)
        if a.flags & F.Drawcall:
            return ('draw',) + tuple(int(o) for o in a.outputs if o != rd.ResourceId.Null()) + (int(a.depthOut),)
        return None
    passes = []
    cur = None
    pass_of = {}
    for a in acts:
        k = key(a)
        if k is None:
            continue
        if cur is None or cur['key'] != k:
            cur = dict(key=k, first=a.eventId, last=a.eventId, draws=0, dispatches=0, ms=0.0,
                       outputs=[o for o in a.outputs if o != rd.ResourceId.Null()], depth=a.depthOut)
            passes.append(cur)
        cur['last'] = a.eventId
        cur['draws' if a.flags & F.Drawcall else 'dispatches'] += 1
        cur['ms'] += dur.get(a.eventId, 0.0)
        pass_of[a.eventId] = len(passes) - 1

    def tname(rid):
        if rid == rd.ResourceId.Null():
            return '-'
        t = texs.get(rid)
        n = names.get(rid, str(int(rid)))
        return f'{n}[{t.width}x{t.height} {t.format.Name()}]' if t else n

    # top events
    say('')
    say(f'top {top} events by GPU time:')
    say('  eid     ms     pass  name | pipeline / shaders')
    srt = sorted(dur.items(), key=lambda kv: -kv[1])[:top]
    byid = {a.eventId: a for a in acts}
    for eid, ms in srt:
        a = byid.get(eid)
        if a is None:
            continue
        ctl.SetFrameEvent(eid, False)
        st = ctl.GetD3D12PipelineState()
        pso = names.get(st.pipelineResourceId, str(int(st.pipelineResourceId)))
        sh = []
        for stage, s in (('vs', st.vertexShader), ('ps', st.pixelShader), ('cs', st.computeShader),
                         ('ms', st.meshShader) if hasattr(st, 'meshShader') else (None, None)):
            if stage and s is not None and s.resourceId != rd.ResourceId.Null():
                sh.append(f'{stage}={names.get(s.resourceId, int(s.resourceId))}')
        say(f'  {eid:<7} {ms:6.3f} {pass_of.get(eid, -1):5d}  {a.GetName(sf)[:70]} | {pso} {" ".join(sh)}')

    # passes table
    say('')
    say(f'passes ({len(passes)}), by GPU time:')
    say('  pass  events        draws disp      ms  targets')
    for i, p in sorted(enumerate(passes), key=lambda ip: -ip[1]['ms'])[:40]:
        tg = ' '.join(tname(o) for o in p['outputs']) + (f' depth={tname(p["depth"])}' if p['depth'] != rd.ResourceId.Null() else '')
        say(f'  {i:4d}  {p["first"]:6d}-{p["last"]:<6d} {p["draws"]:5d} {p["dispatches"]:4d} {p["ms"]:7.3f}  {tg[:150]}')
    with open(os.path.join(out, 'passes.tsv'), 'w') as f:
        f.write('pass\tfirst\tlast\tdraws\tdispatches\tms\ttargets\n')
        for i, p in enumerate(passes):
            f.write(f'{i}\t{p["first"]}\t{p["last"]}\t{p["draws"]}\t{p["dispatches"]}\t{p["ms"]:.4f}\t'
                    f'{" ".join(tname(o) for o in p["outputs"])}\n')
    with open(os.path.join(out, 'events.tsv'), 'w', encoding='utf-8') as f:
        f.write('eid\tms\tpass\tflags\tname\n')
        for a in acts:
            f.write(f'{a.eventId}\t{dur.get(a.eventId, 0.0):.4f}\t{pass_of.get(a.eventId, -1)}\t{int(a.flags)}\t{a.GetName(sf)}\n')

    # render targets
    written = defaultdict(int)
    for a in acts:
        for o in list(a.outputs) + [a.depthOut]:
            if o != rd.ResourceId.Null():
                written[o] += 1
    say('')
    say(f'render targets written ({len(written)}):')
    for rid, n in sorted(written.items(), key=lambda kv: -kv[1])[:40]:
        say(f'  {tname(rid)}  written by {n} events')

    # images
    def save(rid, eid, fn):
        ctl.SetFrameEvent(eid, True)
        ts = rd.TextureSave()
        ts.resourceId = rid
        ts.destType = rd.FileType.PNG
        ts.alpha = rd.AlphaMapping.Discard
        r = ctl.SaveTexture(ts, os.path.join(out, fn))
        return r == rd.ResultCode.Succeeded if hasattr(rd, 'ResultCode') else bool(r)
    say('')
    swap = [t for t in texs.values() if t.creationFlags & rd.TextureCategory.SwapBuffer]
    last = acts[-1].eventId
    for t in swap[:2]:
        fn = f'final_{int(t.resourceId)}.png'
        say(f'final image: {fn} ({"ok" if save(t.resourceId, last, fn) else "FAILED"})')
    for i, p in sorted(enumerate(passes), key=lambda ip: -ip[1]['ms'])[:ntarg]:
        for o in p['outputs'][:2]:
            fn = f'pass{i:04d}_eid{p["last"]}_{int(o)}.png'
            say(f'pass {i} target {tname(o)}: {fn} ({"ok" if save(o, p["last"], fn) else "FAILED"})')
    with open(os.path.join(out, 'report.txt'), 'w', encoding='utf-8') as f:
        f.write('\n'.join(lines) + '\n')
    print(f'-> {out}')
    ctl.Shutdown()
    cap.Shutdown()
    rd.ShutdownReplay()


if __name__ == '__main__':
    main()
