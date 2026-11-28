"""slot_watch_report: what VICTORY_SLOT_WATCH logged in a run, against the run's latch verdict (OWNER: port).

  python harness/slot_watch_report.py <run label, e.g. latchw1> [...]

Reads ext/vg6_<label>1.log (or ext/vg6_<label>.log). Prints, per run:
- the pipeline-object changes of the watched program (frame, title pipeline, host PSO, root),
- its dropped draws (count by reason, first/last frame),
- per watch frame: the bound heaps (registered / host heap), the pool line, and the slots that are DIFFERS /
  no view record / null, plus every slot whose (host key, title key, held resource) changed since the last watch,
- the latch verdict from harness/latch_detect.py for the same run, so the change can be lined up with the latch frame.
"""
import os
import re
import subprocess
import sys

G = "%USERPROFILE%/gta/ext"
R_LINE = re.compile(r"slot watch: (.*)$")
R_FRAME = re.compile(r"\bframe=(\d+)")
R_SLOT = re.compile(r"^slot (\d+) (\S+): host key (.*?) title key (.*?) written (.*?) s holds (.*?) \| host (.*?) \| title (.*)$")


def log_of(label):
    for name in (f"vg6_{label}1.log", f"vg6_{label}.log"):
        p = os.path.join(G, name)
        if os.path.exists(p):
            return p, name[4:-4]
    return None, label


def report(label):
    path, run = log_of(label)
    if not path:
        print(f"{label}: no log")
        return
    verdict = subprocess.run([sys.executable, "%USERPROFILE%/gta/harness/latch_detect.py", run],
                             capture_output=True, text=True).stdout.strip()
    print(f"== {run}: {verdict}")
    objects, drops, frames = [], {}, {}
    for line in open(path, errors="replace"):
        m = R_LINE.search(line)
        if not m:
            continue
        text = m[1]
        f = R_FRAME.search(line)
        frame = int(f[1]) if f else -1
        if text.startswith("the program's pipeline objects changed"):
            objects.append((frame, re.findall(r"(title_pipeline|host_pso|root)=(\S+)", line)))
        elif text.startswith("a draw of the program was DROPPED"):
            why = re.search(r"why=\"?([^\"]*)\"?", line)
            d = drops.setdefault(why[1] if why else "?", [0, frame, frame])
            d[0] += 1
            d[2] = frame
        else:
            frames.setdefault(frame, []).append((line, text))
    for frame, o in objects:
        print(f"  f{frame} pipeline objects: " + " ".join(f"{k}={v}" for k, v in o))
    for why, (n, a, b) in drops.items():
        print(f"  dropped x{n} f{a}..f{b}: {why}")
    last = {}
    for frame in sorted(frames):
        heaps, pool, odd, changed = [], "", [], []
        for line, text in frames[frame]:
            if text.startswith("bound heap") or text.startswith("no registered") or text.startswith("the bound view heap"):
                heaps.append(re.sub(r".*slot watch: ", "", line.strip())[:160])
            elif text.startswith("pool:"):
                pool = text
            elif (s := R_SLOT.match(text)):
                idx, agree, hk, tk, held = s[1], s[2], s[3], s[4], s[6]
                if agree not in ("same", "dynamic") or "no view record" in text or "null" in s[7][:6]:
                    odd.append(f"{idx} {agree} host {s[7][:60]} | title {s[8][:60]}")
                state = (hk, tk, held)
                if idx in last and last[idx] != state:
                    changed.append(f"{idx}: {last[idx]} -> {state}")
                last[idx] = state
        print(f"  f{frame}: {pool}")
        for h in heaps:
            print(f"    {h}")
        for o in odd[:8]:
            print(f"    ODD {o}")
        for c in changed[:8]:
            print(f"    CHANGED {c}")


if __name__ == "__main__":
    for label in sys.argv[1:]:
        report(label)
