"""Frame atlas: a generated map of how one frame renders (dataflow lane, G2 of PRIORITIES.md).

usage: python atlas_build.py <shot folder> [--out ext/atlas/<name>] [--index ext/dataflow] [--name <name>]

From a frame shot (VICTORY_SHOT) and the static `victory dataflow` index it builds:
  atlas.json        commands, passes, resources, edges (who wrote what each read sees), indirect chains
  index.html        passes in card order, by group, with their pictures
  pass/<k>.html     one page per pass: commands, programs, reads (and the write each sees), writes, pictures
  res/<id>.html     one page per resource: format, size, role, lifetime, writers, readers, pictures, aliases
  summary.txt       the tables FRAME_ATLAS.md quotes

Model:
- order: the card clock (stamps.txt). Commands without a stamp are left out.
- a pass is a run of consecutive commands (card order) that write the same set of resources;
  a pass group is named from what it writes (G-buffer, depth, shadow atlas, lighting, post, UI...).
- resources: host textures (shot ids), title buffers (address ranges from table views and root views),
  placed textures (title address). Reads and writes come from the shot's table lists, filtered by the
  index (an entry the program never reads, or a UAV it never writes, is dropped).
- a read sees the last write before it (card order) of an overlapping range of the same resource;
  "earlier frame / CPU" when nothing in the shot wrote it.
- indirect chains: an indirect command's argument address -> the last command writing a buffer range
  holding it.
Game imagery stays local: pages link the shot's pictures by relative path, never copy them elsewhere.
"""
import argparse
import html
import json
import os
import re
import sys
from collections import defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import shot_trace as st  # noqa: E402

BUF = re.compile(r"buffer Some\(\((\d+), (\d+)\)\)")
PLACED = re.compile(r"placed uav=(true|false) dim (\d+) (\S+) f(\d+) layout 0x[0-9a-f]+ at (0x[0-9a-f]+)")
TEXTURE = re.compile(r"(\d+)x(\d+) f(\d+) flags 0x[0-9a-f]+ of (0x[0-9a-f]+)")
UAVTEX = re.compile(r"uav texture (\d+)x(\d+) f(\d+) flags 0x[0-9a-f]+ of (0x[0-9a-f]+)")
ROOTVIEW = re.compile(r"root(\d+)=(0x[0-9a-f]+) host Some\(\s*\(\s*0x[0-9a-f]+,\s*(0x[0-9a-f]+),")
INDIRECT_AT = re.compile(r"^indirect kind (\d+) max \d+ at (0x[0-9a-f]+)")
PROGRAMS = re.compile(r"(vertex|pixel|mesh|compute|amplification) ([0-9a-f]{16})")

FORMATS = {2: "R32G32B32A32_FLOAT", 10: "R16G16B16A16_FLOAT", 16: "R32G32_FLOAT", 19: "R32G8X24 (depth+stencil)",
           24: "R10G10B10A2_UNORM", 26: "R11G11B10_FLOAT", 27: "R8G8B8A8_TYPELESS", 28: "R8G8B8A8_UNORM",
           34: "R16G16_FLOAT", 39: "R32_TYPELESS", 41: "R32_FLOAT", 42: "R32_UINT", 44: "R24G8 (depth+stencil)",
           54: "R16_FLOAT", 56: "R16_UNORM", 57: "R16_UINT", 61: "R8_UNORM", 62: "R8_UINT", 67: "R9G9B9E5",
           71: "BC1", 77: "BC3", 87: "B8G8R8A8_UNORM"}


def fmt(f):
    return f"f{f} {FORMATS.get(f, '')}".strip()


class Access:
    __slots__ = ("res", "lo", "hi", "program", "entry")

    def __init__(self, res, lo, hi, program, entry):
        self.res, self.lo, self.hi, self.program, self.entry = res, lo, hi, program, entry


