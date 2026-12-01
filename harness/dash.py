#!/usr/bin/env python3
"""Read-only pipeline dashboard for a narrow pane.  python harness/dash.py [--once]
Recent runs: the mark after the drop count is the scorecard verdict vs the baseline (scorecard.py): ! worse,
+ better, = same, f faster only, s slower only, ~ mixed."""
import glob, os, re, shlex, subprocess, sys, time

H = os.path.dirname(os.path.abspath(__file__))
G = os.path.join(H, "..", "ext", "victory-gta6")
REFF = os.path.join(H, "..", "ext", "VIctory", "target", "release", "victory.ref")
W = 80
C = {"OK": "\033[32m", "DEAD": "\033[31m", "GLITCH": "\033[31m", "DIFF": "\033[33m", "B": "\033[1m", "D": "\033[2m"}
_subj = {}

def col(s, k):
    return C.get(k, "") + s + "\033[0m" if k in C else s

def sh(cmd, t=8):
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=t, errors="replace").stdout
    except Exception:
        return ""

def rd(p):
    try:
        with open(p, errors="replace") as f:
            return f.read()
    except OSError:
        return ""

def subject(h):
    if not h or h == "-":
        return ""
    if h not in _subj:
        _subj[h] = sh(["git", "-C", G, "log", "-1", "--format=%s", h]).strip()
    return _subj[h]

def hhmm(t):
    return time.strftime("%H:%M", time.localtime(t))

def parse_job(p):
    lines = rd(p).splitlines()
    label = cmd = ""
    if lines:
        m = re.match(r"LABEL=(.*)", lines[0])
        if m:
            try:
                label = " ".join(shlex.split(m.group(1)))
            except ValueError:
                label = m.group(1)
    cmd = lines[1] if len(lines) > 1 else ""
    ref = n = ""
    m = re.search(r"vg6_try\.sh\s+(?:--job\s+)?(\S+)\s+(\S+)\s+(\d+)", cmd)
    if m:
        ref, lab2, n = m.groups()
        if not label or label.startswith("vg6try"):
            label = lab2 if lab2 != "-" else label
    keys = " ".join(re.findall(r"\b(VICTORY_\w+=\S+|VG6_BUILD=\S+|SECS=\S+)", cmd))
    return label, ref, n, keys.replace(chr(92)+",", ",")

