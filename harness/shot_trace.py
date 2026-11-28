"""Defect-to-pass tracer for a frame shot (VICTORY_SHOT; dataflow lane, 2026-11-26).

Given a shot folder and a region of a texture (by default the frame's final picture), walk back
through the passes that wrote that texture and the textures those passes read, and list the chain
with each pass's picture cropped to the region, so the first pass where the image goes wrong shows.

usage: python shot_trace.py <shot folder> [--texture 0x..] [--n K] [--rect x,y,w,h] [--depth 4]
                            [--index <dataflow index dir>] [--out <dir>] [--finals]

  --texture/--n   the picture to start from (a texture and its snap number); default: the last
                  full-size picture of the frame (see --finals for the candidates).
  --rect          the wrong region, in that texture's pixels; default the whole texture.
  --index         the `victory dataflow` index (VICTORY_DATAFLOW, else ext/dataflow): table entries a
                  program does not read (or UAVs it does not write) are dropped from the lineage.
  --out           writes crops and index.html there (default <shot>/trace-<texture>-n<K>).

Order is the card's: every command carries a stamp (stamps.txt), and lines sort by its time. A
picture is taken when a texture leaves a writable state (SNAP), so the writers of picture n of T are
the commands that write T after picture n-1 and before picture n. Inputs are the textures a writer
reads through its tables ("Srv ... of 0x..", "Uav ... uav texture ... of 0x..", copies). The region
follows screen space: an input of the same aspect ratio gets the same normalized region, any other
input (shadow maps, atlases, LUTs) is taken whole. Pictures of big textures may come from the next
frames (snaps.txt `frame`): the report says so.
Local only: never publish the output (game imagery).
"""
import argparse
import html
import os
import re
import sys
from collections import defaultdict

try:
    from PIL import Image
except ImportError:  # crops and region stats need PIL
    Image = None

HEX16 = r"[0-9a-f]{16}"
SHADERS = re.compile(r"\[((?:vertex|pixel|mesh|compute|amplification|geometry|hull|domain) " + HEX16 +
                     r"(?:, (?:vertex|pixel|mesh|compute|amplification|geometry|hull|domain) " + HEX16 + r")*)\]")
TARGET = re.compile(r"(0x[0-9a-f]+) (\d+)x(\d+) f(\d+)")
SCISSOR = re.compile(r"scissor \[(-?\d+) (-?\d+) (-?\d+) (-?\d+)\]")
ENTRY = re.compile(r'"(' + HEX16 + r') (Srv|Uav) s(\d+)\+(\d+): ([^"]*)"')
SNAP = re.compile(r"^SNAP(?:-LATER)? texture (0x[0-9a-f]+) n (\d+) slice (\d+) (\d+)x(\d+) f(\d+)")
LATER = re.compile(r"recording that begins at line (\d+)")
COPY = re.compile(r"^copy to (0x[0-9a-f]+) (\d+)x(\d+) f\d+ .* from (0x[0-9a-f]+)")
ALIAS = re.compile(r"^alias copy of (0x[0-9a-f]+) into (0x[0-9a-f]+)")
UPLOAD = re.compile(r"^texture upload (0x[0-9a-f]+) \((\d+)x(\d+)")


def load_stamps(folder):
    t = {}
    with open(os.path.join(folder, "stamps.txt"), encoding="utf-8") as f:
        f.readline()
        for line in f:
            p = line.split("\t")
            if len(p) == 2:
                t[int(p[0])] = int(p[1])
    return t


def load_events(folder, stamps):
    rows = []
    with open(os.path.join(folder, "events.txt"), encoding="utf-8", errors="replace") as f:
        for line in f:
            p = line.rstrip("\n").split("\t", 4)
            if len(p) == 5:
                rows.append((int(p[0]), int(p[3]), p[4]))
    by_line = {r[0]: r for r in rows}
    out = []
    for line, stamp, text in rows:
        t = stamps.get(stamp)
        if t is None and text.startswith("SNAP"):
            m = LATER.search(text)
            if m:
                # taken at the start of a recording: just before its first stamped command
                start = int(m.group(1))
                for k in range(start, start + 4000):
                    r = by_line.get(k)
                    if r and r[1] in stamps:
                        t = stamps[r[1]] - 1
                        break
        if t is not None:
            out.append((t, line, text))
    out.sort()
    return out


