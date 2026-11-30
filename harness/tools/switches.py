#!/usr/bin/env python3
"""Inventory of the VICTORY_* switches a victory-gta6 ref reads (hygiene lane, 11-30).

usage: switches.py [--ref local/play-rt8] [--days 3] [--out harness/SWITCHES.md] [--tsv file]
(The hand-written part of the out file above "## Inventory" is kept.)

Per switch: area (crate/module of its first read), first read site (file:line, number of read sites), parse and
default (heuristic from the read site's code; "?" when not recognised), who sets it (the RT launcher
PLAY_GTA6_RT.cmd, the other PLAY_*.cmd launchers, harness/ref/cgbase_env.txt, harness scripts and env files) and
how often the last <days> days of runq jobs (.runq/done/*.job) set it.
Status (first match):
  PLAY        set by PLAY_GTA6_RT.cmd or cgbase_env.txt; configuration/paths (CONFIG below); on by default or a
              tunable whose default is used (non-diagnostic)
  DIAG        read only in unit tests; or a diagnostic switch (name or file) that is set somewhere or on by default
  EXPERIMENT  default off, set in a runq job of the last <days> days, or by a current harness script/env file
              (note "no job in the window": vg6_run/t4_check/lap set some themselves, so jobs alone undercount)
  DEAD        never set anywhere (no launcher, harness script, env file or runq job in <days> days): candidates for
              a reviewed retirement pass
A read site is a line where the name is a whole string literal ("VICTORY_X"); names only inside messages are skipped.
The parse column is a heuristic: check the code before acting on one.
"""
import argparse
import collections
import glob
import os
import re
import subprocess
import sys
import time

GTA = "%USERPROFILE%/gta"
REPO = GTA + "/ext/victory-gta6"
H = GTA + "/harness"

LIT = re.compile(r'"(VICTORY_[A-Z0-9_]+)"')
SET = re.compile(r'\b(VICTORY_[A-Z0-9_]+)=([^\s"&;)`\'\\]*)')
DIAG = re.compile(
    r"TRACE|LOG|DUMP|PROBE|WHY|_CHECK|CHECK_|CAPTURE|CAPSULE|DEBUG|STATS|TIMING|PROF|RTC_|_REC|REC_|RECORD|REPLAY|"
    r"BENCH|T4_|TEST|DIFF|PRINT|SAY|NOTES?$|COUNT|SAMPLE|SHOT|CENSUS|DRED|^VICTORY_AB$|BOOK|WITNESS|ORACLE|SPY|"
    r"VERIFY|AUDIT|SHOW_|_SHOW|WATCH$|_TAG|LIGHT_REFRESH|HOST_TRACE|ONLY$|_ONLY|STAMP|DESC_|MESH_TEST|DATAFLOW|HUNT|"
    r"BREAD|SEEN|MARK_|LOOK|BISECT|STALL|PEEK|_BLINK|TELL|NAME_|_NAMES"
)
# Hand-checked notes (the coupled and the defaulted switches).
NOTES = {
    "VICTORY_TEX_BY_ADDRESS": "=1 runs the tile-out pass; SET AT ALL (0 too) arms marking + fault halves (+ walker rebind "
                              "on play-rt8)",
    "VICTORY_TEX_REBIND": "walker rebind; play-rt8: only while TEX_BY_ADDRESS is set (armed)",
    "VICTORY_FAULT_SPLIT": "fault buffer halves (builder / readers); play-rt8: diagnostics only, or armed by TEX_BY_ADDRESS",
}


# Configuration and paths: not features (kept whether set or not).
CONFIG = {"CONFIG", "DATA_DIR", "GAME_DIR", "CACHE_DIR", "LOG", "TITLE", "KEYS", "TRANSLATOR", "TEST_TITLES",
          "SKIP_CPU_CHECK", "D3D12_WARP", "D3D12_DEBUG", "D3D12_GBV", "WINDOW_MAX", "DISPLAY_MODE", "PROCESS_PRIORITY",
          "EFFICIENCY_MODE", "STREAMLINE_DIR", "DLSS", "FRAMEGEN", "BVH_BUILDER", "CONSOLE"}