def running():
    out = sh(["bash", "-c", "ps -ef | grep 'vg6_try.sh --job' | grep -v grep"])
    for ln in out.splitlines():
        m = re.search(r"(\d\d):(\d\d):(\d\d)\s+bash harness/vg6_try\.sh --job (\S+) (\S+) (\S+)", ln)
        if m:
            h, mi, s, ref, label, n = m.groups()
            st = int(h) * 3600 + int(mi) * 60 + int(s)
            now = time.localtime()
            el = (now.tm_hour * 3600 + now.tm_min * 60 + now.tm_sec - st) % 86400
            return label, ref, "%dm%02ds" % (el // 60, el % 60)
    return None

def gpu_busy():
    return "victory.exe" in sh(["tasklist", "/FI", "IMAGENAME eq victory.exe", "/NH"]).lower()

def judge_rows(n=12):
    judged = {}  # label+n -> (mtime, last JUDGE line)
    scored = {}  # label+n -> scorecard verdict vs the baseline (SCORE ... | vs <base>: <verdict>)
    for p in glob.glob(os.path.join(H, "test_out", "try_*.txt")):
        mt = os.path.getmtime(p)
        for ln in rd(p).splitlines():
            m = re.match(r"JUDGE (\S+) ", ln) if ln.startswith("JUDGE ") else None
            if m:
                judged[m.group(1)] = (mt, ln)
            sm = re.match(r"SCORE (\S+) .*\| vs \S+: (\S+)", ln)
            if sm:
                scored[sm.group(1)] = sm.group(2)
    runs = {}  # key -> (ts, rc, dur, commit)
    for p in glob.glob(os.path.join(H, ".runq", "done", "*.out")):
        mt = os.path.getmtime(p)
        for ln in rd(p).splitlines():
            m = re.match(r"(\d\d):(\d\d) vg6 (\S+) rc=(\S+) dur=(\S+) commit=(\S+)", ln)
            if m:
                hh, mm, key, rc, dur, cm = m.groups()
                d = time.localtime(mt)
                ts = time.mktime((d.tm_year, d.tm_mon, d.tm_mday, int(hh), int(mm), 0, 0, 0, -1))
                if ts > mt + 120:
                    ts -= 86400
                if key not in runs or ts >= runs[key][0]:
                    runs[key] = (ts, rc, dur, cm)
    rows = []
    for key, (ts, rc, dur, cm) in runs.items():
        rows.append((ts, key, judged.get(key, (0, None))[1], rc, dur, cm))
    for key, (mt, ln) in judged.items():
        if key not in runs:
            rows.append((mt, key, ln, "", "", ""))
    rows.sort(key=lambda r: r[0])
    out = []
    for ts, key, ln, rc, dur, cm in rows[-n:]:
        if ln is None:
            out.append(dict(t=hhmm(ts), label=key, v="unjudged", fps="", ms="", drop="",
                            real="rc=%s %s" % (rc, dur), commit=cm))
            continue
        m = re.match(r"JUDGE (\S+) (\S+)", ln)
        g = lambda r: (re.search(r, ln) or [None, ""])[1]
        real = ""
        rm = re.search(r"\| real (K16:[\d.]+)[^ ]* (M:[\d.]+)?", ln)
        if rm:
            real = rm.group(1) + (" " + rm.group(2) if rm.group(2) else "")
        cmm = re.search(r"credits\S*?[: ]([\d.]+)", ln)
        if cmm:
            real += " cr:" + cmm.group(1)
        if not real:
            im = re.search(r"ssim ([\d.]+)", ln)
            real = "ssim " + im.group(1) if im else ""
        out.append(dict(t=hhmm(ts), label=key, v=m.group(2), fps=g(r"\(([\d.]+) fps\)"),
                        ms=g(r"\| ([\d.]+) ms/f"), drop=g(r"dropped (\d+)"), real=real,
                        commit=g(r"commit=(\w+)") or cm, sc=scored.get(key, "")))
    return out

def builds(n=5):
    rows = []
    for p in glob.glob(os.path.join(H, ".runq", "done", "*.out")):
        for ln in rd(p).splitlines():
            m = re.match(r"BUILD (\S+) -> (\w+) (\w+) OK", ln)
            if m:
                rows.append((os.path.getmtime(p), m.groups()))
    rows.sort()
    return rows[-n:]

def render():
    o = []
    run = running()
    busy = gpu_busy()
    cur = "%s  ref %s  %s" % run if run else "-"
    o.append(col("PIPELINE", "B") + "  " + time.strftime("%H:%M:%S") + "   GPU " +
             (col("BUSY", "DIFF") if busy or run else col("idle", "OK")))
    o.append("run: " + cur)
    if run:
        s = ""
        o.append("")
    qs = sorted(glob.glob(os.path.join(H, ".runq", "p*.job")))
    o.append(col("QUEUE (%d)" % len(qs), "B"))
    for p in qs[:12]:
        pr = os.path.basename(p)[:2]
        label, ref, n, keys = parse_job(p)
        o.append(("%s %-14s %-9s x%-2s %s" % (pr, label[:14], ref[:9], n, keys))[:W])
    if len(qs) > 12:
        o.append("   ... +%d more" % (len(qs) - 12))
    o.append("")
    o.append(col("RECENT RUNS", "B"))
    for r in reversed(judge_rows()):
        v = col("%-6s" % r["v"][:8], r["v"])
        sc = {"WORSE": "!", "BETTER": "+", "SAME": "=", "FASTER-ONLY": "f", "SLOWER-ONLY": "s", "MIXED": "~"}.get(r.get("sc", ""), " ")
        o.append("%s %-11s %-8s %5sfps d%-4s %s %s" % (r["t"], r["label"][:11], v, r["fps"], r["drop"], sc, r["real"][:20]))
        s = subject(r["commit"])
        if s:
            o.append(col("      " + r["commit"][:7] + " " + s[:W - 14], "D"))
    o.append("")
    o.append(col("BUILDS", "B"))
    for mt, (ref, h, kind) in reversed(builds()):
        o.append("%s %-22s %s %s" % (hhmm(mt), ref[:22], h, kind))
    cur = rd(REFF).split()
    if cur:
        o.append("exe: " + " ".join(c[:9] for c in cur))
    return "\n".join(o)

if __name__ == "__main__":
    if "--once" in sys.argv:
        print(re.sub(r"\033\[[\d;]*m", "", render()) if not sys.stdout.isatty() else render())
        sys.exit(0)
    try:
        while True:
            try:
                s = render()
            except Exception as e:
                s = "render error: %r" % e
            sys.stdout.write("\033[2J\033[H" + s + "\n")
            sys.stdout.flush()
            time.sleep(5)
    except KeyboardInterrupt:
        pass
