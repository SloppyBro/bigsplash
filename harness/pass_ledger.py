"""pass_ledger: every pass of one frame with its origin, stage, programs, translation forms and inputs.

Written by atlas_build.py with --ledger (TECH_PLAN step 2, replay_gate's pass ledger and contracts C3/C5 inputs):

  python harness/atlas_build.py <rec2shot out | frame shot> --ledger [--forms test_out/forms_cgbase_w32.tsv]
         [--refused test_out/cgbase_wave32_refusals.tsv] [--reference ext/atlas/shotp-1375/atlas.json]

Outputs in the atlas folder:
- ledger.tsv: one row per pass in card order: pass, first command, commands, origin (title / layer), stage (RENDER_MODEL
  1-8), group, programs (hash name form), flags (APPROX, WIDE, REFUSED, LEFT-OUT), reads (resource <- writer pass,
  HISTORY or STATIC), indirect (generator pass or NONE).
- ledger.json: the same plus the frame sections below.
- ledger.txt: the frame sections, for people:
  - history buffers: read before this frame writes them and written later in it (carried from the last frame),
    with their reader and writer programs: C5 lists these once by name;
  - RMW: read before any write and written only by the same pass (in-place updates, counters; history if not cleared);
  - static inputs: read and never written by a pass of this frame (CPU-written, uploaded or loaded): C5 candidates;
  - C3: indirect commands whose argument range no pass of this frame wrote;
  - flagged passes (approximate / wave-wide forms, refused, left out) and, with --reference, title programs the
    reference frame ran that this frame did not (left out, refused or simply absent in this scene).
Read edges are whole-resource unless the source gave ranges (rec2shot buffer views, frame-shot buffers): a pass
named as a writer may have written another part of the resource.
"""
import json
import os
import re
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
LEFT_OUT = ("CS_RaytracingResolve", "CS_ScreenProbes_ActivateRays")  # cgbase pipeline/make.rs left_out()

GROUP_STAGE = [  # (stage, regex over the atlas group name), first match wins
    ("8", r"post|tonemap|UI|present|composite"),
    ("6", r"hair|subsurface|skin\)"),
    ("4", r"shadow"),
    ("5", r"GI|irradiance|lighting|ray tracing|fog|volumetric|sky|light"),
    ("7", r"transparency|glass|forward|particles|vfx|decal|water"),
    ("2", r"G-buffer|depth|culling|GPU-driven|skinning|animation|simulation|deformation|geometry|MRT"),
    ("1", r"streaming|feedback|copies|clears|immediate writes"),
    ("3", r"material"),
]
NAME_STAGE = [  # for generic groups ("compute into buffers", "writes by address"): the pixel/compute programs' names
    ("8", r"Tonemap|Bloom|TAA|TemporalResolve|DOF|Bokeh|Exposure|LUT|Scaleform|Sharpen|Upscale|Lens|Vignette|FilmGrain|MotionBlur|Autofocus|Histogram"),
    ("6", r"Hair|SSS|Diffusion|Eye"),
    ("4", r"Shadow|Cascade|Paraboloid"),
    ("5", r"Light|Irradiance|Probe|Primary_|Raytrac|RayMiss|Resolve|RayBin|RayBudget|RayTile|Sky|Fog|Volumetric|Scatter|Transmi|Ambient|FinalGather|Cluster|Reflection|Emissive|SpatialFilter|BentCone"),
    ("7", r"Particle|ptfx|Decal|Water|Glass|Forward"),
    ("2", r"Cull|Visib|Occlu|Depth|Skinning|Meshlet|Batch|Instance|Lod|Terrain|Grass|Tree|Prop|Imposter|Wind|Cloth|Simulat|Advect|Projection"),
    ("3", r"Material|Descriptor|Mip|Bake|Atlas|Texture"),
    ("1", r"Defrag|Heap|Stream|Upload|Copy"),
]


def load_names():
    names = {}
    for path in (os.path.join(HERE, "..", "ext", "dataflow_all", "files.tsv"), os.path.join(HERE, "..", "ext", "dataflow", "files.tsv")):
        if os.path.exists(path):
            with open(path, encoding="utf-8") as f:
                for line in f:
                    c = line.rstrip("\n").split("\t")
                    if len(c) > 4 and c[4]:
                        names.setdefault(c[0], c[4].replace("_Wrapped", ""))
    return names


def load_forms(path):
    forms = {}
    if path and os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            for line in f:
                c = line.rstrip("\n").split("\t")
                if len(c) >= 4:
                    forms[c[0]] = c[3]
    return forms


def load_hashes(path):
    out = set()
    if path and os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            for line in f:
                m = re.match(r"([0-9a-f]{16})", line)
                if m:
                    out.add(m.group(1))
    return out


def stage_of(group, pnames, layer):
    """RENDER_MODEL stage: from the atlas group, else from the pixel/compute programs' names."""
    if layer:
        return "layer"
    for s, rx in GROUP_STAGE:
        if re.search(rx, group, re.I):
            return s
    text = " ".join(n for n in pnames if n.startswith(("PS_", "CS_", "ptfx_CS", "TL_PS", "LightMix")) or "CS_" in n[:8])
    for s, rx in NAME_STAGE:
        if re.search(rx, text):
            return s
    return "?"