def in_test(ref, path, num):
    """Whether line `num` of `path` is inside the file's #[cfg(test)] module (from its first one on)."""
    lines = file_lines(ref, path)
    for i, line in enumerate(lines):
        if line.strip() == "#[cfg(test)]" and i + 1 < len(lines) and "mod " in lines[i + 1]:
            return num > i
    return "_tests.rs" in path or "/tests/" in path


def git(*args):
    return subprocess.run(["git", "-C", REPO, *args], capture_output=True, text=True, encoding="utf-8",
                          errors="replace").stdout


def area_of(path):
    p = path.replace("\\", "/")
    m = re.match(r"crates/victory-([a-z0-9_-]+)/src/(.*)\.rs$", p)
    if m:
        mod = m.group(2).split("/")[0]
        return f"{m.group(1)}/{mod}" if mod not in ("lib", "main") else m.group(1)
    m = re.match(r"apps/([a-z0-9_-]+)/src/(.*)\.rs$", p)
    if m:
        return f"app/{m.group(2).split('/')[0]}"
    m = re.match(r"tools/([a-z0-9_-]+)/(?:crates/([a-z0-9_-]+)/)?", p)
    if m:
        return "tools/" + (m.group(2) or m.group(1))
    return p.split("/")[0]


def classify(snip):
    """(parse, default) from the code around a read site."""
    s = snip
    if "map_or(!cfg!(test)" in s:
        return "on unless set otherwise (off in unit tests)", "on"
    if "toggled!" in s or re.search(r'is_none_or\(\|v\| v != "0"\)|map_or\(true, \|v\| v != "0"\)|!= Some\("0"\)', s):
        return "on unless =0", "on"
    if re.search(r'is_none_or\(\|v\| v == "1"\)|map_or\(true, \|v\| v == "1"\)', s):
        return "on unless set (=1 keeps on)", "on"
    if "switch::on(" in s or re.search(r'is_some_and\(\|v\| v != "0"\)|is_ok_and\(\|v\| v != "0"\)', s):
        return "on if set, not 0", "off"
    if re.search(r'== "1"|== Ok\("1"\)|Some\("1"\)|== "0"\)', s) and "unwrap_or(" not in s:
        if re.search(r'is_some_and\(\|v\| v == "0"\)|is_ok_and\(\|v\| v == "0"\)', s):
            return "off if =0", "on"
        return "on if =1", "off"
    m = re.search(r"unwrap_or\(([^()]*(?:\([^()]*\))?[^()]*)\)|map_or\(([0-9_.]+),", s)
    if m and ("parse" in s or "num" in s or "ms(" in s or "number(" in s or "of(" in s):
        return "number", (m.group(1) or m.group(2)).strip()
    if "ab::pick" in s or "switched(" in s:
        return "A/B (VICTORY_AB) or env", "-"
    if re.search(r"PathBuf|env_path|_DIR\"|_FILE\"|path", s):
        return "path/file", "unset"
    if "parse" in s:
        return "number", "unset"
    if re.search(r"\.is_some\(\)|\.is_ok\(\)", s):
        return "on if set (any value)", "off"
    if "match" in s or "as_deref" in s or "split" in s:
        return "value", "?"
    return "?", "?"


def read_sites(ref):
    out = git("grep", "-n", "-E", r'"VICTORY_[A-Z0-9_]+"', ref, "--", "*.rs")
    sites = collections.defaultdict(list)
    for line in out.splitlines():
        _, path, num, text = line.split(":", 3)
        stripped = text.strip()
        if stripped.startswith("//"):
            continue
        for name in LIT.findall(text):
            sites[name].append((path, int(num)))
    return sites


def file_lines(ref, path, cache={}):
    if path not in cache:
        cache[path] = git("show", f"{ref}:{path}").splitlines()
    return cache[path]


