"""rec_ledger: the pass ledger of a candidate golden-frame replay against its baseline (replay_gate, TECH_PLAN step 2).

  python harness/rec_ledger.py <baseline dir> <candidate dir> [--waivers harness/ledger_waivers.txt]

Both dirs are rec2shot outputs (events.tsv, retranslate.txt, ...). For every title program the frame runs (pipeline
names in events.tsv; our layer's `victory:` pipelines are not title programs) it joins:
- its translation form: <dir>/census.tsv (VICTORY_SHADER_CENSUS lines with form=, from
  `VICTORY_SHADER_CENSUS=<dir>/census.tsv VICTORY_HOST_WAVE=32 victory translate <capture>/containers`) or
  <dir>/forms.tsv (hash, stage, wave64, form); else harness/test_out/forms_cgbase_w32.tsv for both sides;
- refusals: retranslate.txt lines `<stage> <hash>: <error>`, and <dir>/refused.txt (one hash per line) if present;
- left out: the names cgbase's pipeline/make.rs leaves out (CS_RaytracingResolve*, CS_ScreenProbes_ActivateRays*);
- dropped: <dir>/dropped.txt (hashes, e.g. from a run log's "dropped ... without a host pipeline" lines) if present;
- its pass group and stage: harness/lanes/dataflow_roles.tsv.
Guarded programs are those of stages 4-6 (shadows, lighting/GI/RT, hair/skin/SSS): the paths into the lighting buffer.
FAIL (exit 1) on: a program the baseline ran that the candidate does not (missing), a new refusal, or a new APPROXIMATE
or wave-wide form on a guarded program, each unless waived (a waiver line: a hash or name prefix, then why).
Prints at most 12 lines.
"""
import argparse
import csv
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
HEX = re.compile(r"\b([0-9a-f]{16})\b")
LEFT_OUT = ("CS_RaytracingResolve", "CS_ScreenProbes_ActivateRays")
GUARDED = {"4", "5", "6"}


def roles():
    out = {}
    path = os.path.join(HERE, "lanes", "dataflow_roles.tsv")
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            for r in csv.DictReader(f, delimiter="\t"):
                out[r["hash"]] = r
    return out


def ran(d):
    """Title program hashes of the pipelines the frame runs (events.tsv pipeline_name)."""
    out = set()
    path = os.path.join(d, "events.tsv")
    if not os.path.exists(path):
        sys.exit(f"rec_ledger: no events.tsv in {d}")
    with open(path, encoding="utf-8", newline="") as f:
        for r in csv.DictReader(f, delimiter="\t"):
            name = r.get("pipeline_name") or ""
            if name and not name.startswith("victory:"):
                out.update(HEX.findall(name))
    return out


def forms(d):
    path = os.path.join(d, "census.tsv")
    if os.path.exists(path):
        out = {}
        with open(path, encoding="utf-8") as f:
            for line in f:
                m = re.search(r"#([0-9a-f]{16}).*\tform=([^\t\n]*)", line)
                if m:
                    out[m.group(1)] = m.group(2)
        return out, "census.tsv"
    for path, label in ((os.path.join(d, "forms.tsv"), "forms.tsv"),
                        (os.path.join(HERE, "test_out", "forms_cgbase_w32.tsv"), "test_out/forms_cgbase_w32.tsv (shared)")):
        if os.path.exists(path):
            out = {}
            with open(path, encoding="utf-8") as f:
                for line in f:
                    c = line.rstrip("\n").split("\t")
                    if len(c) >= 4:
                        out[c[0]] = c[3]
            return out, label
    return {}, "none"


def hashes_in(path, rx=None):
    out = {}
    if os.path.exists(path):
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                if rx and not re.search(rx, line):
                    continue
                for h in HEX.findall(line):
                    out[h] = line.strip()[:120]
    return out


def refused(d):
    out = hashes_in(os.path.join(d, "retranslate.txt"), r"^\w+ [0-9a-f]{16}: ")
    out.update(hashes_in(os.path.join(d, "refused.txt")))
    return out


def waivers(path):
    out = []
    if path and os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if line and not line.startswith("#"):
                    out.append(line.split(None, 1)[0])
    return out


def approx(form):
    return "APPROXIMATE" in form or "wave-wide" in form


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("baseline")
    ap.add_argument("candidate")
    ap.add_argument("--waivers", default=os.path.join(HERE, "ledger_waivers.txt"))
    a = ap.parse_args()
    R = roles()
    wv = waivers(a.waivers)

    def name(h):
        return R.get(h, {}).get("name", "?")

    def waived(h):
        n = name(h)
        return any(h.startswith(w) or n.startswith(w) for w in wv)

    def guarded(h):
        return R.get(h, {}).get("stage") in GUARDED

    rb, rc = ran(a.baseline), ran(a.candidate)
    fb, lb = forms(a.baseline)
    fc, lc = forms(a.candidate)
    xb, xc = refused(a.baseline), refused(a.candidate)
    db = hashes_in(os.path.join(a.baseline, "dropped.txt"))
    dc = hashes_in(os.path.join(a.candidate, "dropped.txt"))
    fails, notes = [], []
    for h in sorted(rb - rc):
        (notes if waived(h) else fails).append(f"missing: {h} {name(h)} (the baseline ran it)")
    for h in sorted(set(xc) - set(xb)):
        (notes if waived(h) else fails).append(f"new refusal: {h} {name(h)}: {xc[h][-60:]}")
    for h in sorted(set(dc) - set(db)):
        (notes if waived(h) else fails).append(f"new drop: {h} {name(h)}")
    for h in sorted(rc):
        before, after = fb.get(h, ""), fc.get(h, "")
        if after != before and approx(after) and not approx(before):
            line = f"new {after} form: {h} {name(h)} (was {before or '?'})"
            (fails if guarded(h) and not waived(h) else notes).append(line)
        elif after != before and before and after:
            notes.append(f"form: {h} {name(h)}: {before} -> {after}")
    for h in sorted(set(xb) - set(xc)):
        notes.append(f"now translates: {h} {name(h)}")
    left = sorted(h for h in rc if name(h).startswith(LEFT_OUT))
    progs = sorted(rc)
    n_approx = sum(1 for h in progs if approx(fc.get(h, "")))
    n_guard = sum(1 for h in progs if approx(fc.get(h, "")) and guarded(h))
    verdict = "FAIL" if fails else "PASS"
    print(f"LEDGER {verdict}: {len(progs)} title programs ran (baseline {len(rb)}); approximate/wide {n_approx} "
          f"({n_guard} guarded); refused {len(xc)}; left-out names in frame {len(left)}; forms from {lc}")
    lines = fails + notes
    for line in lines[:11]:
        print("  " + line)
    if len(lines) > 11:
        print(f"  ... {len(lines) - 11} more ({len(fails)} fail, {len(notes)} note)")
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
