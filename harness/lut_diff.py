"""lut_diff: two capsules of the same passes (smooth vs latched run), dispatch by dispatch (OWNER: port).

  python harness/lut_diff.py <capsule A dir> <capsule B dir>

For each capsule: its dispatches in order (pipeline, groups), and for each the textures read back before and
after it (textures.jsonl: size/format; events.jsonl "texture": the hashes of the pieces). The two lists are
aligned by order and pipeline; printed: per dispatch whether each texture's before / after state is the same in
both (same piece hashes = same bytes), and the first dispatch where a state differs. The written textures of the
LUT builders are the 33^3 / 64^3 colour tables the grading pass (312:16) samples.
"""
import json
import os
import sys


def load(d):
    tex = {}
    for line in open(os.path.join(d, "textures.jsonl"), encoding="utf-8", errors="replace"):
        o = json.loads(line)
        tex[(o["seq"], o["copy"])] = f'{o["width"]}x{o["height"]}x{o["depth_or_array"]} f{o["format"]}' + (" uav" if o["uav"] else "")
    dispatches, states = [], {}
    for line in open(os.path.join(d, "events.jsonl"), encoding="utf-8", errors="replace"):
        o = json.loads(line)
        if o.get("type") == "dispatch":
            dispatches.append((o["seq"], o["pipeline"], tuple(o.get("groups") or [])))
        elif o.get("type") == "texture":
            key = (o["dispatch"], o["texture"], o["before"])
            states[key] = tuple(o.get("piece_hashes") or [])
    return dispatches, states, tex


def main():
    a, b = sys.argv[1], sys.argv[2]
    da, sa, ta = load(a)
    db, sb, tb = load(b)
    print(f"A {os.path.basename(a)}: {len(da)} dispatches; B {os.path.basename(b)}: {len(db)} dispatches")
    first = None
    for i, ((qa, pa, ga), (qb, pb, gb)) in enumerate(zip(da, db)):
        if pa != pb:
            print(f"  #{i}: pipelines differ ({pa} vs {pb}); alignment stops")
            break
        keys_a = sorted(k for k in sa if k[0] == qa)
        keys_b = sorted(k for k in sb if k[0] == qb)
        line = []
        for ka, kb in zip(keys_a, keys_b):
            what = ta.get((qa, ka[1]), "?")
            same = sa[ka] == sb[kb]
            line.append(f"{'before' if ka[2] else 'after'} {what}: {'same' if same else 'DIFFERS'}")
            if not same and first is None:
                first = (i, pa, "before" if ka[2] else "after", what)
        print(f"  #{i} {pa} groups {list(ga)}: " + ("; ".join(line) if line else "no texture states"))
    print("first difference:", first if first else "none (every texture state the same)")


if __name__ == "__main__":
    main()