def setters():
    """name -> {source: set(values)} from launchers, env files and harness scripts."""
    found = collections.defaultdict(lambda: collections.defaultdict(set))
    files = [(f, "RT") for f in [GTA + "/PLAY_GTA6_RT.cmd"]]
    files += [(f, "launch:" + os.path.basename(f)[10:-4]) for f in glob.glob(GTA + "/PLAY_GTA6*.cmd")
              if not f.endswith("PLAY_GTA6_RT.cmd")]
    files += [(H + "/ref/cgbase_env.txt", "cgbase")]
    for pat in ("*.sh", "*.py", "tools/*.py", "tools/*.sh", "ref/*env*.txt", "lanes/*env*.txt"):
        for f in glob.glob(f"{H}/{pat}"):
            if not f.endswith("cgbase_env.txt"):
                files.append((f, "h:" + os.path.basename(f)))
    for f, src in files:
        try:
            text = open(f, encoding="utf-8", errors="replace").read()
        except OSError:
            continue
        for line in text.splitlines():
            t = line.strip()
            if t.lower().startswith(("rem ", "::")) or (t.startswith("#") and not src.startswith("h:vg6_default")):
                continue
            for name, value in SET.findall(line):
                found[name][src].add(value)
    return found


def history(days):
    """name -> (jobs that set it, values seen) over the last <days> days of runq jobs."""
    cut = time.time() - days * 86400
    jobs = collections.Counter()
    values = collections.defaultdict(collections.Counter)
    for f in glob.glob(H + "/.runq/done/*.job"):
        if os.path.getmtime(f) < cut:
            continue
        text = open(f, encoding="utf-8", errors="replace").read()
        seen = {}
        for name, value in SET.findall(text):
            seen[name] = value
        for name, value in seen.items():
            jobs[name] += 1
            values[name][value] += 1
    return jobs, values


