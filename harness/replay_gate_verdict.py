"""replay_gate_verdict.py: the verdict half of replay_gate.sh (T3, TECH_PLAN 5.3).

  replay_gate_verdict.py aa <run> <run2> ...            frame ms of each replay (timing.tsv sums): `aa_ms` line
  replay_gate_verdict.py verdict <golden> <run name> <ref> <sha> <mode> <frame>...

Per frame, the candidate run runs/<run name> against the baseline run runs/<baseline.txt sha[:9]>:
- notes: the capture's notes.txt lines (what the recorder left out), printed, never blocking;
- refusals: programs --retranslate could not translate (16-hex hashes on its "not translate"/"refus" lines) that
  the baseline translated -> FAIL;
- pictures: look's rec_diff.py (rec_diff.json) baseline vs candidate under aa/mask.json -> CHANGED, with the first
  divergent cut, its textures (also ones written by one build only), and the pipelines that write them in that cut's
  window (bindings.jsonl: UAV/RTV/DSV slots);
- contracts (look's rule): rec_contracts.py on BOTH runs; FAIL only for a NEW fail (candidate fails, baseline passes);
  both fail = KNOWN; NOT CHECKED printed. `rec_contracts.py --selftest` must pass, else the contracts are BLIND (FAIL);
- C10: lines of --check-written / --upcopies the baseline does not have (numbers masked) -> FAIL;
- debug layer: D3D12 ERROR/CORRUPTION messages (numbers masked) the baseline does not have -> FAIL; shared = KNOWN;
- ledger: harness/rec_ledger.py <baseline> <candidate> when it exists (dataflow); exit 1 -> FAIL;
- timing: rec_diff.json's frame_ms_b above the A/A maximum plus the A/A spread (aa/aa_ms.txt) -> FAIL.
  NOT JUDGED when the replay is over the card's budget by more than 2 % or with an A/A spread of 2 % or
  more, or (within budget) when the A/A spread is over 8 %.
First line: "PASS|CHANGED|FAIL <ref> <time> <sha> baseline=<sha9> chain=<prev of baseline> frames=<list>".
Exit 0 PASS, 2 CHANGED, 1 FAIL. mode --control: the run skipped control.txt's pipeline; "CONTROL OK" (exit 0) when the
verdict is not PASS and names that pipeline, else "BLIND" (exit 1).
"""
import json
import os
import re
import subprocess
import sys
import time

H = os.path.dirname(os.path.abspath(__file__))
HEX = re.compile(r"\b[0-9a-f]{16}\b")
DBG = re.compile(r"D3D12 (ERROR|CORRUPTION)", re.I)


def read(p):
    try:
        return open(p, encoding="utf-8", errors="replace").read()
    except OSError:
        return ""


def frame_ms(run):
    tot, seen = 0.0, False
    for i, line in enumerate(read(os.path.join(run, "timing.tsv")).splitlines()):
        f = line.split("\t")
        if i == 0 or len(f) < 5:
            continue
        try:
            tot += float(f[4])
            seen = True
        except ValueError:
            pass
    return tot if seen else None


def refusals(run):
    return {h for line in read(os.path.join(run, "retranslate.txt")).splitlines()
            if re.search(r"not translate|refus", line, re.I) for h in HEX.findall(line)}


def norm(line):
    return re.sub(r"0x[0-9a-fA-F]+|\d+(\.\d+)?", "#", line.strip())


def norm_lines(text):
    return {norm(l) for l in text.splitlines() if l.strip()}


def debug_msgs(run):
    out = set()
    for f in os.listdir(run) if os.path.isdir(run) else []:
        if f.endswith((".txt", ".log")):
            out |= {norm(l)[:200] for l in read(os.path.join(run, f)).splitlines() if DBG.search(l)}
    return out


def cut_key(c):
    """`L:C` (also `L-C`, `L_C`, `cut-L-C`) or `end` -> a key in frame order."""
    if "end" in c:
        return (1 << 30, 0)
    n = [int(x) for x in re.findall(r"\d+", c)]
    return (n[0], n[1]) if len(n) >= 2 else ((n[0], 0) if n else (-1, -1))


