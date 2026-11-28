"""rec_load: a CGBJ replay capture (port's rec2shot output) as atlas commands.

atlas_build.py calls load(folder, idx) when <folder>/events.tsv exists, instead of reading a frame shot. Inputs
(rec2shot.py, columns fixed 2026-11-26):
- events.tsv: list, command, kind, pipeline_id, pipeline_name, indirect_buffer_id, indirect_offset, text
- timing.tsv: list, command, kind, pipeline, ms, name (card time per timed command; optional)
- bindings.jsonl: {"list", "command", "pipeline", "root": [...], "slots": [{"slot", "res", "kind", "format", "size",
  "va", "param", "dword", "plus"}]} per command (from `replay --flow --flow-draws`; `[dword]+plus slot S` in flow)
- listing.txt: `texture <id> <w>x<h>x<d> mips <m> f<fmt>: <name>` and `buffer <id> <bytes> bytes, ...` lines
- images/<list>_<command>_r<res>.png: pictures after that command (`end` for after the frame)
Resources are the capture's ids (`r<id>`); buffer ranges are offsets inside the resource.
With "dword" (the host user-data constant holding a title table's offset) and "plus" on a slot, the dataflow index
decides whether the program reads/writes it (table slot from the index's layouts, title dword = 8 * plus); otherwise
SRVs count as reads, UAVs as read+write, RTVs as writes and DSVs as read+write.
"""
import csv
import json
import os
import re
from collections import defaultdict

HEX16 = re.compile(r"\b([0-9a-f]{16})\b")
STAGED = re.compile(r"(vertex|pixel|mesh|compute|amplification) ([0-9a-f]{16})")
TEX = re.compile(r"^texture (\d+) (\d+)x(\d+)x(\d+) mips (\d+) f(\d+): (.*)$")
BUF = re.compile(r"^buffer (\d+) (\d+) bytes, ([^:]*): (.*)$")
COPYBUF = re.compile(r"CopyBuffer \{ dst: (\d+), dst_at: (\d+), src: (\d+), src_at: (\d+), len: (\d+)")
COPYRES = re.compile(r"CopyResource \{ dst: (\d+), src: (\d+)")
COPYTEX = re.compile(r"CopyTexture \{ dst: \w+ \{[^}]*?res: (\d+)[^}]*\}.*?src: \w+ \{[^}]*?res: (\d+)")
RESOLVE = re.compile(r"Resolve(?:Region)? \{ dst: (\d+),.*?src: (\d+)")
WORKS_LOWER = ("draw", "dispatch", "indirect", "copy", "clear", "writeimmediate", "resolve", "discard")  # rec2shot kinds
CLEARED = re.compile(r"Clear(?:Target|Depth) \{ view: Slot \{[^}]*?res: (\d+)")
TITLE = re.compile(r"title (?:buffer|memory|view) 0x([0-9a-f]+)\+0x([0-9a-f]+)")
ROOTVIEW = re.compile(r"buffer (0x[0-9a-f]+) \+(0x[0-9a-f]+)$")
IMMEDIATE = re.compile(r"At \{ res: (\d+), offset: (\d+) \}")
IMG = re.compile(r"^(\d+|end)_(\d+|end)_r(\d+)(?:_s(\d+))?\.png$")
WORKS = ("Draw", "DrawIndexed", "Dispatch", "DispatchMesh", "Indirect", "CopyBuffer", "CopyTexture",
         "CopyResource", "Resolve", "ResolveRegion", "ClearDepth", "ClearTarget", "Discard", "WriteImmediate")


class Access:
    __slots__ = ("res", "lo", "hi", "program", "entry")

    def __init__(self, res, lo, hi, program, entry):
        self.res, self.lo, self.hi, self.program, self.entry = res, lo, hi, program, entry


class RecCommand:
    def __init__(self, t, line, lst, cmd, kind, text, shaders):
        self.t, self.line, self.list, self.command = t, line, lst, cmd
        self.kind, self.text, self.shaders = kind, text, shaders
        self.r_acc, self.w_acc, self.entries = [], [], []
        self.reads, self.writes = {}, {}
        self.indirect_at = None
        self.indirect_res = None
        self.layer = None


def rows(path):
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def resources_from_listing(path):
    out = {}
    if not os.path.exists(path):
        return out
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.rstrip("\n")
            m = TEX.match(line)
            if m:
                rid = f"r{m.group(1)}"
                out[rid] = {"id": rid, "kind": "texture", "w": int(m.group(2)), "h": int(m.group(3)),
                            "d": int(m.group(4)), "mips": int(m.group(5)), "format": int(m.group(6)),
                            "name": m.group(7)}
                continue
            m = BUF.match(line)
            if m:
                rid = f"r{m.group(1)}"
                out[rid] = {"id": rid, "kind": "buffer", "len": int(m.group(2)), "place": m.group(3),
                            "name": m.group(4)}
    return out


def programs_of(kind, name):
    """`<stage> <hash>` pairs for PROGRAMS: the name's own staged hashes, else every 16-hex token."""
    staged = STAGED.findall(name or "")
    if staged:
        return " ".join(f"{s} {h}" for s, h in staged)
    stage = "compute" if kind.startswith("Dispatch") and kind != "DispatchMesh" else "pixel"
    return " ".join(f"{stage} {h}" for h in HEX16.findall(name or ""))