def short_values(vals, most=3):
    v = sorted(vals)
    return ",".join(v[:most]) + ("+" if len(v) > most else "")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ref", default="local/play-rt8")
    ap.add_argument("--days", type=float, default=3)
    ap.add_argument("--out", default=H + "/SWITCHES.md")
    ap.add_argument("--tsv")
    a = ap.parse_args()

    sha = git("rev-parse", "--short=8", a.ref).strip()
    sites = read_sites(a.ref)
    internal = set()
    for line in git("grep", "-n", "-E", r'(\.env|set_var)\("VICTORY_', a.ref, "--", "*.rs").splitlines():
        _, path, num, text = line.split(":", 3)
        if not in_test(a.ref, path, int(num)):
            internal.update(LIT.findall(text))
    sets = setters()
    jobs, jobvals = history(a.days)
    rows = []
    for name, where in sites.items():
        where.sort(key=lambda w: ("_tests.rs" in w[0] or "/tests/" in w[0], w))
        path, num = where[0]
        parse, default = "?", "?"
        for p, n in where:
            lines = file_lines(a.ref, p)
            snip = " ".join(lines[max(0, n - 2):n + 2])
            pp, dd = classify(snip)
            if pp != "?" and parse == "?":
                parse, default = pp, dd
                path, num = p, n
            if pp != "?" and not pp.startswith("A/B"):
                # (the in-run A/B pick comes before the variable's own read: that one tells the default)
                parse, default = pp, dd
                path, num = p, n
                break
        src = sets.get(name, {})
        rt = short_values(src["RT"]) if "RT" in src else ""
        cg = short_values(src["cgbase"]) if "cgbase" in src else ""
        launch = " ".join(f"{k[7:]}={short_values(v)}" for k, v in src.items() if k.startswith("launch:"))
        scripts = sorted(k[2:] for k in src if k.startswith("h:"))
        njob = jobs.get(name, 0)
        jv = ",".join(f"{v or '\"\"'}" for v, _ in jobvals[name].most_common(3)) if njob else ""
        test_only = all(in_test(a.ref, p, n) for p, n in where)
        diag = (bool(DIAG.search(name[8:])) or test_only or "_tests.rs" in path or "/tests/" in path
                or path.startswith("tools/"))
        anywhere = bool(src) or njob > 0
        note = NOTES.get(name, "")
        if rt or cg:
            status = "PLAY"
        elif name[8:] in CONFIG:
            status, note = "PLAY", note or "config"
        elif test_only:
            status, note = "DIAG", note or "unit tests only"
        elif name in internal:
            status, note = "PLAY", note or "internal: set by the code for a child process or bench"
        elif diag:
            status = "DIAG" if anywhere or default == "on" else "DEAD"
        elif default == "on" or (parse == "number" and default not in ("unset", "0", "?")):
            status = "PLAY"
        elif njob:
            status = "EXPERIMENT"
        elif scripts:
            status = "EXPERIMENT"
            note = note or "no job in the window; scripts: " + " ".join(scripts[:2]) + ("+" if len(scripts) > 2 else "")
        else:
            status = "DEAD"
        if status == "PLAY" and default == "on" and not anywhere and not note:
            note = "off-switch never used"
        rows.append(dict(name=name, area=area_of(path), site=f"{path}:{num}", nsites=len(where), parse=parse,
                         default=default, rt=rt, cg=cg, launch=launch, scripts=len(scripts), jobs=njob, jv=jv,
                         status=status, note=note))
    rows.sort(key=lambda r: (r["area"], r["name"]))
    count = collections.Counter(r["status"] for r in rows)

    if a.tsv:
        with open(a.tsv, "w", encoding="utf-8") as f:
            keys = list(rows[0])
            f.write("\t".join(keys) + "\n")
            for r in rows:
                f.write("\t".join(str(r[k]) for k in keys) + "\n")

    out = []
    # The hand-written part above "## Inventory" is kept when the file is made again.
    if os.path.exists(a.out):
        kept = open(a.out, encoding="utf-8").read().split("\n## Inventory:")[0].rstrip()
        kept = "" if kept.startswith("## Inventory:") else kept
        if kept:
            out.append(kept + "\n")
    out.append(f"## Inventory: {a.ref} {sha} ({len(rows)} switches; generated by tools/switches.py "
               f"{time.strftime('%Y-%m-%d %H:%M')})")
    out.append(" ".join(f"{k} {count[k]}" for k in ("PLAY", "EXPERIMENT", "DIAG", "DEAD")) +
               f". Jobs: .runq/done/*.job of the last {a.days:g} days. RT = PLAY_GTA6_RT.cmd, cg = cgbase_env.txt, "
               "launch = other PLAY_*.cmd, scr = harness scripts/env files setting it, jobs = runq jobs (values).")
    out.append("Parse/default are heuristic (read the site before acting).\n")
    area = None
    tests = [r for r in rows if r["note"] == "unit tests only"]
    for r in rows:
        if r["note"] == "unit tests only":
            continue
        if r["area"] != area:
            area = r["area"]
            out.append(f"\n### {area}\n")
            out.append("| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |")
            out.append("|---|---|---|---|---|---|---|---|---|---|---|")
        site = r["site"].split("/src/")[-1] + (f" (+{r['nsites'] - 1})" if r["nsites"] > 1 else "")
        jobs_s = f"{r['jobs']} ({r['jv']})" if r["jobs"] else ""
        out.append(f"| {r['name'][8:]} | {r['status']} | {r['parse']} | {r['default']} | {r['rt']} | {r['cg']} | "
                   f"{r['launch']} | {r['scripts'] or ''} | {jobs_s} | {site} | {r['note']} |")
    if tests:
        out.append(f"\n### Read only in unit tests ({len(tests)}, DIAG; not switches of a run)\n")
        out.append(" ".join(f"{r['name'][8:]} ({r['site'].split('/src/')[-1]})" for r in tests))
    with open(a.out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(out) + "\n")
    print(f"{len(rows)} switches: " + " ".join(f"{k}={v}" for k, v in sorted(count.items())) + f" -> {a.out}")


if __name__ == "__main__":
    sys.exit(main())
