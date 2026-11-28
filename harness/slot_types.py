"""slot_types: the contract "every descriptor read finds its type" over a golden (CGBJ recorder capture), offline.

  python harness/slot_types.py <golden dir under ext/rec, e.g. gs2_cell> [--shaders <sha9 dir>] [--exe <victory.exe>]
                               [--out <dir>] [--keep-flow]

1. Each translated program of the capture (ext/rec/<g>/shaders/<sha9>/<hash>.dxil, dxc -dumpbin) is read for its
   heap reads whose index is user data: createHandleFromHeap(umin((cb0[R].C + K) >> 5, ...)) with the handle's
   annotated kind -> (hash, dword 4R+C, plus K/32, kind, uav, sampler heap). Other index forms count as unresolved.
2. `victory replay --flow 0..999999 --flow-draws --flow-wanted <those> --flow-slots N` (CPU only: frame.bin) gives,
   per draw/dispatch and stage (param n = the n-th program in the pso's list), what our heap holds at each slot.
3. Each read is judged: CBuffer wants a cbv, an unordered-access kind a uav, other kinds an srv (and the view
   dimension that kind reads: Texture2D -> dim 4, Texture2DArray -> 5, Texture3D -> 8, Cube -> 9, ...; buffers ->
   a buffer view); a sampler-heap read is left out (the flow does not list sampler heaps). `null` views count apart.
Writes <out>/slot_types.tsv (one line per read: list:cmd, stage, hash, dword, plus, want, found, verdict) and
<out>/slot_types_summary.txt (per verdict, per program, per pass); prints the summary.
Owner: port. Lead 11-27: C-new "every descriptor read finds its type".
"""
import argparse
import collections
import glob
import os
import re
import subprocess
import sys

KIND = {1: "Texture1D", 2: "Texture2D", 3: "Texture2DMS", 4: "Texture3D", 5: "TextureCube", 6: "Texture1DArray",
        7: "Texture2DArray", 8: "Texture2DMSArray", 9: "TextureCubeArray", 10: "TypedBuffer", 11: "RawBuffer",
        12: "StructuredBuffer", 13: "CBuffer", 14: "Sampler", 15: "TBuffer", 16: "RTAccelerationStructure",
        17: "FeedbackTexture2D", 18: "FeedbackTexture2DArray"}
# The view dimension (D3D12_SRV_DIMENSION / D3D12_UAV_DIMENSION) each kind reads; buffers are "buffer".
SRV_DIM = {1: 2, 6: 3, 2: 4, 7: 5, 3: 6, 8: 7, 4: 8, 5: 9, 9: 10, 16: 11}
UAV_DIM = {1: 2, 6: 3, 2: 4, 7: 5, 4: 8}
BUFFERS = {10, 11, 12, 15}

R_CBLOAD = re.compile(r"(%\d+) = call %dx\.types\.CBufRet\.i32 @dx\.op\.cbufferLoadLegacy\.i32\(i32 59, %dx\.types\.Handle (%\d+), i32 (\d+)\)")
R_EXTRACT = re.compile(r"(%\d+) = extractvalue %dx\.types\.CBufRet\.i32 (%\d+), (\d+)")
R_BIND = re.compile(r"(%\d+) = call %dx\.types\.Handle @dx\.op\.createHandleFromBinding\(i32 217, %dx\.types\.ResBind \{ i32 (\d+), i32 (-?\d+), i32 (\d+), i8 (\d+) \}")
R_ANN = re.compile(r"(%\d+) = call %dx\.types\.Handle @dx\.op\.annotateHandle\(i32 216, %dx\.types\.Handle (%\d+), %dx\.types\.ResourceProperties \{ i32 (-?\d+), i32 (-?\d+) \}")
R_ADD = re.compile(r"(%\d+) = add (?:nuw |nsw )*i32 (%\d+|-?\d+), (%\d+|-?\d+)")
R_OR = re.compile(r"(%\d+) = or (?:disjoint )?i32 (%\d+|-?\d+), (%\d+|-?\d+)")
R_LSHR = re.compile(r"(%\d+) = lshr (?:exact )?i32 (%\d+), 5$")
R_UMIN = re.compile(r"(%\d+) = call i32 @dx\.op\.binary\.i32\(i32 40, i32 (%\d+), i32 \d+\)")
R_HEAP = re.compile(r"(%\d+) = call %dx\.types\.Handle @dx\.op\.createHandleFromHeap\(i32 218, i32 (%\d+|\d+), i1 (true|false), i1 (true|false)\)")