def parse_command_resources(c, idx, resources):
    """Fills c.r_acc / c.w_acc with Access records (textures, buffers, root views)."""
    c.r_acc, c.w_acc = [], []
    head = c.text.split(" | ", 1)[0]

    def tex(rid, w, h, f, kind):
        r = resources.setdefault(rid, {"id": rid, "kind": kind, "w": w, "h": h, "format": f})
        if w and not r.get("w"):
            r.update(w=w, h=h, format=f)
        return rid

    # render targets and depth (from the head of the line)
    for m in re.finditer(r'"(0x[0-9a-f]+) (\d+)x(\d+) f(\d+)"', head):
        c.w_acc.append(Access(tex(m.group(1), int(m.group(2)), int(m.group(3)), int(m.group(4)), "texture"),
                              0, 0, None, "target"))
    dm = re.search(r'depth Some\("(0x[0-9a-f]+) (\d+)x(\d+) f(\d+)"\)', head)
    if dm:
        rid = tex(dm.group(1), int(dm.group(2)), int(dm.group(3)), int(dm.group(4)), "texture")
        c.r_acc.append(Access(rid, 0, 0, None, "depth test"))
        # the depth target written only when the state says so (the target list above already holds it if so)
        c.w_acc = [a for a in c.w_acc if not (a.res == rid and not re.search(r"\[depth true write 1", head))]
    for program, kind, slot, dword, what in c.entries:
        slot, dword = int(slot), int(dword)
        reads = st.uses(idx, program, slot, dword, "r")
        writes = kind == "Uav" and st.uses(idx, program, slot, dword, "w")
        if kind == "Srv" and not reads:
            continue
        if kind == "Uav" and not (reads or writes):
            continue
        entry = f"s{slot}+{dword} {kind}"
        rid, lo, hi = None, 0, 0
        m = UAVTEX.search(what) or TEXTURE.search(what)
        if m:
            rid = tex(m.group(4), int(m.group(1)), int(m.group(2)), int(m.group(3)), "texture")
        else:
            m = BUF.search(what)
            if m:
                lo, n = int(m.group(1)), int(m.group(2))
                hi = lo + n
                rid = f"buf:{lo:#x}"
                resources.setdefault(rid, {"id": rid, "kind": "buffer", "va": lo, "len": n})
            else:
                m = PLACED.search(what)
                if m:
                    rid = f"placed:{m.group(5)}"
                    dims = m.group(3)
                    wh = dims.split("x") if "x" in dims else [dims, "1"]
                    resources.setdefault(rid, {"id": rid, "kind": "placed texture" if m.group(2) != "1" else "placed buffer",
                                               "va": int(m.group(5), 16), "dims": dims, "format": int(m.group(4)),
                                               "w": int(wh[0]) if wh[0].isdigit() else 0})
        if rid is None:
            continue
        if reads or kind == "Srv":
            c.r_acc.append(Access(rid, lo, hi, program, entry))
        if writes:
            c.w_acc.append(Access(rid, lo, hi, program, entry))
    # root views (by-address programs): the index says whether view<slot> is written
    for m in ROOTVIEW.finditer(c.text):
        slot, va, n = int(m.group(1)), int(m.group(2), 16), int(m.group(3), 16)
        rid = f"buf:{va:#x}"
        resources.setdefault(rid, {"id": rid, "kind": "buffer", "va": va, "len": n})
        progs = [p for _, p in PROGRAMS.findall(c.shaders)] or [None]
        for p in progs:
            keys = idx.get(p) if idx else None
            r = keys is None or any(k.startswith(f"view{slot}") for k in (keys or {}).get("r", ()))
            c.r_acc.append(Access(rid, va, va + n, p, f"root view {slot}"))
            # the index keeps only table keys; root-view writes are taken as possible
            c.w_acc.append(Access(rid, va, va + n, p, f"root view {slot}"))
            break
    m = INDIRECT_AT.match(c.text)
    c.indirect_at = int(m.group(2), 16) if m else None


NAMES = {}


def known(programs):
    """Hand-written roles of a pass's programs (atlas_names.json "manual")."""
    out = []
    manual = NAMES.get("manual", {k: v for k, v in NAMES.items() if not k.startswith("_") and isinstance(v, str)})
    for h in sorted(programs):
        for k, v in manual.items():
            if h.startswith(k):
                out.append(v)
    return out


def program_info(h):
    return NAMES.get("programs", {}).get(h, {})


