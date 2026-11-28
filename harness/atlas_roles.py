"""Names every shader program and infers its role (dataflow lane, frame atlas).

usage: python atlas_roles.py [<dir or file> ...]   (default: ext/shaders_v1 and the builder DLL containers)

The title's containers carry the shader's own name as text (e.g. `PS_SSSResolve_44ece319_Wrapped`). A role is
inferred from the name's words by ordered keyword rules; programs whose name says nothing get a role from static
facts in the dataflow index (stores to LDS / table UAVs / raw memory, image ops), with lower confidence.
Writes harness/atlas_names.json: "programs": {hash16: {name, stage, role, confidence, why}}, keeping the
hand-written "manual" entries (they win).
"""
import glob
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
NAME = re.compile(rb"(?:[A-Za-z0-9]+_)+[0-9a-f]{8}(?:_Wrapped)?")

# (role, words): the first rule whose word occurs in the name wins; words match case-insensitively on
# whole tokens or token prefixes (a token is a run between underscores, also split at case changes).
RULES = [
    ("UI / 2D (Scaleform, video)", ["fvertex", "ftext", "ftextg", "vtextg", "vbatch", "vvertex", "cxform", "eaplha",
                                     "bink", "fullscreenui", "font", "scaleform"]),
    ("GI / AO denoise (screen probes, bent cones)", ["primary", "bentcones", "screenspacebentcones", "spatialfilter",
                                                     "temporalresolve", "variancefilter", "disocclusion",
                                                     "gatherclassified", "prefilterandintegrate", "raycoords",
                                                     "raybin", "raycounts", "rayc"]),
    ("texture streaming / feedback", ["pagefeedback", "feedback", "compressbc", "uavmemmove", "defrag"]),
    ("facial / skinning / animation", ["stickylips", "blendshape", "pedstandardskinning", "poslodskinning",
                                       "skinning", "pose", "matmul", "formulaoperation", "operation"]),
    ("subsurface scattering (skin)", ["sssresolve", "sss", "diffusioninscattering", "inscattering", "subsurface"]),
    ("ray tracing", ["raytracing", "raybinning", "raymiss", "rayprepass", "raybudgeting", "bvh", "traceray"]),
    ("GI / irradiance cache / probes", ["irradiancecache", "lightmixer", "screenprobes", "skyradiancecache", "probe",
                                        "finalgather", "propagateprobe", "consumeprobe", "generatediffusion"]),
    ("shadows", ["cascadeshadows", "shadow", "cableshadow", "densityshadow", "shadowmask"]),
    ("reflections", ["mirrorreflection", "ssr", "reflection", "mirror", "envbrdf", "cubemap"]),
    ("sky / atmosphere", ["transmittance", "skymain", "sky", "atmosphere", "moon", "cloud", "stars", "sun"]),
    ("fog / volumetrics", ["phasefunction", "density", "fog", "volumetric", "volume", "scattering", "haze", "transmissionvolumetrics"]),
    ("transparency / glass / forward", ["glass", "breakableglass", "transmission", "translucency", "forward",
                                        "alphablend", "alphatransmission", "refraction"]),
    ("particles / vfx", ["fire", "mapfires", "ptfx", "vfx", "particle", "sprite", "trail", "emit"]),
    ("water", ["water", "puddle", "underwater", "caustic", "flowdirection", "wave"]),
    ("hair", ["hair", "strand", "interpolatestrands"]),
    ("decals", ["decal", "projdecal"]),
    ("post / image", ["upscale", "taa2", "autofocus", "lux", "gaussianpyramid", "flare", "passthrough", "rasterizequad",
                      "copy", "clear", "taa", "bloom", "dof", "tonemap", "composite", "lut", "bakelut", "blur", "motionblur",
                      "exposure", "velocity", "blit", "downsample", "upsample", "sharpen", "fxaa", "lens",
                      "histogram", "luminance", "chromatic", "vignette", "grain", "heathaze", "distort"]),
    ("lighting", ["tiledlighting", "lighting", "light", "deferredlight", "ambient", "ao",
                  "emissive", "distantwindow", "lightatlas"]),
    ("culling / GPU-driven setup", ["tiling", "clusterdepth", "visibility", "depthpyramid", "minmax",
                                    "occlusion", "sweep", "scanmip", "markboundaries", "batchcull", "cull", "meshlets", "generateargs", "shaderbins", "boundscheck",
                                    "compaction", "classify", "classification", "tile", "gpusorting", "sort",
                                    "dispatchargs", "indirect", "defragheap", "allocation"]),
    ("simulation / deformation", ["wind", "sim", "advect", "inject", "displacement", "ocean", "disturb",
                                  "timestep", "overlappingpair", "solve", "constraint", "cloth", "presksinsim", "presimnodes", "preskinsimnodes",
                                  "trailmap", "deform", "spline", "physics"]),
    ("depth prepass / linear depth", ["lineardepth", "positiononly", "alphaprepass", "depthonly", "prepass"]),
    ("G-buffer / opaque geometry", ["octa", "slod", "decorationblend", "normalstopdown", "deferred", "gbuffer", "material", "pbr", "tiledweathering", "weathering",
                                    "transform", "pedtransform", "terrain", "foliage", "grass", "prop", "vehicle",
                                    "resolvetogbuffer", "vbuffer", "gathervbuffer"]),
    ("UI / 2D", ["draw", "drawtexture", "drawskinned", "fullscreen", "ui", "font", "scaleform", "texture"]),
]