def load_snaps(folder):
    rows = {}
    path = os.path.join(folder, "snaps.txt")
    with open(path, encoding="utf-8") as f:
        head = f.readline().rstrip("\n").split("\t")
        for line in f:
            r = dict(zip(head, line.rstrip("\n").split("\t")))
            if "texture" in r:
                rows.setdefault((r["texture"], int(r["n"]), int(r["slice"])), r)
    return rows


def load_index(path):
    """program hash -> {"r": set of table keys read, "w": set written}; None without an index."""
    tsv = os.path.join(path, "dataflow.tsv") if path else None
    if not tsv or not os.path.exists(tsv):
        return None
    idx = defaultdict(lambda: {"r": set(), "w": set()})
    with open(tsv, encoding="utf-8") as f:
        f.readline()
        for line in f:
            c = line.split("\t", 5)
            if len(c) < 5 or not c[3].startswith("t"):
                continue
            if c[2] in ("r", "rw"):
                idx[c[0]]["r"].add(c[3])
            if c[2] in ("w", "rw"):
                idx[c[0]]["w"].add(c[3])
    return idx


def uses(idx, program, slot, dword, mode):
    """Whether the index says `program` reads (mode r) or writes (w) table entry slot+dword."""
    if idx is None or program not in idx:
        return True
    keys = idx[program][mode]
    if f"t{slot}+{dword}" in keys:
        return True
    # an entry picked by a computed index from a base at or below it
    for k in keys:
        if k.endswith("+i"):
            s, d = k[1:-2].split("+")
            if int(s) == slot and int(d) <= dword:
                return True
    return False


class Command:
    def __init__(self, t, line, text):
        self.t, self.line, self.text = t, line, text
        self.kind = text.split(" ", 1)[0]
        m = SHADERS.search(text)
        self.shaders = m.group(1) if m else ""
        self.writes = {}  # texture -> (w, h) or None
        self.reads = {}  # texture -> (w, h) or None
        self.scissor = None
        head = text.split(" | ", 1)[0]
        tm = re.search(r"targets \[([^\]]*)\]", head)
        if tm:
            for x in TARGET.finditer(tm.group(1)):
                self.writes[x.group(1)] = (int(x.group(2)), int(x.group(3)))
        dm = re.search(r'depth Some\("(0x[0-9a-f]+) (\d+)x(\d+)', head)
        if dm and re.search(r"\[depth true write 1", head):
            self.writes[dm.group(1)] = (int(dm.group(2)), int(dm.group(3)))
        sm = SCISSOR.search(head)
        if sm:
            self.scissor = tuple(int(v) for v in sm.groups())
        self.entries = ENTRY.findall(text)

    def resolve(self, idx):
        for program, kind, slot, dword, what in self.entries:
            slot, dword = int(slot), int(dword)
            tex = re.search(r"of (0x[0-9a-f]+)", what)
            if not tex:
                continue
            size = re.search(r"(\d+)x(\d+)", what)
            dims = (int(size.group(1)), int(size.group(2))) if size else None
            if kind == "Srv" and uses(idx, program, slot, dword, "r"):
                self.reads[tex.group(1)] = dims
            if kind == "Uav":
                if uses(idx, program, slot, dword, "r"):
                    self.reads[tex.group(1)] = dims
                if uses(idx, program, slot, dword, "w"):
                    self.writes[tex.group(1)] = dims


