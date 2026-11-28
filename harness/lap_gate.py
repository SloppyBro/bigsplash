"""lap_gate.py <gate dir> <baseline dir>: PASS/FAIL of one `lap.sh gate` run against the baseline.

Runs on the laptop (python3 -I, stdlib only); lap.sh copies it to ~/sandbox/dl. Inputs in the gate dir:
validate.txt (`translate --validate --list`), regress.txt / regress.save (`wave_interp regress`), df/dataflow.tsv,
times.txt, ref.txt. FAIL: a shader that validated in the baseline does not now; a capsule's regress verdicts got
worse (fewer ok, more DIFF/FAILED, a new load error, or wave_interp's own --baseline check). Dataflow changes are
reported (CHANGED), not failed: they follow translator changes.
"""
import hashlib
import os
import re
import sys

LINE = re.compile(r" #([0-9a-f]{16}) ~([0-9a-f]+)(?: \w+)?  (.*)$")
EMITTED = re.compile(r" #([0-9a-f]{16}) ~[0-9a-f]+(?: \w+)?  emitted ([0-9a-f]+)$")
DUMPED = re.compile(r"__([0-9a-f]{16})__")
ROW = re.compile(r"^(\S+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s")


def read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return None


def shaders(text):
    """hash -> status (validated, or the failure), duplicates and "emitted" lines skipped."""
    out = {}
    for line in (text or "").splitlines():
        m = LINE.search(line)
        if m and m.group(3) != "duplicate" and not m.group(3).startswith("emitted "):
            out[m.group(1)] = m.group(3)
    return out


def emitted(d):
    """hash -> hash of OUR emitted code (not the title's `~` code hash): the tree's own `emitted <hash>` list
    lines, else sha256 of the VICTORY_EMIT_DUMP files in <d>/emit. None if neither exists (gate blind)."""
    out = {}
    for line in (read(os.path.join(d, "validate.txt")) or "").splitlines():
        m = EMITTED.search(line)
        if m:
            out[m.group(1)] = m.group(2)
    if out:
        return out
    e = os.path.join(d, "emit")
    if os.path.isdir(e):
        for f in os.listdir(e):
            m = DUMPED.search(f)
            if m:
                with open(os.path.join(e, f), "rb") as fh:
                    out[m.group(1)] = hashlib.sha256(fh.read()).hexdigest()[:16]
        return out
    return None


def regress(text):
    """(rows: capsule name -> (disp, ok, diff, no_after, failed), error lines, worse lines, rc)."""
    rows, errors, worse, rc = {}, set(), [], None
    for line in (text or "").splitlines():
        m = ROW.match(line)
        if m:
            rows[os.path.basename(m.group(1))] = tuple(int(m.group(i)) for i in range(2, 7))
        elif "error:" in line:
            errors.add(re.sub(r"^.*?error:", "error:", line).strip())
        elif "worse" in line.lower():
            worse.append(line.strip())
        elif line.startswith("rc="):
            rc = int(line[3:])
    return rows, errors, worse, rc


