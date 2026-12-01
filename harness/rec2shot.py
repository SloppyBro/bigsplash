"""rec2shot: a CGBJ frame capture (VICTORY_RECORD) as a frame-shot folder, for the shot tools and dataflow's atlas.

  python harness/rec2shot.py <capture folder> <out folder> [--cuts L:C,...] [--each-list] [--width 512]
                             [--least 4096] [--loops 3] [--no-timing] [--no-flow] [--exe <victory.exe>]

The capture is the folder given as VICTORY_RECORD or one of its capture-<n> folders. Runs `victory replay` (cgbase
diag build) offline; never beside a game run. Writes, in <out>:
- listing.txt / flow.txt / timing.txt: `replay --listing`, `--flow --flow-draws`, `--timing detailed` as they print;
- for the shot tools (shot_diff, shot_trace):
  - events.txt: `seq, list, thread (0), stamp slot (-1 if none), text`, one line per command, a `LIST BEGINS` line
    per list (as the shot layer writes them). Text = the command as the listing gives it, `| pipeline <id> <name>`
    after commands that run shaders;
  - stamps.txt: `frequency` first, then `slot, ticks`: card time per command from `--timing detailed` with
    VICTORY_REPLAY_STAMPS (cgbase 2026-11-26 or later), the last loop, summed in frame order (ns);
  - snaps.txt + cut-<list>-<command>/ pictures: for each cut, the textures the frame's shaders wrote, as they are
    after that command (`--images --until`); `end` = after the whole frame. `texture` is `r<resource id>` of the
    capture (listing.txt names it), `line`/`stamp` the cut command's events line and slot;
- for dataflow's atlas reader (rec_load.py):
  - events.tsv: list, command, kind, pipeline_id, pipeline_name, indirect_buffer_id, indirect_offset, text;
  - timing.tsv: list, command, kind, pipeline, ms, name (= the replay's VICTORY_REPLAY_STAMPS file);
  - bindings.jsonl: one object per command that runs shaders: list, command, pipeline, name, root[{param, text,
    ...}], slots[{param, dword, plus, slot, res, kind, format, size, va}]. Slots reached through root constants
    (heap indices) carry param + dword (+ plus, the offset from that index); root views carry param; draw targets
    are kind RTV/DSV with param null; `va` is [lo, hi) bytes within the resource where the view says;
  - images/<list>_<command>_r<res>.png: the cut pictures again (end = the last list's last command).
Each cut is one replay (the capture loads each time): pick cuts with --cuts, or --each-list for every list's end.
docs/tools/shot.md "On cgbase".
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys

EXE = "%USERPROFILE%/gta/ext/vg6-cg/target/diag/victory.exe"
LIST = re.compile(r"^list (\d+) of submission (\d+)$")
CMD = re.compile(r"^(\d+) (.*)$")
PIPE = re.compile(r"^Pipeline (\d+) ?(.*)$")
FILE = re.compile(r"^(\d+)\.(\d+)_(.*)\.png$")
TEX = re.compile(r"^texture (\d+) (\d+)x(\d+)x(\d+) mips (\d+) f(\d+): (.*)$")
BUFFER = re.compile(r"^buffer (\d+) (\d+) bytes")
FLOW_CMD = re.compile(r"^(\d+):(\d+) (.*?)(?: pso (\d+) ?(.*))?$")
FLOW_ROOT = re.compile(r"^  (\d+): (.*)$")
FLOW_SLOT = re.compile(r"^    \[(\d+)\]\+(\d+) slot (\d+): (.*)$")
RES = re.compile(r"#(\d+)")
INDIRECT = re.compile(r"Indirect \{.*?args: (\d+), at: (\d+)")
KINDS = (("Draw", "draw"), ("Dispatch", "dispatch"), ("Indirect", "indirect"), ("Copy", "copy"), ("Clear", "clear"),
         ("Resolve", "resolve"), ("Barriers", "barrier"), ("Discard", "clear"))


def run(cmd, out, env=None):
    print("rec2shot: " + " ".join(cmd), flush=True)
    with open(out, "w", encoding="utf-8") as f:
        r = subprocess.run(cmd, stdout=f, stderr=subprocess.STDOUT, env=env)
    if r.returncode:
        sys.exit(f"rec2shot: exit {r.returncode}, see {out}")


def parse_listing(path):
    lists, textures, sizes, cur = [], {}, {}, None
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.rstrip("\n")
            m = LIST.match(line)
            if m:
                cur = {"place": int(m.group(1)), "submit": int(m.group(2)), "cmds": []}
                lists.append(cur)
                continue
            if cur is None:
                m = TEX.match(line)
                if m:
                    textures[int(m.group(1))] = line
                    continue
                m = BUFFER.match(line)
                if m:
                    sizes[int(m.group(1))] = int(m.group(2))
                continue
            m = CMD.match(line)
            if m:
                cur["cmds"].append((int(m.group(1)), m.group(2)))
    return lists, textures, sizes


def load_ms(path):
    ms = {}
    if not os.path.exists(path):
        return ms
    with open(path, encoding="utf-8") as f:
        f.readline()
        for line in f:
            p = line.rstrip("\n").split("\t")
            if len(p) >= 5:
                ms[(int(p[0]), int(p[1]))] = (float(p[4]), p[2], p[3], p[5] if len(p) > 5 else "")
    return ms


def slot_fields(text, sizes):
    """kind, res, format, size, va [lo, hi) of one slot or root-view text as flow prints it."""
    kind = text.split(" ", 1)[0].upper()
    m = RES.search(text)
    res = int(m.group(1)) if m else None
    fm = re.search(r"\bf(\d+)\b", text)
    fmt = int(fm.group(1)) if fm else None
    size, va = sizes.get(res), None
    nums = dict(re.findall(r"(first|count|stride) (\d+)", text))
    if "count" in nums:
        stride = int(nums.get("stride", 0)) or 4
        first = int(nums.get("first", 0))
        va = [first * stride, (first + int(nums["count"])) * stride]
    cm = re.search(r"\+(0x[0-9a-f]+)(?: size (0x[0-9a-f]+))?", text)
    if cm and va is None:
        lo = int(cm.group(1), 16)
        va = [lo, lo + int(cm.group(2), 16)] if cm.group(2) else [lo, size]
    return kind, res, fmt, size, va


def parse_flow(path, sizes):
    """{(list, command): {...}} from `replay --flow --flow-draws` output."""
    out, cur = {}, None
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.rstrip("\n")
            if LIST.match(line):
                cur = None
                continue
            m = FLOW_CMD.match(line)
            if m and not line.startswith(" "):
                cur = {"list": int(m.group(1)), "command": int(m.group(2)),
                       "pipeline": int(m.group(4)) if m.group(4) else None, "name": m.group(5) or "",
                       "root": [], "slots": []}
                out[(cur["list"], cur["command"])] = cur
                continue
            if cur is None:
                continue
            if line.startswith("  targets "):
                for t in line[len("  targets "):].split("; "):
                    if t.strip() and t.strip() != "never written":
                        kind, res, fmt, size, va = slot_fields(t, sizes)
                        cur["slots"].append({"param": None, "dword": None, "plus": None, "slot": None, "res": res,
                                             "kind": kind if kind in ("RTV", "DSV") else "RTV", "format": fmt,
                                             "size": size, "va": va, "text": t})
                continue
            m = FLOW_SLOT.match(line)
            if m:
                if cur["root"]:
                    kind, res, fmt, size, va = slot_fields(m.group(4), sizes)
                    cur["slots"].append({"param": cur["root"][-1]["param"], "dword": int(m.group(1)),
                                         "plus": int(m.group(2)), "slot": int(m.group(3)), "res": res, "kind": kind,
                                         "format": fmt, "size": size, "va": va, "text": m.group(4)})
                continue
            m = FLOW_ROOT.match(line)
            if m:
                text = m.group(2)
                entry = {"param": int(m.group(1)), "text": text}
                if text.split(" ", 1)[0] in ("cbv", "srv", "uav"):
                    kind, res, fmt, size, va = slot_fields(text, sizes)
                    cur["slots"].append({"param": entry["param"], "dword": None, "plus": None, "slot": None,
                                         "res": res, "kind": kind, "format": fmt, "size": size, "va": va,
                                         "text": text})
                ts = re.match(r"table heap (\d+) slot (\d+)", text)
                if ts:
                    entry.update(table_heap=int(ts.group(1)), table_slot=int(ts.group(2)))
                cur["root"].append(entry)
    return out


def kind_of(text):
    for prefix, kind in KINDS:
        if text.startswith(prefix):
            return kind
    return text.split(" ", 1)[0].split("{", 1)[0].lower()


def picture_stats(path):
    try:
        import cv2
    except ImportError:
        return "", ""
    im = cv2.imread(path)
    if im is None:
        return "", ""
    lit = (im.max(axis=2) > 8).mean() * 100
    b, g, r = im.reshape(-1, 3).mean(axis=0)
    return f"{lit:.1f}", f"{r:.0f},{g:.0f},{b:.0f}"


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("capture")
    ap.add_argument("out")
    ap.add_argument("--cuts", default="end", help="L:C[,L:C...] and/or end (default: end)")
    ap.add_argument("--each-list", action="store_true", help="a cut at the end of every list")
    ap.add_argument("--width", type=int, default=512)
    ap.add_argument("--least", type=int, default=4096)
    ap.add_argument("--loops", type=int, default=3)
    ap.add_argument("--no-timing", action="store_true")
    ap.add_argument("--no-flow", action="store_true")
    ap.add_argument("--flow-slots", type=int, default=40, help="heap slots looked at after each root constant (dataflow: 261)")
    ap.add_argument("--flow-wanted", help="only the slots the programs use: harness/lanes/dataflow_table_slots.tsv (cgbase 0edbdb3+)")
    ap.add_argument("--per-cut", action="store_true", help="one replay per cut (builds before cgbase 38cace1)")
    ap.add_argument("--exe", default=EXE)
    ap.add_argument("--replay-arg", action="append", default=[],
                    help="extra argument for every replay call, e.g. --replay-arg=--shaders --replay-arg=<dir> "
                         "(replay_gate: this commit's shaders, --skip-shader controls)")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    base = [a.exe, "replay", a.capture] + a.replay_arg

    listing = os.path.join(a.out, "listing.txt")
    if not os.path.exists(listing):
        run(base + ["--listing", "0..999999"], listing)
    lists, textures, sizes = parse_listing(listing)
    if not lists:
        sys.exit(f"rec2shot: no lists in {listing}")

    cmd_ms = os.path.join(a.out, "cmd_ms.tsv")
    if not a.no_timing and not os.path.exists(cmd_ms):
        env = dict(os.environ, VICTORY_REPLAY_STAMPS=cmd_ms)
        run(base + ["--timing", "detailed", "--loops", str(a.loops)], os.path.join(a.out, "timing.txt"), env)
        if not os.path.exists(cmd_ms):
            print("rec2shot: no cmd_ms.tsv (a cgbase build before VICTORY_REPLAY_STAMPS?): no stamps", flush=True)
    ms = load_ms(cmd_ms)
    if os.path.exists(cmd_ms):
        shutil.copyfile(cmd_ms, os.path.join(a.out, "timing.tsv"))

    flow = {}
    flow_txt = os.path.join(a.out, "flow.txt")
    if not a.no_flow:
        if not os.path.exists(flow_txt):
            extra = ["--flow-slots", str(a.flow_slots)] + (["--flow-wanted", a.flow_wanted] if a.flow_wanted else [])
            run(base + ["--flow", "0..999999", "--flow-draws"] + extra, flow_txt)
        flow = parse_flow(flow_txt, sizes)

    # events.txt + stamps.txt (shot tools), events.tsv + bindings.jsonl (dataflow)
    seq, t_ns, where = 0, 0.0, {}
    with open(os.path.join(a.out, "events.txt"), "w", encoding="utf-8") as ev, \
            open(os.path.join(a.out, "stamps.txt"), "w", encoding="utf-8") as st, \
            open(os.path.join(a.out, "events.tsv"), "w", encoding="utf-8") as et, \
            open(os.path.join(a.out, "bindings.jsonl"), "w", encoding="utf-8") as bj:
        st.write("frequency\t1000000000\n")
        et.write("list\tcommand\tkind\tpipeline_id\tpipeline_name\tindirect_buffer_id\tindirect_offset\ttext\n")
        for l in lists:
            seq += 1
            ev.write(f"{seq}\t{l['place']}\t0\t-1\tLIST BEGINS list {l['place']} of submission {l['submit']}\n")
            bound, bound_name = "", ""
            for n, text in l["cmds"]:
                seq += 1
                m = PIPE.match(text)
                if m:
                    bound, bound_name = m.group(1), m.group(2).strip()
                timed = ms.get((l["place"], n))
                slot = -1
                if timed:
                    t_ns += timed[0] * 1e6
                    slot = seq
                    st.write(f"{slot}\t{int(t_ns)}\n")
                kind = kind_of(text)
                runs = kind in ("draw", "dispatch", "indirect")
                tail = f" | pipeline {bound} {bound_name}".rstrip() if bound and runs else ""
                ev.write(f"{seq}\t{l['place']}\t0\t{slot}\t{text}{tail}\n")
                im = INDIRECT.search(text)
                et.write("\t".join(str(x) for x in (
                    l["place"], n, kind, bound if runs else "", bound_name if runs else "",
                    im.group(1) if im else "", im.group(2) if im else "", text.replace("\t", " "))) + "\n")
                b = flow.get((l["place"], n))
                if b is not None:
                    bj.write(json.dumps(b) + "\n")
                where[(l["place"], n)] = (seq, slot)

    # cuts
    cuts = [c for c in a.cuts.split(",") if c]
    if a.each_list:
        cuts += [f"{l['place']}:{l['cmds'][-1][0]}" for l in lists if l["cmds"]]
    last = next((f"{l['place']}_{l['cmds'][-1][0]}" for l in reversed(lists) if l["cmds"]), "end")
    os.makedirs(os.path.join(a.out, "images"), exist_ok=True)
    rows = []
    # All missing cuts in ONE replay (`--images <out> --cuts ...`, cgbase 38cace1+: one load of the capture);
    # --per-cut falls back to one replay per cut (older builds).
    todo = [c for c in cuts if not os.path.isdir(os.path.join(a.out, "cut-end" if c == "end" else "cut-" + c.replace(":", "-")))
            or not os.listdir(os.path.join(a.out, "cut-end" if c == "end" else "cut-" + c.replace(":", "-")))]
    if todo and not a.per_cut:
        run(base + ["--images", a.out, "--cuts", ",".join(todo), "--width", str(a.width), "--least", str(a.least)],
            os.path.join(a.out, "cuts_replay.txt"))
        todo = []
    for cut in cuts:
        name = "cut-end" if cut == "end" else "cut-" + cut.replace(":", "-")
        folder = os.path.join(a.out, name)
        if cut in todo:
            extra = [] if cut == "end" else ["--until", cut]
            run(base + ["--images", folder, "--width", str(a.width), "--least", str(a.least)] + extra,
                os.path.join(a.out, name + ".txt"))
        if cut == "end":
            line, stamp, tag = seq, -1, last
        else:
            L, C = (int(x) for x in cut.split(":"))
            line, stamp = where.get((L, C), (-1, -1))
            tag = f"{L}_{C}"
        for f in sorted(os.listdir(folder)):
            m = FILE.match(f)
            if not m:
                continue
            rid, sub = int(m.group(1)), int(m.group(2))
            t = TEX.match(textures.get(rid, ""))
            w, h, fmt = (t.group(2), t.group(3), t.group(6)) if t else ("", "", "")
            lit, mean = picture_stats(os.path.join(folder, f))
            n_of = sum(1 for r in rows if r[0] == f"r{rid}")
            rows.append([f"r{rid}", n_of, sub, f"{name}/{f}", m.group(3), 0,
                         w, h, fmt, "", cut, lit, mean, line, stamp])
            suffix = "" if sub == 0 else f"_s{sub}"
            shutil.copyfile(os.path.join(folder, f), os.path.join(a.out, "images", f"{tag}_r{rid}{suffix}.png"))
    with open(os.path.join(a.out, "snaps.txt"), "w", encoding="utf-8") as sn:
        sn.write("texture\tn\tslice\tfile\tpart\tframe\twidth\theight\tformat\tbefore\tafter\tnot_black_percent\t"
                 "mean_rgb\tline\tstamp\n")
        for r in rows:
            sn.write("\t".join(str(x) for x in r) + "\n")
    with open(os.path.join(a.out, "info.txt"), "w", encoding="utf-8") as f:
        f.write(f"capture\t{a.capture}\nlists\t{len(lists)}\ncommands\t{seq}\ntimed\t{len(ms)}\n"
                f"bound\t{len(flow)}\npictures\t{len(rows)}\ncuts\t{','.join(cuts)}\n")
    open(os.path.join(a.out, "done"), "w").close()
    print(f"rec2shot: {len(lists)} lists, {seq} lines, {len(ms)} timed, {len(flow)} bound, {len(rows)} pictures "
          f"in {a.out}")


if __name__ == "__main__":
    main()
