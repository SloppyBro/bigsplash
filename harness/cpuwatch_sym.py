"""Symbolize the title RIPs of a VICTORY_CPU_WATCH log against the Ghidra project (offline, no game).

  python cpuwatch_sym.py <run log> [--project DIR] [--module NAME] [--out FILE]
  python cpuwatch_sym.py --rva 13360a3 ea6d5a ...

Reads the `cpuwatch` lines of a run log (ext/vg6_<label>.log), collects every `<module>+0x<rva>` of the title
exe, asks Ghidra once for the function containing each (harness/ghidra/CpuWatchSym.java, headless, read-only,
no decompiling) and prints the cpuwatch lines with `[function+0xoff @exe+0xentry]` after each title address.
Answers are cached in harness/.cpuwatch_symcache.tsv per project, so a second pass needs no Ghidra.
Decompiled C of one function: ghidra_q.sh <out> <rva> (outside any repo).
One Ghidra process at a time: shares ghidra_q.sh's lock (harness/.ghidra_lock).
"""
import argparse
import os
import re
import subprocess
import sys
import tempfile
import time

H = os.path.dirname(os.path.abspath(__file__))
GHIDRA = r"%USERPROFILE%\AppData\Local\Programs\ghidra_12.2_PUBLIC\support\analyzeHeadless.bat"
JAVA_HOME = r"C:\Program Files\Eclipse Adoptium\jdk-25.0.5.10002-hotspot"
DEFAULT_PROJECT = r"%USERPROFILE%\gta\ghidra_deep"
DEFAULT_MODULE = "game_scarlett_master.exe"
CACHE = os.path.join(H, ".cpuwatch_symcache.tsv")
LOCK = os.path.join(H, ".ghidra_lock")


def load_cache(project):
    out = {}
    if os.path.exists(CACHE):
        for line in open(CACHE, encoding="utf-8"):
            parts = line.rstrip("\n").split("\t")
            if len(parts) >= 3 and parts[0] == project:
                out[int(parts[1], 16)] = parts[2]
    return out


def describe(fields):
    # rva, name, entry, off, size[, nearest ...]
    rva, name, entry, off = fields[0], fields[1], fields[2], fields[3]
    if name == "?":
        extra = fields[5] if len(fields) > 5 else "no symbol"
        return f"[no function; {extra}+0x{off}]"
    return f"[{name}+0x{off} @exe+0x{entry}]"


def ask_ghidra(project, rvas, program):
    """Runs CpuWatchSym.java over `rvas`; returns {rva: description}."""
    if not rvas:
        return {}
    gpr = [f for f in os.listdir(project) if f.endswith(".gpr")]
    if not gpr:
        sys.exit(f"no .gpr in {project}")
    name = gpr[0][:-4]
    fd, out = tempfile.mkstemp(suffix=".tsv", prefix="cpuwatch_sym_")
    os.close(fd)
    while True:
        try:
            os.mkdir(LOCK)
            break
        except FileExistsError:
            time.sleep(3)
    try:
        env = dict(os.environ, JAVA_HOME=JAVA_HOME, GHIDRA_HEADLESS_MAXMEM="12G")
        cmd = [GHIDRA, project, name, "-process", program, "-noanalysis", "-readOnly",
               "-scriptPath", os.path.join(H, "ghidra"), "-postScript", "CpuWatchSym.java", out]
        cmd += [f"{r:x}" for r in sorted(rvas)]
        p = subprocess.run(cmd, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True,
                           errors="replace")
        bad = [l for l in p.stdout.splitlines() if "ERROR" in l or "Exception" in l][:5]
        for l in bad:
            print("ghidra:", l, file=sys.stderr)
    finally:
        os.rmdir(LOCK)
    got = {}
    for line in open(out, encoding="utf-8", errors="replace"):
        f = line.rstrip("\n").split("\t")
        if len(f) >= 4:
            got[int(f[0], 16)] = describe(f)
    os.remove(out)
    return got


def symbolize(project, rvas, program):
    cache = load_cache(project)
    missing = sorted(set(rvas) - set(cache))
    if missing:
        new = ask_ghidra(project, missing, program)
        with open(CACHE, "a", encoding="utf-8") as c:
            for r, d in new.items():
                c.write(f"{project}\t{r:x}\t{d}\n")
        cache.update(new)
    return cache


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("log", nargs="?")
    ap.add_argument("--rva", nargs="+", help="symbolize these exe RVAs (hex) instead of a log")
    ap.add_argument("--project", default=DEFAULT_PROJECT)
    ap.add_argument("--module", default=DEFAULT_MODULE, help="title exe name as it appears in the log")
    ap.add_argument("--program", default=None, help="program name inside the Ghidra project (default: --module)")
    ap.add_argument("--out", help="write the annotated lines here too")
    a = ap.parse_args()
    program = a.program or a.module
    if a.rva:
        rvas = [int(r.replace("0x", ""), 16) for r in a.rva]
        names = symbolize(a.project, rvas, program)
        for r in rvas:
            print(f"exe+0x{r:x}  {names.get(r, '[not answered]')}")
        return 0
    if not a.log:
        ap.error("a log or --rva")
    pat = re.compile(re.escape(a.module) + r"\+0x([0-9a-fA-F]+)")
    lines = [l.rstrip("\n") for l in open(a.log, encoding="utf-8", errors="replace") if "cpuwatch" in l]
    rvas = {int(m.group(1), 16) for l in lines for m in pat.finditer(l)}
    names = symbolize(a.project, rvas, program) if rvas else {}
    out = [pat.sub(lambda m: m.group(0) + " " + names.get(int(m.group(1), 16), "[?]"), l) for l in lines]
    text = "\n".join(out)
    print(text)
    if a.out:
        with open(a.out, "w", encoding="utf-8") as f:
            f.write(text + "\n")
    print(f"# {len(lines)} cpuwatch lines, {len(rvas)} distinct title addresses", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
