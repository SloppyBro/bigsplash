"""Checkpoint regression compare for harness/checkpoints.sh (local only; reads frames the runtime dumped).

  python checkpoints.py ingest  <run_dir> --start <epoch s>     BMP dumps -> PNG (960 wide) + features, BMPs deleted
  python checkpoints.py sheet   <run_dir>                        timeline contact sheet of every frame (to pick refs)
  python checkpoints.py setref  <run_dir> <name>=<frame> ...     copy frames as the checkpoint references
  python checkpoints.py compare <run_dir> --tag "<wt> <hash> <label>"   one PASS/FAIL line per checkpoint (stdout)
                                                                 + <run_dir>/checkpoints.png
References: %USERPROFILE%\\gta\\harness\\ref\\checkpoints\\<name>.png (+ refs.json: order and thresholds). They are
derived from the game's output: they stay local, never in a repository.

Comparison, tolerant to animation: each frame is reduced to a 64x36 colour grid (cell means) and a 128x72 edge map.
distance = mean |grid - ref grid| (0-255) + 60 * (edge cells that differ). A checkpoint passes when a frame after the
previous checkpoint's frame is within its threshold. Failure reasons:
  black       the frames around where it should be are black (mean luminance < 3)
  half-screen one half of the best frame (left/right/top/bottom/diagonal) matches the reference, the other does not
  boxed-glyphs the best frame matches in layout, but text regions are filled solid (interior-pixel ratio of bright
               pixels in the reference's edge cells is much higher than the reference's)
  missing     no frame comes close
"""
import argparse
import glob
import json
import os
import re
import shutil
import sys
import time

import numpy as np
from PIL import Image, ImageDraw

REF_DIR = r"%USERPROFILE%\gta\harness\ref\checkpoints"
GRID = (64, 36)
EDGE = (128, 72)