def flags_of(h, name, forms, refused):
    f = []
    form = forms.get(h, "")
    if "APPROXIMATE" in form:
        f.append("APPROX")
    if "wave-wide" in form:
        f.append("WIDE")
    if h in refused:
        f.append("REFUSED")
    if name.startswith(LEFT_OUT):
        f.append("LEFT-OUT")
    return f


def write(out, passes, resources, chains, opts):
    names = load_names()
    forms = load_forms(opts.get("forms"))
    refused = load_hashes(opts.get("refused"))
    written_later = defaultdict(list)  # resource -> passes writing it
    for k, p in enumerate(passes):
        for r in p["writes"]:
            written_later[r].append(k)
    gen_of = {c["pass"]: c for c in chains}
    PAGE = 1 << 16
    pages = defaultdict(list)  # (resource, page) -> [(pass, lo, hi)] of ranged writes
    for k, p in enumerate(passes):
        for c in p["cmds"]:
            for a in c.w_acc:
                if a.hi:
                    for pg in range(a.lo // PAGE, min((a.hi - 1) // PAGE, a.lo // PAGE + 64) + 1):
                        pages[(a.res, pg)].append((k, a.lo, a.hi))

    def range_writers(res_, lo, hi, k):
        found = set()
        for pg in range(lo // PAGE, min((hi - 1) // PAGE, lo // PAGE + 64) + 1):
            for k2, wlo, whi in pages.get((res_, pg), ()):
                if k2 >= k and wlo < hi and lo < whi:
                    found.add(k2)
        return sorted(found)
    rows, history, static, c3, flagged = [], defaultdict(lambda: {"readers": set(), "writers": set()}), defaultdict(set), [], []
    rmw = defaultdict(set)
    ran = set()
    for k, p in enumerate(passes):
        progs = sorted(p["programs"])
        ran.update(progs)
        pn = [names.get(h, "?") for h in progs]
        layer = bool(p.get("layer"))
        stage = stage_of(p["group"], pn, layer)
        pf = []
        for h, n in zip(progs, pn):
            fl = flags_of(h, n, forms, refused)
            pf.append({"hash": h, "name": n, "form": forms.get(h, ""), "flags": fl})
            if fl:
                flagged.append((k, h, n, forms.get(h, ""), fl))
        reads = []
        ranged = {}
        for res_, lo, hi in p.get("unseen", ()):
            if hi:
                ranged.setdefault(res_, []).append((lo, hi))
        for r, ws in sorted(p["reads"].items()):
            inframe = sorted(w for w in ws if w is not None and w != k)
            if inframe:
                reads.append((r, f"#{inframe[-1]}"))
            if r in ranged:
                # by range (one title address space): each unwritten range on its own
                for lo, hi in sorted(set(ranged[r])):
                    later = range_writers(r, lo, hi, k)
                    key = f"{r}@{lo:#x}+{hi - lo:#x}"
                    if later == [k]:
                        reads.append((key, "RMW"))
                        rmw[key].add(k)
                    elif later:
                        reads.append((key, "HISTORY"))
                        history[key]["readers"].update(progs)
                        for w in later:
                            history[key]["writers"].update(passes[w]["programs"])
                    else:
                        reads.append((key, "STATIC"))
                        static[key].add(k)
            elif None in ws:
                later = [w for w in written_later.get(r, []) if w >= k]
                if later == [k]:
                    reads.append((r, "RMW"))  # only this pass writes it: read-modify-write (history unless it clears)
                    rmw[r].add(k)
                elif later:
                    reads.append((r, "HISTORY"))
                    history[r]["readers"].update(progs)
                    for w in later:
                        history[r]["writers"].update(passes[w]["programs"])
                else:
                    reads.append((r, "STATIC"))
                    static[r].add(k)
        ind = ""
        ch = gen_of.get(k)
        if ch is not None:
            ind = f"#{ch['generator_pass']}" if ch.get("generator_pass") is not None else "NONE"
            if ind == "NONE":
                c3.append((k, ch.get("at"), progs))
        rows.append({"pass": k, "first": p["cmds"][0].line, "first_text": p["cmds"][0].text.split(" | ")[0][:80],
                     "commands": len(p["cmds"]), "origin": "layer" if layer else "title", "stage": stage,
                     "group": p["group"], "programs": pf, "reads": reads, "indirect": ind})
    absent = []
    if opts.get("reference") and os.path.exists(opts["reference"]):
        ref = json.load(open(opts["reference"], encoding="utf-8"))
        refprogs = {h for q in ref["passes"] for h in q["programs"]}
        for h in sorted(refprogs - ran, key=lambda h: names.get(h, "~")):
            n = names.get(h, "?")
            why = ", ".join(flags_of(h, n, forms, refused))
            if not why:
                if n == "?":
                    why = "absent; its container is not in shaders.rpf (exe or builder DLL), so no form is known"
                elif forms and h not in forms:
                    why = "absent; not emitted on cgbase at host wave 32"
                else:
                    why = "absent (not run in this scene, or not reached)"
            absent.append((h, n, why))
    with open(os.path.join(out, "ledger.tsv"), "w", encoding="utf-8") as f:
        f.write("pass\tfirst\tcommands\torigin\tstage\tgroup\tprograms\tflags\treads\tindirect\n")
        for r in rows:
            f.write("\t".join([str(r["pass"]), str(r["first"]), str(r["commands"]), r["origin"], r["stage"], r["group"],
                               "; ".join(f"{x['hash']} {x['name']} [{x['form']}]" for x in r["programs"]),
                               " ".join(sorted({fl for x in r["programs"] for fl in x["flags"]})),
                               " ".join(f"{res}<-{w}" for res, w in r["reads"]), r["indirect"]]) + "\n")
    hist = {r: {"readers": sorted(v["readers"]), "writers": sorted(v["writers"])} for r, v in history.items()}
    with open(os.path.join(out, "ledger.json"), "w", encoding="utf-8") as f:
        json.dump({"passes": rows, "history": hist, "static": {r: sorted(v) for r, v in static.items()},
                   "rmw": {r: sorted(v) for r, v in rmw.items()},
                   "c3_no_generator": c3, "flagged": flagged, "absent_vs_reference": absent}, f, indent=1)

    def rdesc(r):
        x = resources.get(r, {})
        if x.get("kind") == "texture" or x.get("w"):
            return f"{r} {x.get('w')}x{x.get('h')} f{x.get('format')} {x.get('name', '')}".rstrip()
        return f"{r} {x.get('len', '')} B {x.get('name', '')}".rstrip()

    def pnames(hs, n=4):
        ns = sorted({names.get(h, h[:8]) for h in hs})
        return ", ".join(ns[:n]) + (f" +{len(ns) - n}" if len(ns) > n else "")

    with open(os.path.join(out, "ledger.txt"), "w", encoding="utf-8") as f:
        by_stage = defaultdict(lambda: [0, 0])
        for r in rows:
            by_stage[r["stage"]][0] += 1
            by_stage[r["stage"]][1] += r["commands"]
        f.write("passes by stage (stage: passes / commands): " +
                ", ".join(f"{s}: {v[0]}/{v[1]}" for s, v in sorted(by_stage.items())) + "\n\n")
        f.write(f"HISTORY buffers ({len(hist)}): read before this frame writes them, written later in it\n")
        for r, v in sorted(hist.items(), key=lambda kv: kv[0]):
            f.write(f"  {rdesc(r)}  read by {pnames(v['readers'])}; written by {pnames(v['writers'])}\n")
        f.write(f"\nRMW resources ({len(rmw)}): read before any write, written only by the same pass "
                "(in-place updates, counters; history unless that pass clears them first)\n")
        for r, ks in sorted(rmw.items(), key=lambda kv: min(kv[1]))[:40]:
            f.write(f"  {rdesc(r)}  pass {', '.join(f'#{k}' for k in sorted(ks))} "
                    f"{pnames({h for k in ks for h in passes[k]['programs']})}\n")
        f.write(f"\nSTATIC inputs ({len(static)}): read, never written by a pass of this frame (CPU, upload, load)\n")
        for r, ks in sorted(static.items(), key=lambda kv: -len(kv[1]))[:60]:
            f.write(f"  {rdesc(r)}  read by {len(ks)} passes, first #{min(ks)}\n")
        if len(static) > 60:
            f.write(f"  ... {len(static) - 60} more in ledger.json\n")
        f.write(f"\nC3: indirect commands with no generator in this frame ({len(c3)})\n")
        for k, at, progs in c3[:40]:
            f.write(f"  #{k} at {at} {pnames(progs)}\n")
        f.write(f"\nFLAGGED programs that ran ({len(flagged)} program uses), by name and flag\n")
        grouped = defaultdict(lambda: {"passes": set(), "hashes": set(), "form": ""})
        for k, h, n, form, fl in flagged:
            g = grouped[(re.sub(r"_[0-9a-f]{8}$", "", n), " ".join(fl))]
            g["passes"].add(k)
            g["hashes"].add(h)
            g["form"] = form
        for (n, fl), g in sorted(grouped.items(), key=lambda kv: min(kv[1]["passes"])):
            hs = sorted(g["hashes"])
            f.write(f"  {fl:9} {n} [{g['form']}] passes {', '.join(f'#{k}' for k in sorted(g['passes'])[:6])}"
                    f"{' ...' if len(g['passes']) > 6 else ''}; {len(hs)} program(s): {' '.join(hs[:3])}"
                    f"{' ...' if len(hs) > 3 else ''}\n")
        if absent:
            f.write(f"\nRAN IN THE REFERENCE FRAME, NOT HERE ({len(absent)})\n")
            for h, n, why in absent:
                f.write(f"  {h} {n}: {why}\n")
    return rows