def main():
    gate, base = sys.argv[1], sys.argv[2]
    ref = (read(os.path.join(gate, "ref.txt")) or "?").strip()
    bref = (read(os.path.join(base, "ref.txt")) or "none").strip()
    times = " ".join((read(os.path.join(gate, "times.txt")) or "").split())
    fail, lines = [], []

    now, was = shaders(read(os.path.join(gate, "validate.txt"))), shaders(read(os.path.join(base, "validate.txt")))
    ok_now = {h for h, s in now.items() if s == "validated"}
    ok_was = {h for h, s in was.items() if s == "validated"}
    lost, gained = sorted(ok_was - ok_now), sorted(ok_now - ok_was)
    if not now:
        fail.append("validate produced no shader lines")
    em_now, em_was = emitted(gate), emitted(base)
    if em_now is None:
        tc = "translations NOT MEASURED"
        fail.append("BLIND: no emitted-code hashes (neither `emitted` list lines nor VICTORY_EMIT_DUMP files)")
    elif em_was is None:
        tc = f"{len(em_now)} emitted hashes (baseline has none: re-save it)"
    else:
        diff = sorted(h for h in em_now if h in em_was and em_now[h] != em_was[h])
        tc = f"{len(diff)} translations changed (emitted code, of {len(em_now)})"
    lines.append(f"validate  {len(ok_now)} validated of {len(now)} (baseline {len(ok_was)} of {len(was)}): "
                 f"{len(lost)} lost, {len(gained)} gained, {tc}")
    if em_now is not None and em_was is not None:
        changed_list = sorted(h for h in em_now if h in em_was and em_now[h] != em_was[h])
        for h in changed_list[:8]:
            lines.append(f"  changed {h}: {now.get(h, '?')[:80]}")
    for h in lost[:10]:
        lines.append(f"  LOST {h}: {now.get(h, 'missing')[:150]}")
    if lost:
        fail.append(f"{len(lost)} shaders no longer validate")
    for h in gained[:5]:
        lines.append(f"  gained {h}")

    same_wi = (read(os.path.join(gate, "wave_interp.sha")) or "a").strip() == (read(os.path.join(base, "wave_interp.sha")) or "b").strip()
    rows, errors, worse, rc = regress(read(os.path.join(gate, "regress.txt")))
    brows, berrors, _, _ = regress(read(os.path.join(base, "regress.txt")))
    if read(os.path.join(gate, "regress.txt")) is None:
        lines.append("regress   not run (no golden capsules or no wave_interp in this ref)")
    else:
        for cap, (disp, ok, diff, noafter, failed) in sorted(rows.items()):
            b = brows.get(cap)
            note = ""
            if b and not same_wi:
                note = f" (baseline ok {b[1]} DIFF {b[2]} FAILED {b[4]}, other wave_interp build: not compared)"
            elif b:
                note = f" (baseline ok {b[1]} DIFF {b[2]} FAILED {b[4]})"
                if ok < b[1] or diff > b[2] or failed > b[4]:
                    fail.append(f"regress worse on {cap}")
            lines.append(f"regress   {cap}: {disp} dispatches, ok {ok}, DIFF {diff}, no-after {noafter}, "
                         f"FAILED {failed}{note}")
        for e in sorted(errors):
            new = e not in berrors and same_wi
            lines.append(f"regress   {'NEW ' if new else ''}{e[:160]}" + ("" if new else " (as in the baseline)"))
            if new:
                fail.append("new regress error")
        for e in sorted(berrors - errors):
            lines.append(f"regress   fixed: {e[:160]}")
        if worse:
            fail.append("wave_interp --baseline: verdicts worse")
            lines.extend(f"  {w[:160]}" for w in worse[:10])

    tsv = os.path.join(gate, "df", "dataflow.tsv")
    btsv = os.path.join(base, "dataflow.sorted.tsv")
    if not os.path.exists(tsv):
        lines.append("dataflow  not run (no `victory dataflow` in this ref)")
    elif os.path.exists(btsv):
        with open(tsv, encoding="utf-8", errors="replace") as f:
            cur = sorted(f.read().splitlines())
        with open(btsv, encoding="utf-8", errors="replace") as f:
            old = sorted(f.read().splitlines())
        if cur == old:
            lines.append(f"dataflow  same as the baseline ({len(cur) - 1} accesses)")
        else:
            a, b = set(cur), set(old)
            lines.append(f"dataflow  CHANGED: {len(a - b)} accesses new, {len(b - a)} gone (of {len(cur) - 1})")
    else:
        lines.append("dataflow  no baseline")

    # The control: the same corpus at host wave 64 must change translations, or the gate cannot see changes.
    ctl = os.path.join(gate, "control")
    if os.path.exists(os.path.join(ctl, "validate.txt")) and em_now is not None:
        em_ctl = emitted(ctl) or {}
        n = sum(1 for h in em_now if h in em_ctl and em_ctl[h] != em_now[h])
        lines.append(f"control   host wave 64 changes {n} translations of {len(em_ctl)} (the gate runs at 32 and sees changes)"
                     if n else "control   host wave 64 changes NOTHING")
        if not n:
            fail.append("BLIND: the wave-64 control changed no translation")
    env_now = (read(os.path.join(gate, "env.txt")) or "").split()
    env_was = (read(os.path.join(base, "env.txt")) or "").split()
    sw = [e for e in env_now if not e.startswith(("VICTORY_DXIL=", "VICTORY_DATAFLOW="))]
    lines.append("switches  " + (" ".join(sw) or "-") + ("" if env_now == env_was else
                 f"   (baseline: {' '.join(e for e in env_was if not e.startswith(('VICTORY_DXIL=', 'VICTORY_DATAFLOW='))) or '-'})"))
    # The Windows builds compile (play = default features, and diagnostics), as `cargo check` for windows-gnu.
    wc = (read(os.path.join(gate, "wincheck.txt")) or "").splitlines()
    for line in wc:
        lines.append("windows   " + line[:220])
        if " FAIL " in line + " ":
            fail.append(f"the Windows {line.split()[0]} build does not compile")
    if not wc:
        lines.append("windows   not checked (no wincheck.txt)")
    tools = (read(os.path.join(gate, "tools.txt")) or "").strip()
    if tools:
        lines.append(tools)
    verdict = "FAIL" if fail else "PASS"
    print(f"GATE {ref}: {verdict}   (baseline {bref}; {times})")
    for line in lines:
        print("  " + line)
    if fail:
        print("  FAIL: " + "; ".join(fail))
    sys.exit(1 if fail else 0)


if __name__ == "__main__":
    main()
