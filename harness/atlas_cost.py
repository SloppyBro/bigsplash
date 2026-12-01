"""GPU cost map of a frame shot (dataflow lane, ARCH_V2 leap 6).

usage: python atlas_cost.py <shot folder> [--out <dir>]
Per command: card time from its stamp to the next stamp in the same recording (list): includes waits inside the list,
so a command that waits on an earlier submission looks expensive. Commands are grouped by their main program (compute,
else pixel, else mesh/vertex) and its role (atlas_names.json). Layer work (SYNC/CHECK/PRELUDE/SNAP) is reported apart.
Writes cost.json and prints the ranked tables.
"""
import argparse, collections, json, os, re

HERE = os.path.dirname(os.path.abspath(__file__))
PROG = re.compile(r"(vertex|pixel|mesh|compute|amplification) ([0-9a-f]{16})")
COMMANDS = ("dispatch", "indirect", "draw", "indexed", "mesh", "copy", "alias")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("shot")
    ap.add_argument("--out")
    a = ap.parse_args()
    st = {}
    for l in open(os.path.join(a.shot, "stamps.txt")):
        p = l.split("\t")
        if len(p) == 2 and p[0].isdigit():
            st[int(p[0])] = int(p[1])
    ev = []
    for l in open(os.path.join(a.shot, "events.txt"), encoding="utf-8", errors="replace"):
        p = l.rstrip("\n").split("\t", 4)
        if len(p) == 5:
            ev.append((int(p[0]), p[1], int(p[3]), p[4]))
    bylist = collections.defaultdict(list)
    for n, lst, s, t in ev:
        if s in st and not t.startswith("LIST BEGINS"):
            bylist[lst].append((st[s], n, t))
    dur = {}
    for v in bylist.values():
        v.sort()
        for i in range(len(v) - 1):
            dur[v[i][1]] = v[i + 1][0] - v[i][0]
    names = json.load(open(os.path.join(HERE, "atlas_names.json"), encoding="utf-8"))
    progs = names.get("programs", {})
    manual = names.get("manual", {})

    def role_of(h):
        for k, v in manual.items():
            if h.startswith(k):
                return v.split(":")[0]
        return progs.get(h, {}).get("role", "unnamed")

    per_prog = collections.defaultdict(lambda: [0, 0])
    per_role = collections.defaultdict(lambda: [0, 0])
    layer = collections.Counter()
    for n, lst, s, t in ev:
        d = dur.get(n)
        if d is None:
            continue
        kind = t.split(" ")[0]
        if kind not in COMMANDS:
            layer[kind] += d
            continue
        found = dict((k, h) for k, h in PROG.findall(t.split(" | ")[0]))
        main = found.get("compute") or found.get("pixel") or found.get("mesh") or found.get("vertex") or kind
        per_prog[main][0] += d
        per_prog[main][1] += 1
        r = role_of(main) if main in progs or any(main.startswith(k) for k in manual) else kind
        per_role[r][0] += d
        per_role[r][1] += 1
    total = sum(v[0] for v in per_prog.values())
    out = {"commands_ms": total / 1e6, "layer_ms": {k: v / 1e6 for k, v in layer.items()},
           "roles": {r: {"ms": v[0] / 1e6, "commands": v[1]} for r, v in per_role.items()},
           "programs": {h: {"ms": v[0] / 1e6, "commands": v[1], "name": progs.get(h, {}).get("name"),
                            "role": role_of(h)} for h, v in per_prog.items()}}
    if a.out:
        os.makedirs(a.out, exist_ok=True)
        json.dump(out, open(os.path.join(a.out, "cost.json"), "w"), indent=1)
    print(f"commands {total / 1e6:.1f} ms (in-list deltas); layer: " +
          ", ".join(f"{k} {v / 1e6:.1f} ms" for k, v in layer.most_common()))
    print("\nrole | ms | commands")
    for r, v in sorted(per_role.items(), key=lambda x: -x[1][0])[:25]:
        print(f"{r} | {v[0] / 1e6:.2f} | {v[1]}")
    print("\nprogram | name | role | ms | commands")
    for h, v in sorted(per_prog.items(), key=lambda x: -x[1][0])[:40]:
        print(f"{h[:8]} | {str(progs.get(h, {}).get('name'))[:48]} | {role_of(h)} | {v[0] / 1e6:.2f} | {v[1]}")


if __name__ == "__main__":
    main()