def writers(run, cuts, cut, rids):
    """Pipeline names whose commands write one of `rids` (UAV/RTV/DSV) between the previous cut and `cut`."""
    ks = sorted(cut_key(c) for c in cuts)
    hi = cut_key(cut)
    lo = max((k for k in ks if k < hi), default=(-1, -1))
    out = set()
    for line in read(os.path.join(run, "bindings.jsonl")).splitlines():
        try:
            b = json.loads(line)
        except ValueError:
            continue
        k = (int(b.get("list", -1)), int(b.get("command", -1)))
        if not (lo < k <= hi):
            continue
        for s in b.get("slots", []):
            if str(s.get("res")) in rids and str(s.get("kind", "")).upper() in ("UAV", "RTV", "DSV"):
                out.add(b.get("name") or str(b.get("pipeline")))
    return sorted(out)


def contracts(run, capture):
    r = subprocess.run([sys.executable, os.path.join(H, "rec_contracts.py"), run, "--capture", capture],
                       capture_output=True, text=True)
    out = {}
    for l in r.stdout.splitlines():
        m = re.match(r"^(C\d+) (PASS|FAIL|NOT CHECKED): ?(.*)$", l)
        if m:
            out[m.group(1)] = (m.group(2), m.group(3))
    return out


def recording_check(gold, f, run, sha):
    """`--retranslate` (b7e8c8e+) ends with "against the recording: N the same, M differ, K not compared". On the
    recording's own commit (golden.txt) M must be 0, else the replay translates with other settings than the run did."""
    m = re.search(r"against the recording: (\d+) the same, (\d+) differ, (\d+) not compared",
                  read(os.path.join(run, "retranslate.txt")))
    rec = re.search(r"\b([0-9a-f]{7,40})\b", read(os.path.join(gold, f, "golden.txt")))
    if not m:
        return "  retranslate: no 'against the recording' line (a build before b7e8c8e?)", "retranslate unchecked"
    same, differ, nc = (int(x) for x in m.groups())
    line = f"  retranslate vs the recording's DXIL: {same} the same, {differ} differ, {nc} not compared"
    tr = (read(os.path.join(run, "translator_as_recording.txt")).split() or ["no"])[0]
    if tr == "no" and rec and sha.startswith(rec.group(1)[:7]):
        tr = "yes"
    if tr == "yes" and differ:
        return line + f" -> FAIL: translator and settings code are the recording's ({rec.group(1)[:9] if rec else '?'}), so nothing may differ (settings mismatch)", "settings mismatch"
    if tr == "yes":
        line += " (translator and settings code as the recording's: must be 0, is 0)"
    elif tr == "settings" and differ:
        return line + " -> CHANGED: same translator, but the host settings code (victory-gpu host.rs / descriptor/host.rs) changed since the recording", "CHANGED"
    return line + (f" (recording {rec.group(1)[:9]})" if rec else " (no golden.txt: recording commit unknown)"), None