def features(img):
    """img: PIL RGB. -> dict of numpy arrays / floats."""
    small = np.asarray(img.resize(GRID, Image.BOX), dtype=np.float32)
    g = np.asarray(img.convert("L"), dtype=np.float32)
    gx = np.abs(np.diff(g, axis=1))[:-1, :]
    gy = np.abs(np.diff(g, axis=0))[:, :-1]
    mag = np.maximum(gx, gy) > 40
    h, w = mag.shape
    eh, ew = EDGE[1], EDGE[0]
    cells = mag[: h // eh * eh, : w // ew * ew].reshape(eh, h // eh, ew, w // ew).mean(axis=(1, 3))
    edges = cells > 0.02
    # Bright pixels whose 4 neighbours are bright too: solid fill. Real small glyphs are thin strokes.
    bright = g > 128
    interior = bright[1:-1, 1:-1] & bright[:-2, 1:-1] & bright[2:, 1:-1] & bright[1:-1, :-2] & bright[1:-1, 2:]
    return {"grid": small, "edges": edges, "lum": float(g.mean()), "bright": bright[1:-1, 1:-1], "interior": interior}


def glyph_fill(f, mask_edges):
    """Interior ratio of bright pixels inside the given edge cells (text-like regions)."""
    b, i = f["bright"], f["interior"]
    h, w = b.shape
    eh, ew = mask_edges.shape
    m = np.kron(mask_edges, np.ones((h // eh + 1, w // ew + 1), dtype=bool))[:h, :w]
    nb = (b & m).sum()
    return float((i & m).sum() / nb) if nb > 200 else None


def distance(f, r, region=None):
    """Colour-grid difference (0-255) plus edge-structure terms: the share of the reference's edge cells the frame
    lacks (40 for none of them) and of the frame's edge cells the reference lacks (20). A dark frame no longer
    passes for a dark menu whose few edges carry it."""
    dg = np.abs(f["grid"] - r["grid"]).mean(axis=2)
    fe, rf = f["edges"], r["edges"]
    if region is not None:
        rg = region(dg.shape)
        re_ = region(fe.shape)
        dg, fe, rf = dg[rg], fe[re_], rf[re_]
    miss = float((rf & ~fe).sum()) / max(1, int(rf.sum()))
    extra = float((fe & ~rf).sum()) / max(1, int(fe.sum()))
    return float(dg.mean() + 40 * miss + 20 * extra)


def is_movie(f):
    """A full-screen video frame: saturated colour over most of the grid and edges in most cells."""
    g = f["grid"]
    sat = (g.max(axis=2) - g.min(axis=2)).mean()
    return sat > 30 or f["edges"].mean() > 0.15  # measured: video 23-85 / 0.01-0.22; menus, logos, stars <= 16 / 0.01


def halves():
    def mk(kind):
        def region(shape):
            h, w = shape
            yy, xx = np.mgrid[0:h, 0:w]
            u, v = xx / w, yy / h
            return {"left": u < 0.5, "right": u >= 0.5, "top": v < 0.5, "bottom": v >= 0.5,
                    "diag-a": u > v, "diag-b": u <= v, "anti-a": u + v < 1, "anti-b": u + v >= 1}[kind]
        return region
    return [("left", "right"), ("top", "bottom"), ("diag-a", "diag-b"), ("anti-a", "anti-b")], mk


def load_frames(run):
    meta = json.load(open(os.path.join(run, "frames.json")))
    return meta


def cmd_ingest(a):
    run = a.run
    src = sorted(glob.glob(os.path.join(run, "frames", "*.bmp")),
                 key=lambda p: int(re.findall(r"_(\d+)\.bmp$", p)[0]) if re.findall(r"_(\d+)\.bmp$", p) else 0)
    out_dir = os.path.join(run, "png")
    os.makedirs(out_dir, exist_ok=True)
    meta = []
    if os.path.exists(os.path.join(run, "frames.json")):
        meta = json.load(open(os.path.join(run, "frames.json")))
    # Times: the first dump is the present after the title's first indexed draw (LEONIDA_DUMP_PRESENT_SKIP=indexed),
    # whose process time the smoke line gives; the others follow by their file times.
    first_mtime = min((os.path.getmtime(p) for p in src), default=0.0)
    for p in src:
        m = re.findall(r"_(\d+)\.bmp$", p)
        n = int(m[0]) if m else 0
        t = os.path.getmtime(p) - first_mtime + a.first_t
        try:
            img = Image.open(p).convert("RGB")
        except Exception as e:  # a dump still being written when the run ended
            print(f"skip {p}: {e}", file=sys.stderr)
            os.remove(p)
            continue
        img = img.resize((960, int(960 * img.height / img.width)), Image.BILINEAR)
        name = f"p_{n:07d}.png"
        img.save(os.path.join(out_dir, name))
        f = features(img)
        np.savez_compressed(os.path.join(out_dir, name[:-4] + ".npz"), grid=f["grid"], edges=f["edges"],
                            bright=f["bright"], interior=f["interior"])
        meta.append({"present": n, "t": round(t, 1), "png": name, "lum": round(f["lum"], 2)})
        os.remove(p)
    meta.sort(key=lambda m: m["present"])
    json.dump(meta, open(os.path.join(run, "frames.json"), "w"), indent=0)
    print(f"ingested {len(src)} frames -> {out_dir}")


def load_feat(run, m):
    z = np.load(os.path.join(run, "png", m["png"][:-4] + ".npz"))
    return {"grid": z["grid"], "edges": z["edges"], "bright": z["bright"], "interior": z["interior"], "lum": m["lum"]}


def cmd_sheet(a):
    meta = load_frames(a.run)
    cols, tw, th = 10, 192, 108
    rows = (len(meta) + cols - 1) // cols
    sheet = Image.new("RGB", (cols * tw, max(1, rows) * th), (40, 40, 40))
    d = ImageDraw.Draw(sheet)
    for i, m in enumerate(meta):
        im = Image.open(os.path.join(a.run, "png", m["png"])).resize((tw, th))
        x, y = (i % cols) * tw, (i // cols) * th
        sheet.paste(im, (x, y))
        d.text((x + 3, y + 2), f"#{m['present']} t={m['t']}", fill=(255, 255, 0))
    out = os.path.join(a.run, "timeline.png")
    sheet.save(out)
    print(out)


def cmd_setref(a):
    os.makedirs(REF_DIR, exist_ok=True)
    cfg_path = os.path.join(REF_DIR, "refs.json")
    cfg = json.load(open(cfg_path)) if os.path.exists(cfg_path) else {"order": [], "threshold": {}}
    for spec in a.pairs:
        name, frame = spec.split("=", 1)
        # A present number of the run, or the path of any frame image (resized to the runs' 960-pixel width).
        src = os.path.join(a.run, "png", f"p_{int(frame):07d}.png") if frame.isdigit() else frame
        img = Image.open(src).convert("RGB")
        img = img.resize((960, int(960 * img.height / img.width)), Image.BILINEAR)
        img.save(os.path.join(REF_DIR, name + ".png"))
        if name not in cfg["order"]:
            cfg["order"].append(name)
        cfg["threshold"].setdefault(name, a.threshold)
        print(f"{name} <- {src}")
    json.dump(cfg, open(cfg_path, "w"), indent=1)


def cmd_compare(a):
    cfg = json.load(open(os.path.join(REF_DIR, "refs.json")))
    meta = load_frames(a.run)
    feats = [load_feat(a.run, m) for m in meta]
    pairs, mk = halves()
    stamp = time.strftime("%Y-%m-%d %H:%M")
    lines, rows = [], []
    after = 0
    for name in cfg["order"]:
        thr = cfg["threshold"].get(name, 25.0)
        rimg = Image.open(os.path.join(REF_DIR, name + ".png")).convert("RGB")
        r = features(rimg)
        r["lum"] = float(np.asarray(rimg.convert("L")).mean())
        ds = [distance(f, r) for f in feats]
        if cfg.get("kind", {}).get(name) == "movie":  # any frame of the video: the detector, not one image
            ds = [0.0 if is_movie(f) else 99.0 for f in feats]
        best_any = int(np.argmin(ds)) if ds else -1
        cand = [i for i in range(after, len(feats)) if ds[i] <= thr]
        status, reason, pick = "PASS", "", None
        if cand:
            # the best frame of the first run of matches after the previous checkpoint
            i0 = cand[0]
            run_ = [i for i in cand if i - i0 < 40]
            pick = min(run_, key=lambda i: ds[i])
            after = pick + 1
        else:
            status = "FAIL"
            pick = best_any
            if pick < 0:
                reason = "missing (no frames)"
            else:
                f = feats[pick]
                window = feats[max(after, 0):] or feats
                if r["lum"] > 8 and all(w["lum"] < 3 for w in window[: max(1, len(window))]):
                    reason = "black"
                else:
                    half = None
                    for x, y in pairs:
                        dx, dy = distance(f, r, mk(x)), distance(f, r, mk(y))
                        if min(dx, dy) <= thr and max(dx, dy) > 2.5 * thr:
                            half = f"{x if dx > dy else y} wrong"
                            break
                    reason = f"half-screen ({half})" if half else "missing"
        # Glyph check on the chosen frame (also for a pass: text filled solid where the reference has strokes).
        if pick is not None and pick >= 0:
            gr = glyph_fill(r, r["edges"])
            gf = glyph_fill(feats[pick], r["edges"])
            if gr is not None and gf is not None and gf > gr + 0.15:
                if status == "PASS":
                    status = "FAIL"
                reason = (reason + " " if reason else "") + f"boxed-glyphs (fill {gf:.2f} vs ref {gr:.2f})"
            glyph = f" glyphfill={gf:.2f}/{gr:.2f}" if gf is not None and gr is not None else ""
        else:
            glyph = ""
        m = meta[pick] if pick is not None and pick >= 0 else None
        where = f"frame=#{m['present']} t={m['t']}s d={ds[pick]:.1f}/{thr:g}" if m else "no frame"
        line = f"{stamp} {a.tag} | {name} {status}{(' ' + reason) if reason else ''} | {where}{glyph}"
        lines.append(line)
        rows.append((name, status, reason, rimg, m))
    for l in lines:
        print(l)
    # contact sheet: reference | chosen frame
    tw, th = 480, 270
    sheet = Image.new("RGB", (2 * tw, len(rows) * th), (30, 30, 30))
    d = ImageDraw.Draw(sheet)
    for k, (name, status, reason, rimg, m) in enumerate(rows):
        sheet.paste(rimg.resize((tw, th)), (0, k * th))
        if m:
            sheet.paste(Image.open(os.path.join(a.run, "png", m["png"])).convert("RGB").resize((tw, th)), (tw, k * th))
        col = (0, 255, 0) if status == "PASS" else (255, 60, 60)
        d.text((4, k * th + 4), f"REF {name}", fill=(255, 255, 0))
        d.text((tw + 4, k * th + 4), f"{status} {reason} {('#%d t=%ss' % (m['present'], m['t'])) if m else ''}", fill=col)
    out = os.path.join(a.run, "checkpoints.png")
    sheet.save(out)
    print(f"contact sheet: {out}", file=sys.stderr)
    return 0 if all(r[1] == "PASS" for r in rows) else 1


def main():
    ap = argparse.ArgumentParser()
    sp = ap.add_subparsers(dest="cmd", required=True)
    p = sp.add_parser("ingest"); p.add_argument("run"); p.add_argument("--first-t", type=float, default=0)
    p = sp.add_parser("sheet"); p.add_argument("run")
    p = sp.add_parser("setref"); p.add_argument("run"); p.add_argument("pairs", nargs="+")
    p.add_argument("--threshold", type=float, default=25.0)
    p = sp.add_parser("compare"); p.add_argument("run"); p.add_argument("--tag", default="")
    a = ap.parse_args()
    return {"ingest": cmd_ingest, "sheet": cmd_sheet, "setref": cmd_setref, "compare": cmd_compare}[a.cmd](a) or 0


if __name__ == "__main__":
    sys.exit(main())