TABLES = {}  # program -> {user-data dword: title table slot}


HEAP = {}  # program -> {"r", "w"}: it reads / writes descriptors picked from the heap by a computed index (bindless)


def load_tables(index_dir):
    """The title tables' user-data dwords per program, from the index's dataflow.jsonl layouts; heap use from
    dataflow.tsv (target "heap")."""
    path = os.path.join(index_dir or "", "dataflow.jsonl")
    if TABLES or not os.path.exists(path):
        return
    with open(path, encoding="utf-8") as f:
        for line in f:
            d = json.loads(line)
            TABLES[d["hash"]] = {p["user_data"]: p["slot"] for p in d.get("layout", []) if p["root"] == "table"}
    tsv = os.path.join(index_dir, "dataflow.tsv")
    if os.path.exists(tsv):
        with open(tsv, encoding="utf-8") as f:
            for line in f:
                c = line.split("	", 4)
                if len(c) > 3 and c[3] == "heap":
                    HEAP.setdefault(c[0], set()).update(c[2])


def uses(st, idx, program, s, d):
    """The index's answer for a binding slot, or None when it cannot be mapped.
    The host's user-data constant dword k holds the byte offset of a title table's first descriptor (32 bytes each),
    so `[k]+m` is the table's descriptor m: title key t<slot>+<8m>, slot = the table whose user data is at k."""
    if program is None or idx is None or s.get("dword") is None:
        return None
    slot = TABLES.get(program, {}).get(int(s["dword"]))
    if slot is None:
        return None
    return st.uses(idx, program, slot, 8 * int(s.get("plus") or 0), d)