def frame_verdict(gold, f, run_name, sha=""):
    lines, fails, changed = [], [], False
    base9 = read(os.path.join(gold, f, "baseline.txt")).split()[0][:9] if read(os.path.join(gold, f, "baseline.txt")).strip() else ""
    A, B = os.path.join(gold, f, "runs", base9), os.path.join(gold, f, "runs", run_name)
    cap = os.path.join(gold, f, "capture-1")
    if not base9 or not os.path.isdir(A):
        return [f"{f}: no baseline run (replay_gate.sh run <base> --save)"], ["no baseline"], False, []
    # replay_gate.sh same_translations (lab 11-28): every DXIL the candidate made for this frame is the baseline's.
    same = read(os.path.join(B, "same_translations.txt")).split()
    if same:
        return [f"{f}: PASS", f"  SAME (no translation change), not replayed: all {same[1] if len(same) > 1 else '?'} "
                f"programs byte-identical to the baseline {same[0]}'s"], [], False, []
    for n in read(os.path.join(cap, "notes.txt")).splitlines()[:8]:
        lines.append(f"  notes: {n[:160]}")
    # A replay that lost the device (DXGI_ERROR_DEVICE_HUNG/REMOVED/RESET) judged nothing: FAIL, named.
    lost = [n for n in os.listdir(B) if n.endswith((".txt", ".log")) and
            re.search(r"887A000[5-7]|device (was )?(removed|hung|lost)", read(os.path.join(B, n)), re.I)] if os.path.isdir(B) else []
    if lost:
        fails.append("device lost")
        lines.append(f"  replay: DEVICE LOST in {', '.join(sorted(lost)[:4])} (nothing after it was judged)")
    rline, rfail = recording_check(gold, f, B, sha)
    lines.append(rline)
    if rfail == "CHANGED":
        changed = True
    elif rfail:
        fails.append(rfail)
    new_ref = sorted(refusals(B) - refusals(A))
    if new_ref:
        fails.append(f"{len(new_ref)} new refusals")
        lines.append(f"  refusals: NEW {', '.join(new_ref[:8])}")
    mask = os.path.join(gold, f, "aa", "mask.json")
    cmd = [sys.executable, os.path.join(H, "rec_diff.py"), A, B, "--out", os.path.join(B, "diff")]
    if os.path.exists(mask):
        cmd += ["--mask", mask]
    # Earlier gates' A/A noise too (lab 2026-11-28): the RG_NOISE_RUNS (8) latest other gate runs of this frame
    # with a rec_diff.json; rec_diff skips what their own masks called noisy (one mask of 3 replays misses some).
    rd = os.path.join(gold, f, "runs")
    prev = [os.path.join(rd, n) for n in os.listdir(rd) if "." not in n and n != run_name
            and os.path.exists(os.path.join(rd, n, "diff", "rec_diff.json"))]
    prev.sort(key=lambda p: os.path.getmtime(os.path.join(p, "diff", "rec_diff.json")))
    keep = int(os.environ.get("RG_NOISE_RUNS", "8"))
    if prev and keep > 0:
        cmd += ["--noisy-from"] + prev[-keep:]
    else:
        lines.append("  pictures: no A/A mask (re-save the baseline)")
    subprocess.run(cmd, capture_output=True, text=True)
    named, ms_b = [], None
    try:
        d = json.load(open(os.path.join(B, "diff", "rec_diff.json"), encoding="utf-8"))
    except (OSError, ValueError):
        d = None
        fails.append("rec_diff gave no result")
        lines.append("  pictures: rec_diff gave no result")
    if d:
        ms_b = d.get("frame_ms_b")
        if d.get("verdict") == "CHANGED":
            changed = True
            cut = d.get("first_cut")
            at = [c for c in d.get("changed", []) if c.get("cut") == cut] + \
                 [c for c in d.get("one_side", []) if c.get("cut") == cut]
            rids = {str(c.get("rid")) for c in at}
            cuts = [c for c in (read(os.path.join(B, "cuts_used.txt")) or read(os.path.join(gold, f, "cuts.txt"))).split()[0].split(",") if c] + ["end"]
            named = writers(B, cuts, cut, rids)
            lines.append(f"  pictures: CHANGED from cut {cut}: " + "; ".join(
                f"#{c.get('rid')} '{c.get('name')}' {c.get('side') or ', '.join((c.get('why') or [])[:2])}" for c in at[:6])[:400])
            lines.append(f"    written there by: {', '.join(named[:12]) or '? (no bindings)'}")
            lines.append(f"    {len(d.get('changed', []))} textures changed, {len(d.get('one_side', []))} on one side, "
                         f"{len(d.get('noisy', []))} noisy skipped (mask {d.get('mask_states')} states), "
                         f"{len(d.get('noisy_earlier', []))} noisy in earlier gates")
        else:
            lines.append(f"  pictures: same as the baseline ({d.get('compared')} textures at {d.get('cuts')} cuts, "
                         f"{len(d.get('noisy', []))} noisy skipped, {len(d.get('noisy_earlier', []))} noisy in earlier gates)")
    ca, cb = contracts(A, cap), contracts(B, cap)
    for c in sorted(set(ca) | set(cb)):
        a, b = ca.get(c, ("NOT CHECKED", ""))[0], cb.get(c, ("NOT CHECKED", ""))
        if b[0] == "FAIL" and a == "PASS":
            fails.append(f"{c} new FAIL")
            lines.append(f"  {c}: NEW FAIL: {b[1][:200]}")
        elif b[0] == "FAIL":
            lines.append(f"  {c}: KNOWN (fails in the baseline too): {b[1][:160]}")
        else:
            lines.append(f"  {c}: {b[0]}" + (f": {b[1][:160]}" if b[0] == "NOT CHECKED" else ""))
    for name in ("check_written", "upcopies"):
        new = norm_lines(read(os.path.join(B, name + ".txt"))) - norm_lines(read(os.path.join(A, name + ".txt")))
        if new:
            fails.append(f"C10 {name}")
            lines.append(f"  C10 {name}: NEW " + " | ".join(sorted(new)[:4])[:300])
        else:
            lines.append(f"  C10 {name}: as the baseline")
    da, db = debug_msgs(A), debug_msgs(B)
    if db - da:
        fails.append("debug layer")
        lines.append(f"  debug layer: NEW {len(db - da)}: " + " | ".join(sorted(db - da)[:3])[:300])
    else:
        lines.append(f"  debug layer: {len(db)} message kinds, all KNOWN" if db else "  debug layer: no errors")
    ledger = os.path.join(H, "rec_ledger.py")
    if os.path.exists(ledger):
        r = subprocess.run([sys.executable, ledger, A, B], capture_output=True, text=True)
        lines += ["  ledger: " + l for l in r.stdout.splitlines()[:12]]
        if r.returncode == 1:
            fails.append("ledger")
    else:
        lines.append("  ledger: not yet (dataflow's rec_ledger.py)")
    tb = ms_b if ms_b is not None else frame_ms(B)
    aa = re.search(r"aa_ms min ([\d.]+) max ([\d.]+)", read(os.path.join(gold, f, "aa", "aa_ms.txt")))
    over = re.search(r"(\d+) MB of the card's memory used, budget (\d+) MB; (\d+) MB of the PC's: over the budget",
                     read(os.path.join(B, "timing.txt")))
    spread = (float(aa.group(2)) - float(aa.group(1))) / float(aa.group(1)) if aa else None
    # This gate's own baseline replay (replay_gate.sh base_timing, lab 11-28): the A/A window is moved by its
    # distance from the A/A mean, so card/driver drift and a rebuilt tool move both sides alike.
    shift, base_now = 0.0, frame_ms(B + ".basenow")
    aa_vals = re.search(r"aa_ms min [\d.]+ max [\d.]+ runs \d+: ([\d. ]+)", read(os.path.join(gold, f, "aa", "aa_ms.txt")))
    if base_now is not None and aa_vals:
        vals = [float(x) for x in aa_vals.group(1).split()]
        shift = base_now - sum(vals) / len(vals)
    excess = (int(over.group(1)) - int(over.group(2))) if over else 0
    # Lead's rule (2026-11-26 18:50): a replay over the card's budget is judged only when it is within 2 % of the
    # budget AND the frame's A/A spread is under 2 %; otherwise the system pages to PC memory enough to blur the times.
    near = over and excess <= 0.02 * int(over.group(2)) and spread is not None and spread < 0.02
    note = (f", over the budget by {excess} MB ({100.0 * excess / int(over.group(2)):.1f} %), A/A spread "
            + (f"{100.0 * spread:.1f} %" if spread is not None else "unknown")) if over else ""
    if tb is not None and over and not near:
        # The replay did not fit the card: the system pages memory to the PC's and the times are not the card's
        # (port). Timing is reported, not judged.
        lines.append(f"  timing: {tb:.2f} ms, NOT JUDGED: memory-bound replay ({over.group(1)} MB used of a "
                     f"{over.group(2)} MB budget, {over.group(3)} MB in PC memory{note}; judged only within 2 % "
                     f"of the budget with an A/A spread under 2 %)")
    elif tb is not None and aa and spread > 0.08:
        # The frame itself is noisy (A/A spread over 8 % of its time: streaming, e.g. gs_water): judged on pictures.
        lines.append(f"  timing: {tb:.2f} ms, NOT JUDGED: noisy frame (A/A {aa.group(1)}-{aa.group(2)} ms)")
    elif tb is not None and aa:
        lo, hi = float(aa.group(1)) + shift, float(aa.group(2)) + shift
        worse = tb > hi + (hi - lo)
        moved = (f", moved {shift:+.2f} to this gate's baseline replay {base_now:.2f}" if base_now is not None and shift else "")
        lines.append(f"  timing: {tb:.2f} ms (A/A {lo:.2f}-{hi:.2f}{moved}{note})" + (" WORSE" if worse else ""))
        if worse:
            fails.append("timing")
    else:
        lines.append(f"  timing: {tb} ms (no A/A spread)")
    head = f"{f}: {'FAIL' if fails else 'CHANGED' if changed else 'PASS'}" + (f" ({'; '.join(fails)})" if fails else "")
    return [head] + lines, fails, changed, named