def inferred_role(programs):
    """The role of a pass from its programs' names: the pixel/compute program's, else any (atlas_roles.py)."""
    best = None
    for h in sorted(programs):
        info = program_info(h)
        role = info.get("role")
        if not role or role == "unnamed":
            continue
        rank = 0 if info.get("stage") in ("PS", "CS") else 1
        if info.get("confidence") in ("low", "none"):
            rank += 2
        if best is None or rank < best[0]:
            best = (rank, role)
    return best[1] if best else None


MAIN = (2560, 1440)  # the scene's render size; build() sets it from the frame (most-written HDR target)
UI_W = 3840


def group_name(p, resources):
    """A name for a pass from what it writes and how."""
    if p.get("layer"):
        return "our layer: " + sorted(p["layer"])[0]
    kn = known(p["programs"])
    if kn:
        return kn[0].split(":")[0] if ":" in kn[0] else kn[0]
    role = inferred_role(p["programs"])
    if role:
        return role
    outs = [resources.get(r, {}) for r in p["writes"]]
    tex = [o for o in outs if o.get("kind") == "texture"]
    kinds = p["kinds"]
    if kinds and kinds <= {"write-immediate"}:
        return "immediate writes (title WRITE_DATA)"
    if kinds and kinds <= {"copy", "alias-copy", "clear", "write-immediate"} and not p["programs"]:
        return "copies / clears (uploads, title copies)" if "clear" not in kinds else "clears"
    if p["indirect_args_for"] and not tex:
        return "indirect-argument generation"
    if any(o.get("format") in (19, 44) for o in tex) and len(tex) == 1:
        return "depth / shadow depth"
    if len([o for o in tex if o.get("w") == MAIN[0]]) >= 4:
        return "G-buffer (MRT)"
    if MAIN[0] != UI_W and any(o.get("w") == UI_W for o in tex):
        return f"UI / overlay ({UI_W} wide)"
    if any(o.get("format") == 24 and o.get("w") == MAIN[0] for o in tex):
        return "tonemap / final composite"
    if any(o.get("w") == MAIN[0] and o.get("format") == 10 for o in tex):
        return f"scene lighting (HDR {MAIN[0]}x{MAIN[1]})"
    if tex and all(o.get("w", 0) <= MAIN[0] // 4 for o in tex):
        return "post / downsampled chain"
    if tex and kinds == {"dispatch"}:
        return "compute into textures"
    if not tex and outs:
        return "compute into buffers"
    if not outs:
        return "writes by address / unresolved (no table output)"
    return "other"


def build(folder, idx, out, name, index_dir=None):
    if os.path.exists(os.path.join(folder, "events.tsv")):
        # a CGBJ replay capture through port's rec2shot (cgbase): rec_load.py
        import rec_load
        commands, snaps, rows, resources = rec_load.load(folder, idx, st, index_dir)
    else:
        commands, snaps, uploads = st.parse(folder, idx)
        rows = st.load_snaps(folder)
        resources = {}
        for c in commands:
            parse_command_resources(c, idx, resources)
    commands.sort(key=lambda c: (c.t, c.line))
    global MAIN
    # the scene's render size: the most-written depth target (f19), else the most-written HDR target (f10)
    for fmt in (19, 10):
        hdr = defaultdict(int)
        for c in commands:
            for a in c.w_acc:
                r = resources.get(a.res, {})
                if r.get("format") == fmt and r.get("w", 0) >= 640:
                    hdr[(r["w"], r["h"])] += 1
        if hdr:
            MAIN = max(hdr, key=hdr.get)
            break
    # passes: consecutive commands writing the same resource set
    passes = []
    for c in commands:
        wset = tuple(sorted({a.res for a in c.w_acc}))
        if passes and passes[-1]["wset"] == wset and wset:
            passes[-1]["cmds"].append(c)
        else:
            passes.append({"wset": wset, "cmds": [c]})
    # who wrote what each read sees, per resource: a list of (time, pass, lo, hi)
    writes_of = defaultdict(list)
    for k, p in enumerate(passes):
        for c in p["cmds"]:
            c.pass_k = k
    for c in commands:
        for a in c.w_acc:
            writes_of[a.res].append((c.t, c.pass_k, a.lo, a.hi))

    def seen(res, lo, hi, t):
        best = None
        for wt, wk, wlo, whi in writes_of.get(res, ()):
            if wt >= t:
                break
            if hi and whi and not (wlo < hi and lo < whi):
                continue
            best = wk
        return best

    edges = defaultdict(set)  # (writer pass, reader pass) -> resources
    first_read_unwritten = defaultdict(set)
    for k, p in enumerate(passes):
        p["reads"], p["writes"], p["programs"], p["kinds"] = {}, set(), set(), set()
        p["unseen"] = []  # (resource, lo, hi) of reads no earlier pass of this frame wrote (ranges: the ledger)
        p["layer"] = set()
        for c in p["cmds"]:
            p["kinds"].add(c.kind)
            if getattr(c, "layer", None):
                p["layer"].add(c.layer)
            for _, h in PROGRAMS.findall(c.shaders):
                p["programs"].add(h)
            for a in c.w_acc:
                p["writes"].add(a.res)
            for a in c.r_acc:
                w = seen(a.res, a.lo, a.hi, c.t)
                if w is not None and w != k:
                    edges[(w, k)].add(a.res)
                if w is None:
                    first_read_unwritten[a.res].add(k)
                    p["unseen"].append((a.res, a.lo, a.hi))
                p["reads"].setdefault(a.res, set()).add(w)
        p["indirect_args_for"] = []
    # indirect chains
    layer_pass = {k: bool(p.get("layer")) for k, p in enumerate(passes)}
    chains = []
    for c in commands:
        if c.indirect_at is None:
            continue
        gen = None
        ires = getattr(c, "indirect_res", None)
        for res, ws in writes_of.items():
            if (ires and res != ires) or (not ires and not res.startswith("buf:")):
                continue
            for wt, wk, wlo, whi in ws:
                if layer_pass.get(wk):
                    continue  # our layer's argument clamp rewrites args; the generator is the title's writer
                if wt < c.t and (wlo <= c.indirect_at < whi or (ires and not whi)):
                    if gen is None or wt > gen[0]:
                        gen = (wt, wk, res)
        via = None
        if gen is None and ires:
            # cgbase: our argument clamp copies the title's records into its own buffer first; follow it back to the
            # last title pass that wrote any resource the clamp read (coarse: the clamp batches several sources)
            clamp = None
            for wt, wk, wlo, whi in writes_of.get(ires, ()):
                if layer_pass.get(wk) and wt < c.t and (clamp is None or wt > clamp[0]):
                    clamp = (wt, wk)
            if clamp:
                via = clamp[1]
                for cc in passes[clamp[1]]["cmds"]:
                    for a in cc.r_acc:
                        for wt, wk, wlo, whi in writes_of.get(a.res, ()):
                            if layer_pass.get(wk) or wt >= clamp[0]:
                                continue
                            if a.hi and whi and not (wlo < a.hi and a.lo < whi):
                                continue
                            if gen is None or wt > gen[0]:
                                gen = (wt, wk, a.res)
        chains.append({"line": c.line, "pass": c.pass_k, "at": c.indirect_at,
                       "programs": [h for _, h in PROGRAMS.findall(c.shaders)],
                       "generator_pass": gen[1] if gen else None, "buffer": gen[2] if gen else None,
                       "via_layer_pass": via})
        if gen:
            passes[gen[1]]["indirect_args_for"].append(c.pass_k)
    # pictures: each snap belongs to the last pass that wrote its texture before it
    pics = defaultdict(list)
    for tex, lst in snaps.items():
        for s in lst:
            ws = [w for w in writes_of.get(tex, []) if w[0] < s[0]]
            k = ws[-1][1] if ws else None
            row = rows.get((tex, s[1], s[2]))
            if k is not None and row:
                pics[k].append({"texture": tex, "n": s[1], "file": row["file"], "frame": row.get("frame"),
                                "lit": row.get("not_black_percent")})
    t0 = commands[0].t if commands else 0
    for k, p in enumerate(passes):
        p["group"] = group_name(p, resources)
        p["t_us"] = (p["cmds"][0].t - t0) / 1000
        p["pictures"] = pics.get(k, [])
    # phases: consecutive passes of the same group
    phases = []
    for k, p in enumerate(passes):
        if phases and phases[-1]["group"] == p["group"]:
            phases[-1]["last"] = k
            phases[-1]["commands"] += len(p["cmds"])
            phases[-1]["programs"] |= p["programs"]
        else:
            phases.append({"group": p["group"], "first": k, "last": k, "commands": len(p["cmds"]),
                           "programs": set(p["programs"]), "t_us": p["t_us"]})
    for ph in phases:
        ph["known"] = sorted(set(known(ph["programs"])))
    # resources: lifetime, writers, readers, aliases
    for c in commands:
        for a in c.w_acc + c.r_acc:
            r = resources[a.res]
            r.setdefault("first", c.pass_k)
            r["last"] = c.pass_k
    for k, p in enumerate(passes):
        for res in p["writes"]:
            resources[res].setdefault("writers", []).append(k)
        for res in p["reads"]:
            resources[res].setdefault("readers", []).append(k)
    for c in commands:
        if c.kind == "alias-copy":
            (src,) = c.reads.keys()
            (dst,) = c.writes.keys()
            for a, b in ((src, dst), (dst, src)):
                if a in resources:
                    resources[a].setdefault("aliases", set()).add(b)
    for r in resources.values():
        r["role"] = role_of(r, passes)
        r["unwritten_in_frame"] = bool(r.get("readers")) and not r.get("writers")
    write_outputs(folder, out, name, commands, passes, resources, edges, chains, phases)
    if LEDGER is not None:
        import pass_ledger
        pass_ledger.write(out, passes, resources, chains, LEDGER)


LEDGER = None  # pass_ledger options (main's --ledger)


def role_of(r, passes):
    ws = [passes[k]["group"] for k in r.get("writers", [])]
    if not ws:
        return "input (earlier frame, upload or CPU)" if r.get("readers") else "unused"
    common = max(set(ws), key=ws.count)
    return f"output of {common}"


def jsonable(x):
    if isinstance(x, set):
        return sorted(x, key=str)
    if isinstance(x, tuple):
        return list(x)
    raise TypeError(type(x))


def write_outputs(folder, out, name, commands, passes, resources, edges, chains, phases):
    os.makedirs(os.path.join(out, "pass"), exist_ok=True)
    os.makedirs(os.path.join(out, "res"), exist_ok=True)
    rel_shot = os.path.relpath(folder, os.path.join(out, "pass"))
    data = {
        "frame": name, "shot": folder, "commands": len(commands),
        "passes": [{"k": k, "group": p["group"], "t_us": p["t_us"], "commands": len(p["cmds"]),
                    "first_line": p["cmds"][0].line, "kinds": p["kinds"], "programs": p["programs"],
                    "writes": p["writes"],
                    "reads": {r: ["earlier" if w is None else w for w in ws] for r, ws in p["reads"].items()},
                    "indirect_args_for": p["indirect_args_for"], "pictures": p["pictures"]}
                   for k, p in enumerate(passes)],
        "resources": resources,
        "edges": [{"from": a, "to": b, "resources": sorted(v)} for (a, b), v in sorted(edges.items())],
        "indirect": chains,
        "phases": phases,
    }
    with open(os.path.join(out, "atlas.json"), "w", encoding="utf-8") as f:
        json.dump(data, f, default=jsonable, indent=1)

    def rlink(rid, up=".."):
        r = resources.get(rid, {})
        label = rid
        if r.get("kind") == "texture":
            label = f"{rid} {r.get('w')}x{r.get('h')} {fmt(r.get('format', 0))}"
        elif r.get("kind") == "buffer":
            label = f"{rid} +{r.get('len', 0):#x}"
        safe = rid.replace(":", "_")
        return f"<a href='{up}/res/{safe}.html'>{html.escape(label)}</a>"

    def plink(k, up=".."):
        if k is None or k == "earlier":
            return "earlier frame / CPU / upload"
        return f"<a href='{up}/pass/{k}.html'>#{k} {html.escape(passes[k]['group'])}</a>"

    style = "<style>body{font:12px monospace}td{vertical-align:top;padding:2px 6px}img{max-width:256px;border:1px solid #888}</style>"
    # index
    lines = [f"<html><head><meta charset='utf-8'><title>atlas {html.escape(name)}</title>{style}</head><body>",
             f"<h2>Frame atlas {html.escape(name)}</h2><p>{len(commands)} commands, {len(passes)} passes, "
             f"{len(resources)} resources, {len(chains)} indirect commands. Order: card clock. Local only.</p>",
             "<table><tr><th>#</th><th>t (us)</th><th>group</th><th>cmds</th><th>programs</th><th>writes</th><th>pictures</th></tr>"]
    for k, p in enumerate(passes):
        progs = " ".join(sorted(x[:8] for x in p["programs"]))[:120]
        wr = ", ".join(rlink(r, ".") for r in sorted(p["writes"])[:4]) + (" ..." if len(p["writes"]) > 4 else "")
        pics = " ".join(f"<a href='{html.escape(os.path.relpath(os.path.join(folder, x['file']), out))}'>n{x['n']}</a>"
                        for x in p["pictures"][:4])
        lines.append(f"<tr><td>{plink(k, '.')}</td><td>{p['t_us']:.0f}</td><td>{html.escape(p['group'])}</td>"
                     f"<td>{len(p['cmds'])}</td><td>{html.escape(progs)}</td><td>{wr}</td><td>{pics}</td></tr>")
    lines.append("</table></body></html>")
    with open(os.path.join(out, "index.html"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    # pass pages
    for k, p in enumerate(passes):
        pg = [f"<html><head><meta charset='utf-8'><title>pass {k}</title>{style}</head><body>",
              f"<h3>#{k} {html.escape(p['group'])}</h3><p>t = {p['t_us']:.0f} us, {len(p['cmds'])} commands, "
              f"kinds {', '.join(sorted(p['kinds']))}. <a href='../index.html'>index</a> "
              f"{'<a href=%s.html>prev</a>' % (k - 1) if k else ''} "
              f"{'<a href=%s.html>next</a>' % (k + 1) if k + 1 < len(passes) else ''}</p>",
              "<h4>programs</h4><ul>" + "".join(
                  f"<li>{h} {html.escape(str(program_info(h).get('name')))} "
                  f"({html.escape(str(program_info(h).get('role')))}, {program_info(h).get('confidence')})</li>"
                  for h in sorted(p["programs"])) + "</ul>",
              "<h4>writes</h4><ul>" + "".join(f"<li>{rlink(r)}</li>" for r in sorted(p["writes"])) + "</ul>",
              "<h4>reads (and the pass whose write each sees)</h4><ul>"]
        for r, ws in sorted(p["reads"].items()):
            pg.append(f"<li>{rlink(r)} &larr; " + "; ".join(plink(w) for w in sorted(ws, key=lambda x: -1 if x is None else x)) + "</li>")
        pg.append("</ul>")
        if p["indirect_args_for"]:
            pg.append("<h4>writes the indirect arguments of</h4><p>" + ", ".join(plink(x) for x in sorted(set(p["indirect_args_for"]))) + "</p>")
        if p["pictures"]:
            pg.append("<h4>pictures</h4><p>" + "".join(
                f"<a href='{html.escape(rel_shot)}/{x['file']}'><img src='{html.escape(rel_shot)}/{x['file']}' title='{x['texture']} n{x['n']} frame {x['frame']}'></a>"
                for x in p["pictures"]) + "</p>")
        pg.append("<h4>commands</h4><table>")
        for c in p["cmds"][:200]:
            pg.append(f"<tr><td>{c.line}</td><td>{html.escape(c.text.split(' | ')[0][:300])}</td></tr>")
        if len(p["cmds"]) > 200:
            pg.append(f"<tr><td></td><td>... {len(p['cmds']) - 200} more</td></tr>")
        pg.append("</table></body></html>")
        with open(os.path.join(out, "pass", f"{k}.html"), "w", encoding="utf-8") as f:
            f.write("\n".join(pg))
    # resource pages
    for rid, r in resources.items():
        safe = rid.replace(":", "_")
        info = {k: v for k, v in r.items() if k not in ("writers", "readers", "aliases")}
        pg = [f"<html><head><meta charset='utf-8'><title>{html.escape(rid)}</title>{style}</head><body>",
              f"<h3>{html.escape(rid)}</h3><p><a href='../index.html'>index</a></p><pre>{html.escape(json.dumps(info, default=jsonable, indent=1))}</pre>",
              "<h4>written by</h4><p>" + ", ".join(plink(k) for k in sorted(set(r.get("writers", [])))) + "</p>",
              "<h4>read by</h4><p>" + ", ".join(plink(k) for k in sorted(set(r.get("readers", [])))) + "</p>"]
        if r.get("aliases"):
            pg.append("<h4>aliases (alias copies)</h4><p>" + ", ".join(rlink(a) for a in sorted(r["aliases"])) + "</p>")
        pg.append("</body></html>")
        with open(os.path.join(out, "res", f"{safe}.html"), "w", encoding="utf-8") as f:
            f.write("\n".join(pg))
    # summary for FRAME_ATLAS.md
    groups = defaultdict(lambda: [0, 0, set(), None, None])
    for k, p in enumerate(passes):
        g = groups[p["group"]]
        g[0] += 1
        g[1] += len(p["cmds"])
        g[2] |= p["programs"]
        g[3] = k if g[3] is None else g[3]
        g[4] = k
    s = [f"frame {name}: {len(commands)} commands, {len(passes)} passes, {len(resources)} resources, "
         f"{len(edges)} read-after-write edges, {len(chains)} indirect commands "
         f"({sum(1 for c in chains if c['generator_pass'] is not None)} with a generator in the frame)",
         "", "group | passes | commands | programs | first..last pass"]
    for gname, (n, ncmd, progs, a, b) in sorted(groups.items(), key=lambda x: x[1][3]):
        s.append(f"{gname} | {n} | {ncmd} | {len(progs)} | #{a}..#{b}")
    s.append("")
    s.append(f"phases (runs of passes of one group, card order): {len(phases)}; those of 20+ commands or with known programs:")
    s.append("phase | t (ms) | group | passes | commands | known programs")
    for i, ph in enumerate(phases):
        if ph["commands"] >= 20 or ph["known"]:
            s.append(f"P{i} | {ph['t_us'] / 1000:.1f} | {ph['group']} | #{ph['first']}..#{ph['last']} | {ph['commands']} | "
                     + "; ".join(ph["known"])[:160])
    kinds = defaultdict(int)
    for r in resources.values():
        kinds[r["kind"]] += 1
    s.append("")
    s.append("resources: " + ", ".join(f"{v} {k}" for k, v in sorted(kinds.items())))
    s.append(f"inputs never written in the frame: {sum(1 for r in resources.values() if r['unwritten_in_frame'])}")
    big = sorted((r for r in resources.values() if r["kind"] == "texture"),
                 key=lambda r: -(r.get("w", 0) * r.get("h", 0)))[:25]
    s.append("")
    s.append("largest textures: id | size | format | writers | readers | role")
    for r in big:
        s.append(f"{r['id']} | {r.get('w')}x{r.get('h')} | {fmt(r.get('format', 0))} | "
                 f"{len(set(r.get('writers', [])))} | {len(set(r.get('readers', [])))} | {r['role']}")
    with open(os.path.join(out, "summary.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(s) + "\n")
    print("\n".join(s[:40]))
    print(f"atlas: {os.path.join(out, 'index.html')}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("shot")
    ap.add_argument("--out")
    ap.add_argument("--name")
    ap.add_argument("--index", default=os.environ.get("VICTORY_DATAFLOW",
                                                     os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "ext", "dataflow")))
    ap.add_argument("--ledger", action="store_true", help="also write ledger.tsv/.json/.txt (pass_ledger.py)")
    ap.add_argument("--forms", help="hash<TAB>stage<TAB>wave64<TAB>form per program (test_out/forms_cgbase_w32.tsv)")
    ap.add_argument("--refused", help="a file whose lines start with refused program hashes")
    ap.add_argument("--reference", help="another frame's atlas.json: title programs it ran that this frame did not")
    a = ap.parse_args()
    global LEDGER
    if a.ledger:
        LEDGER = {"forms": a.forms, "refused": a.refused, "reference": a.reference}
    name = a.name or os.path.basename(os.path.normpath(a.shot))
    out = a.out or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "ext", "atlas", name)
    idx = st.load_index(a.index)
    names = os.path.join(os.path.dirname(os.path.abspath(__file__)), "atlas_names.json")
    if os.path.exists(names):
        NAMES.update(json.load(open(names, encoding="utf-8")))
    build(a.shot, idx, out, name, a.index)


if __name__ == "__main__":
    main()