def tokens(stem):
    out = []
    for t in stem.split("_"):
        out.append(t.lower())
        out.extend(x.lower() for x in re.findall(r"[A-Z]+(?![a-z])|[A-Z]?[a-z]+|\d+", t))
    return out


def classify(name):
    stem = re.sub(r"_[0-9a-f]{8}(_Wrapped)?$", "", name)
    parts = stem.split("_")
    stage = parts[0]
    if stage.lower() == "ptfx":
        return "PS" if "PS" in parts else "VS", "particles / vfx", "high", "name prefix 'ptfx'"
    if stage.islower():
        low = [x for x in parts if x in ("vs", "ps", "cs", "ms", "as")]
        stage = (low[0].upper() if low else stage)
    # ALL-CAPS words are permutation flags (UNDERWATER, MIRROR, SKIN...), not what the shader is
    def flag(x):
        return x.isalpha() and x.isupper() and len(x) > 3
    words = [x for x in parts[1:] if not flag(x)] if len(parts) > 1 else [stem]
    toks = tokens("_".join(words))
    joined = "_".join(words).lower()
    for role, words in RULES:
        for w in words:
            if w in toks or any(t.startswith(w) and len(w) >= 4 for t in toks) or (len(w) >= 6 and w in joined):
                # the first name word deciding it counts more than a permutation flag later on
                first = tokens(parts[1])[0] if len(parts) > 1 and tokens(parts[1]) else ""
                conf = "high" if (first.startswith(w) or w in parts[1].lower() if len(parts) > 1 else False) else "medium"
                return stage, role, conf, f"name word '{w}'"
    return stage, None, None, None


def static_role(idx_row):
    """A fallback from the index's accesses of one program (low confidence)."""
    if not idx_row:
        return None, None
    acc = idx_row.get("accesses", [])
    w = [a for a in acc if a["dir"] != "r"]
    if any(a["target"] == "mem" for a in w):
        return "by-address compute (raw memory)", "low"
    if any(a["op"].startswith("image_store") for a in w):
        return "compute into textures", "low"
    if any(a["target"].startswith("t") or a["target"].startswith("view") for a in w):
        return "compute into buffers", "low"
    return None, None


def main():
    roots = sys.argv[1:] or [os.path.join(HERE, "..", "ext", "shaders_v1"), os.path.join(HERE, "test_out", "rtb", "cont")]
    names = {}
    for root in roots:
        files = glob.glob(os.path.join(root, "*")) if os.path.isdir(root) else [root]
        for f in files:
            if f.endswith(".dxil"):
                continue
            b = open(f, "rb").read()
            m = NAME.search(b)
            base = os.path.basename(f)
            h = base.split(".")[0]
            if not re.fullmatch(r"[0-9a-f]{16}", h):
                import hashlib  # noqa: F401  (builder containers are named by offset; the index has their hash)
                h = None
            if m and h:
                names[h] = m.group(0).decode()
    # builder containers: hashes from the index's files.tsv
    files_tsv = os.path.join(HERE, "..", "ext", "dataflow", "files.tsv")
    if os.path.exists(files_tsv):
        for line in open(files_tsv, encoding="utf-8"):
            c = line.rstrip("\n").split("\t")
            if len(c) >= 5 and c[4]:
                names.setdefault(c[0], c[4])
    idx = {}
    jl = os.path.join(HERE, "..", "ext", "dataflow", "dataflow.jsonl")
    if os.path.exists(jl):
        for line in open(jl, encoding="utf-8"):
            j = json.loads(line)
            idx[j["hash"]] = j
    path = os.path.join(HERE, "atlas_names.json")
    old = json.load(open(path, encoding="utf-8")) if os.path.exists(path) else {}
    manual = old.get("manual") or {k: v for k, v in old.items() if not k.startswith("_") and isinstance(v, str)}
    programs = {}
    counts = {}
    for h in sorted(set(names) | set(idx)):
        name = names.get(h)
        stage, role, conf, why = classify(name) if name else (None, None, None, None)
        if role is None:
            role, conf = static_role(idx.get(h))
            why = "static accesses" if role else None
        if role is None:
            role, conf, why = "unnamed", "none", None
        for k, v in manual.items():
            if h.startswith(k):
                role, conf, why = v, "manual", "harness note"
        programs[h] = {"name": name, "stage": stage or (idx.get(h) or {}).get("stage"), "role": role,
                       "confidence": conf, "why": why}
        counts[role] = counts.get(role, 0) + 1
    out = {"_doc": "Program names (from the containers) and roles (atlas_roles.py); 'manual' entries win. "
                   "Add findings to 'manual' (8-hex prefix -> role).",
           "manual": manual, "programs": programs}
    with open(path, "w", encoding="utf-8") as f:
        json.dump(out, f, indent=1)
    print(f"{len(programs)} programs, {sum(1 for p in programs.values() if p['name'])} with a name")
    for role, n in sorted(counts.items(), key=lambda x: -x[1]):
        print(f"  {n:5}  {role}")


if __name__ == "__main__":
    main()