def parse(folder, idx):
    stamps = load_stamps(folder)
    evs = load_events(folder, stamps)
    commands, snaps, uploads = [], defaultdict(list), defaultdict(list)
    for t, line, text in evs:
        m = SNAP.match(text)
        if m:
            snaps[m.group(1)].append((t, int(m.group(2)), int(m.group(3)), int(m.group(4)), int(m.group(5)), int(m.group(6))))
            continue
        m = COPY.match(text)
        if m:
            c = Command(t, line, text)
            c.kind = "copy"
            c.writes = {m.group(1): (int(m.group(2)), int(m.group(3)))}
            c.reads = {m.group(4): None}
            commands.append(c)
            continue
        m = ALIAS.match(text)
        if m:
            c = Command(t, line, text)
            c.kind = "alias-copy"
            c.writes, c.reads = {m.group(2): None}, {m.group(1): None}
            commands.append(c)
            continue
        m = UPLOAD.match(text)
        if m:
            uploads[m.group(1)].append(t)
            continue
        if text.startswith(("draw ", "indexed ", "indirect ", "mesh ", "dispatch ")):
            c = Command(t, line, text)
            c.resolve(idx)
            commands.append(c)
    for v in snaps.values():
        v.sort()
    return commands, snaps, uploads


def norm_rect(rect, w, h):
    x, y, rw, rh = rect
    return (x / w, y / h, (x + rw) / w, (y + rh) / h)


def same_screen(a, b):
    return a and b and abs(a[0] / a[1] - b[0] / b[1]) < 0.02


