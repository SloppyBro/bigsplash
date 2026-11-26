"""Fill in the `words:` lines of crates/wave_interp/tests/vectors.txt.

Each case's `asm:` block (plus an appended `s_endpgm`) is assembled with the LLVM AMDGPU
assembler embedded in rustc (see amdgpu_asm.py) for gfx1030/wave64; the resulting words replace
any existing `words:` lines of that case. Usage: python tools/fill_vectors.py [vectors.txt]
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import amdgpu_asm  # noqa: E402

DEFAULT = os.path.join(os.path.dirname(__file__), "..", "crates", "wave_interp", "tests", "vectors.txt")


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else DEFAULT
    lines = open(path).read().split("\n")
    out = []
    failed = False
    i = 0
    while i < len(lines):
        line = lines[i]
        if line.startswith("words:"):
            i += 1
            continue
        out.append(line)
        if line.strip() == "asm:":
            body = []
            i += 1
            while i < len(lines) and (lines[i].startswith(" ") or lines[i].rstrip().endswith(":") and not lines[i].startswith(("expect", "words", "source", "launch", "user", "mem"))):
                body.append(lines[i])
                out.append(lines[i])
                i += 1
            try:
                words = amdgpu_asm.assemble("\n".join(body) + "\n  s_endpgm\n")
            except RuntimeError as e:
                name = next(l for l in reversed(out) if l.startswith("== "))
                errs = [l for l in str(e).split("\n") if "error" in l or l.strip().startswith(("|", "^"))]
                print(name, "\n".join(errs[:12]), file=sys.stderr)
                failed = True
                continue
            while words and words[-1] == 0xBF9F0000:
                words.pop()
            for k in range(0, len(words), 8):
                out.append("words: " + " ".join("0x%08x" % w for w in words[k:k + 8]))
            continue
        i += 1
    open(path, "w", newline="\n").write("\n".join(out))
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
