"""rdc_capture.py <out.rdc> <frame> <exe> [args...]

Launch <exe> under RenderDoc (our renderdoc-py module, RenderDoc 1.47), queue a capture of present number <frame>,
wait for it and move the capture to <out.rdc>. Prints progress; exit 0 when the capture is there, 2 if the target
went away first. The target keeps running afterwards: the caller (rdc_capture.sh) kills it.
(rdc-cli's own `capture` needs a newer renderdoc module: rd.GetDefaultCaptureOptions is missing in 1.47.)
"""
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, r'%USERPROFILE%\gta\tools\renderdoc-py')
import renderdoc as rd  # noqa: E402


def main():
    out, frame, exe, args = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4:]
    opts = rd.CaptureOptions()
    opts.allowFullscreen = True
    opts.allowVSync = True
    opts.refAllResources = os.environ.get('RDC_REF_ALL', '0') == '1'
    opts.captureAllCmdLists = True
    template = os.path.splitext(out)[0]
    log = os.environ.get('VG6_LOG_W')
    if log:
        # the game logs to stderr; a process RenderDoc starts does not inherit our handles, so cmd.exe starts the game
        # with its stderr appended to the run's log, and RenderDoc follows into the child (NewChild below)
        opts.hookIntoChildren = True
        cmdline = '/S /C "' + subprocess.list2cmdline([exe] + args) + f' >> "{log}" 2>&1"'
        exe = os.path.join(os.environ.get('SystemRoot', r'C:\Windows'), 'System32', 'cmd.exe')
    else:
        cmdline = subprocess.list2cmdline(args)
    res = rd.ExecuteAndInject(exe, os.getcwd(), cmdline, [], template, opts, False)
    if res.result != rd.ResultCode.Succeeded or res.ident == 0:
        print(f'rdc_capture: inject failed: {res.result}', flush=True)
        sys.exit(3)
    print(f'rdc_capture: injected, ident {res.ident}', flush=True)
    tc = None
    for _ in range(120):
        tc = rd.CreateTargetControl('', res.ident, 'vg6', True)
        if tc is not None and tc.Connected():
            break
        time.sleep(0.5)
    if tc is None or not tc.Connected():
        print('rdc_capture: could not connect to the target', flush=True)
        sys.exit(3)
    print(f'rdc_capture: connected to {tc.GetTarget()}', flush=True)
    if not log:
        tc.QueueCapture(frame, 1)
        print(f'rdc_capture: capture queued at frame {frame}', flush=True)
    t0 = time.time()
    last = 0
    while True:
        msg = tc.ReceiveMessage(None)
        T = rd.TargetControlMessageType
        if msg.type == T.Disconnected:
            print(f'rdc_capture: target gone after {time.time() - t0:.0f} s, no capture', flush=True)
            sys.exit(2)
        if msg.type == T.NewCapture:
            path = msg.newCapture.path
            print(f'rdc_capture: capture {path} (frame {msg.newCapture.frameNumber}) after {time.time() - t0:.0f} s', flush=True)
            # the target writes it; wait until its size stops changing
            size = -1
            while True:
                time.sleep(2)
                s = os.path.getsize(path) if os.path.exists(path) else -1
                if s == size and s > 0:
                    break
                size = s
            if os.path.abspath(path) != os.path.abspath(out):
                shutil.move(path, out)
            print(f'rdc_capture: {out} {os.path.getsize(out) >> 20} MB', flush=True)
            tc.Shutdown()
            return
        if msg.type == T.NewChild and log:
            child = msg.newChild.ident
            print(f'rdc_capture: child pid {msg.newChild.processId} ident {child}', flush=True)
            tc.Shutdown()
            tc = None
            for _ in range(120):
                tc = rd.CreateTargetControl('', child, 'vg6', True)
                if tc is not None and tc.Connected():
                    break
                time.sleep(0.5)
            if tc is None or not tc.Connected():
                print('rdc_capture: could not connect to the child', flush=True)
                sys.exit(3)
            tc.QueueCapture(frame, 1)
            print(f'rdc_capture: connected to {tc.GetTarget()}; capture queued at frame {frame}', flush=True)
            log = None
            continue
        if msg.type == T.RegisterAPI:
            print(f'rdc_capture: API {msg.apiUse.name}', flush=True)
        if time.time() - last > 30:
            last = time.time()
            print(f'rdc_capture: waiting ({time.time() - t0:.0f} s)', flush=True)
        time.sleep(0.2)


if __name__ == '__main__':
    main()