def region_stats(folder, row, nrect):
    """(crop image, mean rgb, non-black %) of a picture over a normalized rect."""
    if Image is None or row is None:
        return None, None, None
    try:
        im = Image.open(os.path.join(folder, row["file"])).convert("RGB")
    except OSError:
        return None, None, None
    w, h = im.size
    box = (int(nrect[0] * w), int(nrect[1] * h), max(int(nrect[2] * w), int(nrect[0] * w) + 1),
           max(int(nrect[3] * h), int(nrect[1] * h) + 1))
    crop = im.crop(box)
    px = list(crop.getdata())
    n = max(len(px), 1)
    mean = tuple(round(sum(p[k] for p in px) / n) for k in range(3))
    lit = round(100 * sum(1 for p in px if max(p) > 2) / n, 1)
    return crop, mean, lit


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("shot")
    ap.add_argument("--texture")
    ap.add_argument("--n", type=int)
    ap.add_argument("--rect")
    ap.add_argument("--depth", type=int, default=4)
    ap.add_argument("--fanout", type=int, default=8, help="most inputs followed per pass")
    ap.add_argument("--index", default=os.environ.get("VICTORY_DATAFLOW",
                                                     os.path.join(os.path.dirname(__file__), "..", "ext", "dataflow")))
    ap.add_argument("--out")
    ap.add_argument("--finals", action="store_true")
    a = ap.parse_args()
    folder = a.shot
    idx = load_index(a.index)
    commands, snaps, uploads = parse(folder, idx)
    rows = load_snaps(folder)
    present = max((c.t for c in commands), default=0)
    # the last pictures of the frame: candidates for the start
    finals = sorted(((v[-1][0], tex, v[-1]) for tex, v in snaps.items()), reverse=True)
    if a.finals or not a.texture:
        # the frame's own picture, not an overlay: full-size and mostly lit
        def lit(f):
            r = rows.get((f[1], f[2][1], f[2][2]))
            return float(r["not_black_percent"]) if r else 0.0
        def sharp(f):
            # variance of a Laplacian on a 640-px grey copy: blur/DOF/UI-background buffers score near 0
            r = rows.get((f[1], f[2][1], f[2][2]))
            if Image is None or r is None:
                return 0.0
            try:
                from PIL import ImageFilter, ImageStat
                im = Image.open(os.path.join(folder, r["file"])).convert("L")
                im = im.resize((1280, max(1, im.size[1] * 1280 // im.size[0])))
                lap = im.filter(ImageFilter.Kernel((3, 3), [0, 1, 0, 1, -4, 1, 0, 1, 0], 1, 128))
                return ImageStat.Stat(lap).var[0]
            except OSError:
                return 0.0
        big = [f for f in finals if f[2][3] >= 1280][:15]
        scores = {f[1]: (lit(f), sharp(f)) for f in big}
        top_sharp = max((v[1] for v in scores.values()), default=0.0)
        if a.finals:
            for t, tex, s in big:
                r = rows.get((tex, s[1], s[2]))
                li, sh = scores[tex]
                print(f"{tex} n {s[1]} {s[3]}x{s[4]} f{s[5]}  {r['file'] if r else '(no picture)'}  "
                      f"lit {li:.0f}%  sharpness {sh:.0f}")
            return
        # the frame's own picture: mostly lit, and as sharp as the sharpest candidate (within a factor 2);
        # among those, the last in card order
        good = [f for f in big if scores[f[1]][0] >= 50 and scores[f[1]][1] >= top_sharp / 2]
        big = good or [f for f in big if scores[f[1]][0] >= 50] or big
        if not big:
            sys.exit("no picture in the shot")
        a.texture, a.n = big[0][1], big[0][2][1]
    tsnaps = snaps.get(a.texture)
    if not tsnaps:
        sys.exit(f"no picture of {a.texture}")
    start = next((s for s in tsnaps if a.n is None or s[1] == a.n), tsnaps[-1])
    w, h = start[3], start[4]
    rect = tuple(int(v) for v in a.rect.split(",")) if a.rect else (0, 0, w, h)
    nrect = norm_rect(rect, w, h)
    out = a.out or os.path.join(folder, f"trace-{a.texture}-n{start[1]}")
    os.makedirs(out, exist_ok=True)
    print(f"index: {'yes' if idx else 'NO (every table entry counts)'}; {len(commands)} commands; "
          f"start {a.texture} n {start[1]} {w}x{h}, region {rect}")

    nodes, order = {}, []  # (texture, lo, hi) -> info

    def writers_of(tex, lo, hi, nr, dims):
        out = []
        for c in commands:
            if not (lo < c.t <= hi) or tex not in c.writes:
                continue
            if c.scissor and dims and c.kind != "dispatch":
                # the scissor, in the target's pixels, against the region
                x0, y0, x1, y1 = c.scissor
                rx0, ry0, rx1, ry1 = nr[0] * dims[0], nr[1] * dims[1], nr[2] * dims[0], nr[3] * dims[1]
                if x1 <= rx0 or rx1 <= x0 or y1 <= ry0 or ry1 <= y0:
                    continue
            out.append(c)
        return out

    def version(tex, t):
        """The content of `tex` a command at time t reads: (lo, hi, picture snap or None)."""
        lst = snaps.get(tex, [])
        before = [s for s in lst if s[0] < t]
        last = before[-1] if before else None
        lo = last[0] if last else -1
        if any(lo < c.t < t and tex in c.writes for c in commands):
            # written since its last picture: the next picture shows it if nothing writes in between
            after = [s for s in lst if s[0] >= t]
            pic = None
            if after and not any(t <= c.t < after[0][0] and tex in c.writes for c in commands):
                pic = after[0]
            return lo, t - 1, pic
        if last is None:
            return None
        i = lst.index(last)
        return (lst[i - 1][0] if i > 0 else -1), last[0], last

    def rank(u, udims, dims):
        sz = (udims[0] * udims[1]) if udims else 0
        return (0 if same_screen(dims, udims) else 1, -sz)

    def node(tex, ver, nr, dims, depth, parent):
        lo, hi, pic = ver
        key = (tex, lo, hi)
        if key in nodes:
            nodes[key]["parents"].add(parent)
            return key
        if pic:
            dims = (pic[3], pic[4])
        writers = writers_of(tex, lo, hi, nr, dims)
        info = {"tex": tex, "pic": pic, "dims": dims, "nrect": nr, "writers": writers, "inputs": {},
                "parents": {parent}, "depth": depth, "more": 0,
                "uploaded": any(lo < t <= hi for t in uploads.get(tex, []))}
        nodes[key] = info
        order.append(key)
        if depth >= a.depth:
            return key
        inputs = {}
        for c in writers:
            for u, udims in c.reads.items():
                if u != tex and u not in inputs:
                    inputs[u] = (udims, c)
        ranked = sorted(inputs.items(), key=lambda kv: rank(kv[0], kv[1][0], dims))
        for u, (udims, c) in ranked[: a.fanout]:
            v = version(u, c.t)
            if v is None:
                info["inputs"][u] = None
                continue
            udims2 = (v[2][3], v[2][4]) if v[2] else udims
            unr = nr if same_screen(dims, udims2) else (0.0, 0.0, 1.0, 1.0)
            info["inputs"][u] = node(u, v, unr, udims2, depth + 1, key)
        info["more"] = max(0, len(ranked) - a.fanout)
        return key

    i0 = tsnaps.index(start)
    node(a.texture, ((tsnaps[i0 - 1][0] if i0 else -1), start[0], start), nrect, (w, h), 0, None)

    # report: text and html, in walk order
    lines = []
    page = ["<html><head><meta charset='utf-8'><title>shot trace</title><style>body{font:12px monospace}"
            "img{border:1px solid #888;max-width:320px}td{vertical-align:top;padding:4px}</style></head><body>",
            f"<h3>{html.escape(folder)}: {a.texture} n {start[1]} region {rect}</h3><table>"]
    shot_frame = None
    try:
        with open(os.path.join(folder, "info.txt"), encoding="utf-8") as f:
            for line in f:
                if line.startswith("frame	"):
                    shot_frame = line.split("	")[1].strip()
    except OSError:
        pass
    for key in order:
        n = nodes[key]
        tex, pic = n["tex"], n["pic"]
        row = rows.get((tex, pic[1], pic[2])) if pic else None
        crop, mean, lit = region_stats(folder, row, n["nrect"])
        cname = None
        if crop is not None:
            cname = f"{tex}-n{pic[1]}.png"
            crop.save(os.path.join(out, cname))
        kinds = defaultdict(int)
        for c in n["writers"]:
            kinds[(c.kind, c.shaders)] += 1
        wtxt = "; ".join(f"{k} x{v} [{s}]" for (k, s), v in sorted(kinds.items(), key=lambda x: -x[1])[:6])
        if len(kinds) > 6:
            wtxt += f"; +{len(kinds) - 6} more shader sets"
        frame = f" (picture from frame {row['frame']})" if row and shot_frame and row.get("frame") != shot_frame else ""
        ins = []
        for u, k in n["inputs"].items():
            if k is None:
                ins.append(f"{u} (not written this frame: earlier frame or upload)")
            else:
                kp = nodes[k]["pic"]
                ins.append(f"{u} n{kp[1]}" if kp else f"{u} (no picture)")
        if n.get("more"):
            ins.append(f"+{n['more']} more inputs (--fanout)")
        ind = "  " * n["depth"]
        d = n["dims"]
        name = f"{tex} n{pic[1]}" if pic else f"{tex} (no picture)"
        size = f"{d[0]}x{d[1]}" if d else "?"
        fmt = f" f{pic[5]}" if pic else ""
        # the picture's place among this texture's pictures in card order (n is recording order)
        order_txt = ""
        if pic:
            seq = [x[1] for x in snaps.get(tex, [])]
            if seq != sorted(seq):
                order_txt = f" [card order of {tex}'s pictures: {' '.join('n%d' % k for k in seq)}]"
        lines.append(f"{ind}{name} {size}{fmt}  region mean {mean} lit {lit}%{frame}{order_txt}")
        lines.append(f"{ind}  picture {row['file'] if row else '(none)'}")
        lines.append(f"{ind}  written by {len(n['writers'])} commands: {wtxt or '(none in the region)'}"
                     + ("; also a texture upload" if n["uploaded"] else ""))
        if ins:
            lines.append(f"{ind}  reads {', '.join(ins)}")
        page.append("<tr><td>" + ("&nbsp;" * 4 * n["depth"]) + f"<b>{html.escape(name)}</b> {size}{fmt}"
                    f"<br>region mean {mean}, lit {lit}%{html.escape(frame)}<br>"
                    f"{len(n['writers'])} writers: {html.escape(wtxt)}<br>reads: {html.escape(', '.join(ins))}</td><td>"
                    + (f"<img src='{cname}'>" if cname else "") + "</td><td>"
                    + (f"<a href='{html.escape(os.path.relpath(os.path.join(folder, row['file']), out))}'>full</a>"
                       if row else "") + "</td></tr>")
    page.append("</table></body></html>")
    with open(os.path.join(out, "index.html"), "w", encoding="utf-8") as f:
        f.write("\n".join(page))
    with open(os.path.join(out, "trace.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    print(f"{len(nodes)} pictures in the chain; report: {os.path.join(out, 'index.html')}")


if __name__ == "__main__":
    main()