def main():
    if sys.argv[1] == "aa":
        ms = [m for m in (frame_ms(r) for r in sys.argv[2:]) if m is not None]
        print(f"aa_ms min {min(ms):.3f} max {max(ms):.3f} runs {len(ms)}: " + " ".join(f"{m:.3f}" for m in ms) if ms else "aa_ms none")
        return
    gold, run_name, ref, sha, mode = sys.argv[2:7]
    frames = sys.argv[7:]
    st = subprocess.run([sys.executable, os.path.join(H, "rec_contracts.py"), "--selftest"], capture_output=True, text=True)
    out, any_fail, any_change, all_named = [], st.returncode != 0, False, set()
    out.append("  contracts selftest: " + ((st.stdout.strip().splitlines() or ["?"])[-1]) +
               (" -> contracts BLIND" if st.returncode else ""))
    for f in frames:
        lines, fails, changed, named = frame_verdict(gold, f, run_name, sha)
        out += lines
        any_fail |= bool(fails)
        any_change |= changed
        all_named |= set(named)
    v = "FAIL" if any_fail else "CHANGED" if any_change else "PASS"
    base = sorted({read(os.path.join(gold, f, "baseline.txt")).split()[0][:9] for f in frames
                   if read(os.path.join(gold, f, "baseline.txt")).strip()})
    chain = sorted({(read(os.path.join(gold, f, "baseline.txt")).split() + ["?", "?"])[1][:9] for f in frames
                    if read(os.path.join(gold, f, "baseline.txt")).strip()})
    print(f"{v} {ref} {time.strftime('%Y-%m-%dT%H:%M:%S')} {sha} baseline={','.join(base)} chain={','.join(chain)} "
          f"frames={','.join(frames)}")
    hit = False
    if mode == "--control":
        skipped = {read(os.path.join(gold, f, "control.txt")).split("\n")[0].strip() for f in frames}
        hit = v != "PASS" and any(s and any(s in n for n in all_named) for s in skipped)
        print(("CONTROL OK: skipping " if hit else "BLIND: skipping ") + ", ".join(skipped) +
              (" was caught and named" if hit else " was not caught (or not named): T3 verdicts count as not run"))
    print("\n".join(out))
    if mode == "--control":
        sys.exit(0 if hit else 1)
    sys.exit(1 if any_fail else 2 if any_change else 0)


if __name__ == "__main__":
    main()