def load(folder, idx, st, index_dir=None):
    """(commands, snaps, rows, resources) in atlas_build's shapes."""
    load_tables(index_dir)
    resources = resources_from_listing(os.path.join(folder, "listing.txt"))
    ms = {(r["list"], r["command"]): float(r["ms"] or 0) for r in rows(os.path.join(folder, "timing.tsv"))}
    binds = {}
    bpath = os.path.join(folder, "bindings.jsonl")
    if os.path.exists(bpath):
        with open(bpath, encoding="utf-8") as f:
            for line in f:
                if line.strip():
                    b = json.loads(line)
                    binds[(str(b["list"]), str(b["command"]))] = b
    commands, t = [], 0.0
    pipe_name = {}

    def res(rid, kind="buffer"):
        return resources.setdefault(rid, {"id": rid, "kind": kind})

    for n, e in enumerate(rows(os.path.join(folder, "events.tsv"))):
        key = (e["list"], e["command"])
        kind = e["kind"]
        if e.get("pipeline_id") and e.get("pipeline_name"):
            pipe_name[e["pipeline_id"]] = e["pipeline_name"]
        t += ms.get(key, 0.0) * 1e6  # ns, card order = recording order within the frame
        if kind not in WORKS and kind not in WORKS_LOWER:
            continue
        name = e.get("pipeline_name") or pipe_name.get(e.get("pipeline_id"), "")
        c = RecCommand(t + n * 1e-3, n + 1, e["list"], e["command"], kind,
                       f"{e['list']}:{e['command']} {e['text']}", programs_of(kind, name))
        if name.startswith("victory:"):
            c.layer = name[len("victory:"):].strip()  # our runtime's own pass (compare, clamp, upload), not the title's
        text = e["text"]
        m = COPYBUF.search(text)
        if m:
            dst, dat, src, sat, ln = (int(x) for x in m.groups())
            c.kind = "copy"
            res(f"r{src}"), res(f"r{dst}")
            c.r_acc.append(Access(f"r{src}", sat, sat + ln, None, "copy src"))
            c.w_acc.append(Access(f"r{dst}", dat, dat + ln, None, "copy dst"))
        for rx in (COPYRES, COPYTEX, RESOLVE):
            m = rx.search(text)
            if m and not COPYBUF.search(text):
                c.kind = "copy"
                c.w_acc.append(Access(f"r{m.group(1)}", 0, 0, None, "copy dst"))
                c.r_acc.append(Access(f"r{m.group(2)}", 0, 0, None, "copy src"))
                break
        if text.startswith("WriteImmediate"):
            # the title's immediate writes (WRITE_DATA): 4-byte stores at resource offsets
            c.kind = "write-immediate"
            dests = IMMEDIATE.findall(text)
            for r_, off in dests:
                c.w_acc.append(Access(f"r{r_}", int(off), int(off) + 4, None, "immediate"))
            # ours when every destination is one of our buffers (the bridge's "capsule tag" seq stores, "indirect
            # budget" resets), not title memory
            dn = {resources.get(f"r{r_}", {}).get("name", "") for r_, _ in dests}
            if dn and not any(n.startswith("title") for n in dn):
                c.layer = "immediate writes to " + ", ".join(sorted(n or "unnamed" for n in dn))[:60]
        m = CLEARED.search(text)
        if m:
            c.kind = "clear"
            c.w_acc.append(Access(f"r{m.group(1)}", 0, 0, None, "clear"))
        if e.get("indirect_buffer_id"):
            c.indirect_res = f"r{e['indirect_buffer_id']}"
            c.indirect_at = int(e.get("indirect_offset") or 0)
            res(c.indirect_res)
            c.r_acc.append(Access(c.indirect_res, c.indirect_at, c.indirect_at + 4, None, "indirect args"))
        b = binds.get(key)
        progs = [h for _, h in STAGED.findall(c.shaders)] or [None]
        for s in (b or {}).get("slots", []):
            if s.get("res") is None:
                continue
            k = (s.get("kind") or "").upper()
            # `replay --flow` lists up to 40 heap slots after EVERY root constant, table offset or not. When the index
            # knows the programs' layouts and none has a table at that user-data dword, the constant is plain data
            # (or a bindless base the index tracks as "heap"): those slots are not bindings.
            bindless = any(p in HEAP for p in progs)
            if (s.get("dword") is not None and k not in ("RTV", "DSV") and progs[0] is not None
                    and all(p in TABLES for p in progs) and all(int(s["dword"]) not in TABLES[p] for p in progs)):
                if not bindless:
                    continue
                # a bindless program: the slot may be one it picks; a write only if it writes through the heap
                if k == "UAV" and not any("w" in HEAP.get(p, ()) for p in progs):
                    k = "SRV"
            rid = f"r{s['res']}"
            r = res(rid, "texture" if k in ("RTV", "DSV") else "buffer")
            if s.get("format") is not None and "format" not in r:
                r["format"] = s["format"]
            lo, hi = 0, 0
            if isinstance(s.get("va"), (list, tuple)) and len(s["va"]) == 2 and r.get("kind") == "buffer":
                lo, hi = int(s["va"][0]), int(s["va"][1])
            rv = ROOTVIEW.search(s.get("text") or "") if s.get("dword") is None else None
            if rv:
                # a root view ("... buffer 0x10000 +0x2200"): from its offset to the buffer's end (rec2shot's va for
                # these is off by the offset)
                lo, hi = int(rv.group(2), 16), int(rv.group(1), 16)
            entry = f"slot {s.get('slot')} {k}"
            if k == "RTV":
                c.w_acc.append(Access(rid, 0, 0, None, "target"))
                continue
            if k == "DSV":
                c.r_acc.append(Access(rid, 0, 0, None, "depth test"))
                c.w_acc.append(Access(rid, 0, 0, None, "depth"))
                continue
            rd = wr = None
            for p in progs:
                r1, w1 = uses(st, idx, p, s, "r"), uses(st, idx, p, s, "w")
                rd = r1 if rd is None else (rd or bool(r1))
                wr = w1 if wr is None else (wr or bool(w1))
            if k == "SRV" and rd is not False:
                c.r_acc.append(Access(rid, lo, hi, progs[0], entry))
            if k == "UAV":
                if rd is not False:
                    c.r_acc.append(Access(rid, lo, hi, progs[0], entry))
                if wr is not False:
                    c.w_acc.append(Access(rid, lo, hi, progs[0], entry))
        commands.append(c)
    # One title address space: the recorder makes several host buffers over the same title memory ("title buffer
    # 0x..+0x.. on the card", "title memory", "title view"), so a writer and a reader of the same bytes may name
    # different resources. Accesses to those become ranges of one resource, "tmem", by title address.
    base = {}
    for rid, r in resources.items():
        m = TITLE.search(r.get("name") or "")
        if m:
            base[rid] = (int(m.group(1), 16), int(m.group(2), 16))
    if base:
        resources["tmem"] = {"id": "tmem", "kind": "buffer", "name": "title memory (by title address)"}

        def to_title(a):
            b = base.get(a.res)
            if not b:
                return a
            lo, hi = (a.lo, a.hi) if a.hi else (0, b[1])
            return Access("tmem", b[0] + lo, b[0] + hi, a.program, f"{a.entry} r{a.res[1:]}")

        for c in commands:
            c.r_acc = [to_title(a) for a in c.r_acc]
            c.w_acc = [to_title(a) for a in c.w_acc]
            b = base.get(c.indirect_res)
            if b:
                c.indirect_res, c.indirect_at = "tmem", b[0] + c.indirect_at
    # pictures
    snaps, prow = defaultdict(list), {}
    by_cmd = {(c.list, c.command): c for c in commands}
    img = os.path.join(folder, "images")
    for f in sorted(os.listdir(img)) if os.path.isdir(img) else ():
        m = IMG.match(f)
        if not m:
            continue
        lst, cmd, rid = m.group(1), m.group(2), f"r{m.group(3)}"
        c = by_cmd.get((lst, cmd))
        at = (c.t + 1e-4) if c else (commands[-1].t + 1 if commands else 0)
        sl = int(m.group(4) or 0)
        n = len(snaps[rid])
        snaps[rid].append((at, n, sl, 0, 0, 0))
        prow[(rid, n, sl)] = {"file": os.path.join("images", f), "frame": None, "not_black_percent": None}
    return commands, snaps, prow, resources