def heap_reads(ll_text):
    """[(dword, plus, kind, uav, sampler_heap)] and the number of unresolved heap handles."""
    cbload, extract, binding, ann, add, lshr, umin, heap = {}, {}, {}, {}, {}, {}, {}, {}
    for line in ll_text.splitlines():
        s = line.split(";")[0].strip()
        if m := R_CBLOAD.match(s):
            cbload[m[1]] = (m[2], int(m[3]))
        elif m := R_EXTRACT.match(s):
            extract[m[1]] = (m[2], int(m[3]))
        elif m := R_BIND.match(s):
            binding[m[1]] = (int(m[2]), int(m[4]), int(m[5]))  # lower bound, space, class (2 = CBV)
        elif m := R_ANN.match(s):
            ann[m[2]] = (int(m[3]), int(m[4]))
            ann.setdefault("_of", {})[m[1]] = m[2]
        elif m := R_ADD.match(s) or R_OR.match(s):
            add[m[1]] = (m[2], m[3])
        elif m := R_LSHR.match(s):
            lshr[m[1]] = m[2]
        elif m := R_UMIN.match(s):
            umin[m[1]] = m[2]
        elif m := R_HEAP.match(s):
            heap[m[1]] = (m[2], m[3] == "true")
    of = ann.get("_of", {})

    def b0_dword(v):
        """The user-data dword v is (cb0[R].C), or None."""
        if v not in extract:
            return None
        load, comp = extract[v]
        if load not in cbload:
            return None
        handle, reg = cbload[load]
        raw = of.get(handle, handle)
        if binding.get(raw, (None,))[0:3] != (0, 0, 2):
            return None
        return 4 * reg + comp

    out, unresolved = [], 0
    for h, (idx, sampler) in heap.items():
        v = umin.get(idx, idx)
        base = lshr.get(v)
        props = ann.get(h)
        if base is None or props is None:
            unresolved += 1
            continue
        k = 0
        if base in add:
            a, b = add[base]
            if a.lstrip("-").isdigit():
                a, b = b, a
            if not b.lstrip("-").isdigit():
                unresolved += 1
                continue
            base, k = a, int(b)
        dw = b0_dword(base)
        if dw is None or k % 32:
            unresolved += 1
            continue
        kind, uav = props[0] & 0xFF, (props[0] >> 12) & 1
        out.append((dw, k // 32, kind, uav, sampler))
    return out, unresolved


R_DRAW = re.compile(r"^(\d+):(\d+) (\w+) .* pso (\d+) \[(.*)\]\s*$")
R_PARAM = re.compile(r"^  (\d+): constants ")
R_SLOT = re.compile(r"^    \[(\d+)\]\+(\d+) slot (\d+): (.*)$")


def judge(want, found):
    kind, uav = want
    if found.startswith("null") or found.endswith(": null"):
        return "null"
    t = found.split()[0]
    need = "cbv" if kind == 13 else ("uav" if uav else "srv")
    if t != need:
        return f"type:{need}!={t}"
    if t in ("srv", "uav"):
        m = re.search(r" dim (\d+)", found)
        if kind in BUFFERS:
            if m:
                return f"dim:buffer!=dim{m[1]}"
        else:
            want_dim = (UAV_DIM if uav else SRV_DIM).get(kind)
            if not m:
                return f"dim:{want_dim}!=buffer"
            if want_dim is not None and int(m[1]) != want_dim:
                return f"dim:{want_dim}!={m[1]}"
    return "ok"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("golden")
    ap.add_argument("--shaders")
    ap.add_argument("--exe", default=None)
    ap.add_argument("--out")
    ap.add_argument("--keep-flow", action="store_true")
    a = ap.parse_args()
    G = f"%USERPROFILE%/gta/ext/rec/{a.golden}"
    sdir = a.shaders or max(glob.glob(f"{G}/shaders/*/"), key=os.path.getmtime)
    out = a.out or f"{G}/out/slot_types"
    os.makedirs(out, exist_ok=True)
    exe = a.exe or max(glob.glob("%USERPROFILE%/gta/ext/exe_cache/*-diag/victory.exe"), key=os.path.getmtime)

    reads, unresolved = {}, collections.Counter()
    for f in sorted(glob.glob(os.path.join(sdir, "*.dxil"))):
        h = os.path.basename(f).split(".")[0]
        ll = subprocess.run(["dxc", "-dumpbin", f], capture_output=True, text=True, errors="replace").stdout
        r, u = heap_reads(ll)
        reads[h] = r
        unresolved[h] = u
    wanted = os.path.join(out, "wanted.tsv")
    most = 1
    with open(wanted, "w") as w:
        w.write("hash\tuser_data_dword\tplus\n")
        for h, rs in reads.items():
            for dw, plus, kind, uav, sampler in sorted(set(rs)):
                if not sampler:
                    w.write(f"{h}\t{dw}\t{plus}\n")
                    most = max(most, plus + 1)
    flow = os.path.join(out, "flow.txt")
    with open(flow, "w") as fo:
        subprocess.run([exe, "replay", G, "--flow", "0..999999", "--flow-draws", "--flow-wanted", wanted,
                        "--flow-slots", str(most)], stdout=fo, stderr=subprocess.STDOUT)

    rows, by_verdict, by_prog, by_pass = [], collections.Counter(), collections.defaultdict(collections.Counter), collections.defaultdict(collections.Counter)
    cur, shaders, param, seen = None, [], None, {}
    want_of = {}
    for h, rs in reads.items():
        for dw, plus, kind, uav, sampler in rs:
            if not sampler:
                want_of.setdefault((h, dw, plus), set()).add((kind, uav))

    def close():
        # reads of this draw's stages that the flow listed no slot for: their table was not there
        if cur is None:
            return
        for p, h in enumerate(shaders):
            for (hh, dw, plus), wants in want_of.items():
                if hh != h or (p, dw, plus) in seen:
                    continue
                for kind, uav in wants:
                    rows.append((cur, p, h, dw, plus, KIND.get(kind, kind) + ("(uav)" if uav else ""), "-", "no-slot"))
                    by_verdict["no-slot"] += 1

    for line in open(flow, errors="replace"):
        line = line.rstrip("\n")
        if m := R_DRAW.match(line):
            close()
            cur = f"{m[1]}:{m[2]}"
            shaders = [x.split()[-1] for x in m[5].split(", ")]
            param, seen = None, {}
            continue
        if cur is None:
            continue
        if m := R_PARAM.match(line):
            param = int(m[1])
            continue
        if (m := R_SLOT.match(line)) and param is not None and param < len(shaders):
            h, dw, plus, found = shaders[param], int(m[1]), int(m[2]), m[4]
            seen[(param, dw, plus)] = True
            for kind, uav in want_of.get((h, dw, plus), ()):
                v = judge((kind, uav), found)
                rows.append((cur, param, h, dw, plus, KIND.get(kind, kind) + ("(uav)" if uav else ""), found[:120], v))
                by_verdict[v.split(":")[0] if v != "ok" else "ok"] += 1
                if v not in ("ok", "null"):
                    by_prog[h][v] += 1
                    by_pass[cur][v] += 1
    close()
    with open(os.path.join(out, "slot_types.tsv"), "w") as t:
        t.write("draw\tstage\thash\tdword\tplus\twant\tfound\tverdict\n")
        for r in rows:
            t.write("\t".join(map(str, r)) + "\n")
    lines = [f"slot_types {a.golden}: programs {len(reads)} ({sum(1 for v in unresolved.values() if v)} with unresolved heap indices, "
             f"{sum(unresolved.values())} handles), reads judged {len(rows)}",
             "verdicts: " + ", ".join(f"{k} {v}" for k, v in by_verdict.most_common())]
    bad = sorted(by_prog.items(), key=lambda kv: -sum(kv[1].values()))
    lines.append(f"programs with mismatches: {len(bad)}")
    for h, c in bad[:25]:
        lines.append(f"  {h}: " + ", ".join(f"{k} x{v}" for k, v in c.most_common(4)))
    lines.append(f"draws/dispatches with mismatches: {len(by_pass)}")
    for d, c in list(by_pass.items())[:25]:
        lines.append(f"  {d}: " + ", ".join(f"{k} x{v}" for k, v in c.most_common(4)))
    open(os.path.join(out, "slot_types_summary.txt"), "w").write("\n".join(lines) + "\n")
    print("\n".join(lines))
    if not a.keep_flow:
        os.remove(flow)


if __name__ == "__main__":
    sys.exit(main())
