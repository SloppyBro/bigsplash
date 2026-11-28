"""golden_cuts: pass-group end cuts (L:C) for a golden frame, from `replay --listing` and atlas_names.json.

  python harness/golden_cuts.py <listing.txt> [--targets 8] [--out cuts.txt]

Cuts (in card order, deduplicated):
- after the LAST command that runs a program of each stage group below (by atlas_names program names), so a cut
  shows each chain's finished output: skinning, culling/visibility, shadows, G-buffer, irradiance cache, screen
  probes, final gather, tiled lighting, volumetrics, transparency/hair, TAA/post;
- plus up to --targets render-target changes spread evenly (the command just before a `Targets` that binds a
  different set of resources), for the stretches no named group covers;
- plus a list-end cut wherever --gap (40) lists pass without one.
Writes one line `L:C,L:C,...` (laptop's replay_gate reads ext/records/golden/<frame>/cuts.txt) and prints each cut
with its reason. Port lane, 2026-11-26.
"""
import argparse
import json
import os
import re

GROUPS = [
    ("skinning", r"Skinning|PreSkin|Blendshape|Strands|Constraint"),
    ("culling", r"Cull|Meshlet|Visibility|Primary_"),
    ("shadows", r"Shadow"),
    ("gbuffer", r"^PS_.*(GBuffer|Opaque)|_GBuffer"),
    ("irradiance cache", r"IrradianceCache"),
    ("screen probes", r"ScreenProbes"),
    ("final gather", r"FinalGather"),
    ("tiled lighting", r"TiledLighting|LightMix|ClusterLights"),
    ("volumetrics", r"Volumetric|Density|Raymarch|Cloud"),
    ("transparency/hair", r"Hair|Transmission|Alpha|Glass"),
    ("taa/post", r"TAA|Bloom|Tonemap|DOF|Exposure|Post"),
]
LIST = re.compile(r"^list (\d+) of submission (\d+)$")
CMD = re.compile(r"^(\d+) (.*)$")
HASH = re.compile(r"([0-9a-f]{16})")
RES = re.compile(r"res: (\d+)")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("listing")
    ap.add_argument("--targets", type=int, default=8)
    ap.add_argument("--gap", type=int, default=40, help="lists without a cut before a list-end cut is added")
    ap.add_argument("--out")
    ap.add_argument("--min", action="store_true",
                    help="only the ends of culling, shadows, screen probes/final gather and tiled lighting, plus end (lead: <= 5 cuts)")
    ap.add_argument("--names", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "atlas_names.json"))
    a = ap.parse_args()
    progs = json.load(open(a.names, encoding="utf-8"))["programs"]
    last = {}          # group -> (L, C)
    changes = []       # (L, C) just before a target-set change
    place, prev_cmd, bound_name, targets = None, None, "", None
    order = []
    for line in open(a.listing, encoding="utf-8", errors="replace"):
        line = line.rstrip("\n")
        m = LIST.match(line)
        if m:
            place = int(m.group(1))
            continue
        m = CMD.match(line)
        if not m or place is None:
            continue
        n, text = int(m.group(1)), m.group(2)
        order.append((place, n))
        if text.startswith("Pipeline "):
            hs = HASH.findall(text)
            bound_name = next((progs[h]["name"] for h in hs if h in progs), "")
        elif text.startswith("Targets "):
            t = tuple(RES.findall(text))
            if targets is not None and t != targets and prev_cmd is not None:
                changes.append(prev_cmd)
            targets = t
        elif text.startswith(("Draw", "Dispatch", "Indirect")) and bound_name:
            for g, rx in GROUPS:
                if re.search(rx, bound_name):
                    last[g] = (place, n)
        prev_cmd = (place, n)
    rank = {k: i for i, k in enumerate(order)}
    cuts = {v: f"end of {g}" for g, v in last.items()}
    if changes and a.targets:
        step = max(1, len(changes) // a.targets)
        for c in changes[step - 1::step][:a.targets]:
            cuts.setdefault(c, "render-target change")
    # gaps of more than --gap lists without a cut get a cut at a list end
    ends = {}
    for L, C in order:
        ends[L] = (L, C)
    lists = sorted(ends)
    have = sorted({c[0] for c in cuts} | {-1})
    for L in lists:
        prev = max(h for h in have if h <= L)
        if L - prev >= a.gap:
            cuts.setdefault(ends[L], "gap fill (list end)")
            have = sorted(set(have) | {L})
    if a.min:
        keep = {"end of culling", "end of shadows", "end of tiled lighting"}
        gi = [last[g] for g in ("final gather", "screen probes") if g in last]
        if gi:
            keep_gi = max(gi, key=lambda c: rank.get(c, 0))
            cuts = {c: r for c, r in cuts.items() if r in keep or c == keep_gi}
        else:
            cuts = {c: r for c, r in cuts.items() if r in keep}
    ordered = sorted(cuts, key=lambda c: rank.get(c, 0))
    for c in ordered:
        print(f"{c[0]}:{c[1]}\t{cuts[c]}")
    text = ",".join([f"{c[0]}:{c[1]}" for c in ordered] + (["end"] if a.min else []))
    if a.out:
        open(a.out, "w", encoding="utf-8").write(text + "\n")
    print(f"{len(ordered)} cuts" + (f" -> {a.out}" if a.out else ""))


if __name__ == "__main__":
    main()
