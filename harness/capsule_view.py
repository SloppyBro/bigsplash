"""HTML view of a capsule (G1 viewer), local only: python harness/capsule_view.py <capsule> [check dir] [out.html]

One page: every frame label and dispatch in capture order, with pipeline, groups or indirect
args, DispatchX flags, root views, table descriptors, textures, after events, and (given the
capsule_check.sh / capsule_replay output dir) the card and interp verdicts; the first
divergent dispatch is marked. Click a row for its bindings, heap slots and textures.
Writes <capsule>/view.html by default. Never publish it: capsules hold title data.
"""
import html
import json
import os
import re
import sys


def load(path):
    out = []
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if line:
                    try:
                        out.append(json.loads(line))
                    except ValueError:
                        pass
    return out


def main():
    cap = sys.argv[1]
    check = sys.argv[2] if len(sys.argv) > 2 else None
    dest = sys.argv[3] if len(sys.argv) > 3 else os.path.join(cap, "view.html")
    events = load(os.path.join(cap, "events.jsonl"))
    bindings = {b["seq"]: b for b in load(os.path.join(cap, "host_bindings.jsonl"))}
    textures = {}
    for t in load(os.path.join(cap, "textures.jsonl")):
        textures.setdefault(t["seq"], []).append(t)
    pipelines = {e["hash"]: e for e in events if e.get("type") == "pipeline"}
    afters, heap = {}, []
    for e in events:
        if e.get("type") == "after":
            afters.setdefault(e["dispatch"], []).append(e)
    verdicts = {}
    if check and os.path.isdir(check):
        summary = os.path.join(check, "summary.txt")
        report = os.path.join(check, "report.txt")
        for path in (summary, report):
            if os.path.exists(path):
                for line in open(path, encoding="utf-8"):
                    m = re.match(r"seq (\d+) (.*)", line)
                    if m:
                        verdicts[int(m.group(1))] = m.group(2)

    def bad(v):
        return bool(re.search(r"[1-9]\d* differ|failed|differs", v or ""))

    rows, first, counts = [], None, {"dispatch": 0, "after": 0, "copy": 0, "merge": 0}
    for e in events:
        t = e.get("type")
        if t in counts:
            counts[t] += 1
        if t == "heap_slot":
            heap.append(e)
        if t == "label":
            rows.append(f'<tr class="label"><td colspan="8">{html.escape(e["text"])}</td></tr>')
            continue
        if t != "dispatch":
            continue
        s = e["seq"]
        b = bindings.get(s, {})
        groups = e.get("groups")
        how = f"{groups}" if groups else f"indirect at {b.get('indirect_at', 0):#x}"
        dx = ""
        if "dispatch_x" in b:
            dx = f"{b['dispatch_x']} flags {b['dispatch_x_flags']:#x}" + (" threads" if b.get("threads") else "")
        v = verdicts.get(s, "")
        cls = "bad" if bad(v) else ""
        if cls and first is None:
            first = s
            cls += " first"
        p = pipelines.get(e["pipeline"], {})
        tex = textures.get(s, [])
        detail = {
            "pipeline": {k: p.get(k) for k in ("hash", "wave", "launch")},
            "user_data": e.get("user_data"),
            "root_views": e.get("root_views"),
            "bindings": b.get("params"),
            "afters": [{"copy": hex(a["copy"]), "pieces": len(a["piece_hashes"])} for a in afters.get(s, [])],
            "textures": tex,
        }
        rows.append(
            f'<tr class="{cls}" onclick="t(this)"><td>{s}</td><td>{html.escape(e["pipeline"])}</td>'
            f"<td>{html.escape(how)}</td><td>{html.escape(dx)}</td><td>{len(e.get('root_views') or [])}</td>"
            f"<td>{len(tex)}</td><td>{len(afters.get(s, []))}</td><td>{html.escape(v)}</td></tr>"
            f'<tr class="detail"><td colspan="8"><pre>{html.escape(json.dumps(detail, indent=1))}</pre></td></tr>'
        )
    heap_rows = "".join(
        f"<tr><td>{h['seq']}</td><td>{h['heap']}</td><td>{h['slot']}</td><td>{h['title_va']:#x}</td><td>{html.escape(h['kind'][:160])}</td></tr>"
        for h in heap
    )
    page = f"""<!DOCTYPE html><html><head><meta charset="utf-8"><title>capsule {html.escape(os.path.basename(cap.rstrip('/\\\\')))}</title>
<style>
body{{font:13px system-ui,sans-serif;margin:16px;color:#1d1d1f;background:#fafafa}}
table{{border-collapse:collapse;width:100%;background:#fff}}
td,th{{border-bottom:1px solid #e3e3e3;padding:3px 6px;text-align:left;vertical-align:top}}
th{{position:sticky;top:0;background:#f0f0f0}}
tr.label td{{background:#eef3fb;font-weight:600}}
tr.bad td{{background:#fdecea}} tr.first td{{outline:2px solid #c62828}}
tr.detail{{display:none}} tr.detail.open{{display:table-row}} pre{{margin:0;font-size:11px;white-space:pre-wrap}}
tr[onclick]{{cursor:pointer}} h2{{margin-top:24px}}
</style></head><body>
<h1>Capsule {html.escape(cap)}</h1>
<p>{counts['dispatch']} dispatches, {counts['copy']} copies, {counts['merge']} merges, {counts['after']} after events.
First divergent dispatch: <b>{first if first is not None else 'none'}</b>{'' if verdicts else ' (no check results given)'}.</p>
<table><tr><th>seq</th><th>pipeline</th><th>groups</th><th>DispatchX</th><th>root views</th><th>textures</th><th>afters</th><th>verdict</th></tr>
{''.join(rows)}</table>
<h2>Heap slots</h2><table><tr><th>seq</th><th>root slot</th><th>dword</th><th>title address</th><th>descriptor</th></tr>{heap_rows}</table>
<script>function t(r){{r.nextElementSibling.classList.toggle('open')}}</script>
</body></html>"""
    with open(dest, "w", encoding="utf-8") as f:
        f.write(page)
    print(f"{dest}: {counts['dispatch']} dispatches, first divergent {first}")


if __name__ == "__main__":
    main()
