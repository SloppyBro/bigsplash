"""Assemble GFX10.3 (gfx1030) assembly with the LLVM AMDGPU assembler embedded in rustc.

No llvm-mc is required: the text is wrapped in a `global_asm!` of a `#![no_core]` crate and
compiled with `rustc --target amdgcn-amd-amdhsa -C target-cpu=gfx1030 --emit obj`
(RUSTC_BOOTSTRAP=1 enables the unstable asm features for that target). The .text section of the
resulting ELF object is printed as little-endian 32-bit words.

Usage: python tools/amdgpu_asm.py <file.s>      (prints one hex word per line)
"""
import os
import struct
import subprocess
import sys
import tempfile

PRELUDE = """#![feature(no_core, rustc_attrs, decl_macro, asm_experimental_arch)]
#![no_core]
#[rustc_builtin_macro]
pub macro global_asm("assembly template", $(operands,)* $(options($(option),*))?) { }
"""


def assemble(text: str) -> list[int]:
    body = ".text\n.globl kern\nkern:\n" + text + "\n"
    with tempfile.TemporaryDirectory() as d:
        src = os.path.join(d, "a.rs")
        obj = os.path.join(d, "a.o")
        with open(src, "w") as f:
            f.write(PRELUDE + "global_asm!(" + rust_str(body) + ");\n")
        env = dict(os.environ, RUSTC_BOOTSTRAP="1")
        p = subprocess.run(["rustc", "--target", "amdgcn-amd-amdhsa", "-C", "target-cpu=gfx1030",
                            "-C", "target-feature=+wavefrontsize64",
                            "--crate-type", "lib", "--emit", "obj", "-A", "internal_features",
                            "-o", obj, src], env=env,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if p.returncode != 0:
            raise RuntimeError(p.stderr)
        data = open(obj, "rb").read()
    return text_words(data)


def rust_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def text_words(elf: bytes) -> list[int]:
    shoff = struct.unpack_from("<Q", elf, 0x28)[0]
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", elf, 0x3A)
    def sh(i):
        return struct.unpack_from("<IIQQQQIIQQ", elf, shoff + i * shentsize)
    stroff = sh(shstrndx)[4]
    for i in range(shnum):
        name, _, _, _, off, size, *_ = sh(i)
        end = elf.index(b"\0", stroff + name)
        if elf[stroff + name:end] == b".text":
            return list(struct.unpack_from("<%dI" % (size // 4), elf, off))
    raise SystemExit("no .text section")


if __name__ == "__main__":
    words = assemble(open(sys.argv[1]).read())
    # Drop the s_code_end padding LLVM appends.
    while words and words[-1] == 0xBF9F0000:
        words.pop()
    for w in words:
        print("0x%08x" % w)
