import sys, struct, pefile, capstone
EXE = r"%USERPROFILE%\gta\ext\victory_game\game_scarlett_master.exe"
pe = pefile.PE(EXE, fast_load=True)
data = open(EXE, "rb").read()
try:
    import blake3
    print("blake3", blake3.blake3(data).hexdigest())
except ImportError:
    print("no blake3 module")
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)

def rd(rva, n):
    off = pe.get_offset_from_rva(rva)
    return data[off:off + n]

def dis(rva, n, title=""):
    print(f"--- {title} +{rva:#x}")
    for i in md.disasm(rd(rva, n), rva):
        print(f"  {i.address:#x}: {i.bytes.hex():<24} {i.mnemonic} {i.op_str}")

args = sys.argv[1:]
i = 0
while i < len(args):
    a = args[i]
    if a == "-q":  # qwords
        rva = int(args[i + 1], 16); n = int(args[i + 2], 0); i += 3
        vals = struct.unpack(f"<{n}Q", rd(rva, 8 * n))
        print(f"--- qwords +{rva:#x}: " + " ".join(f"{v:#x}({v >> 20}MB)" for v in vals))
        continue
    if a == "-f":
        rva = int(args[i + 1], 16); i += 2
        print(f"--- float +{rva:#x}: {struct.unpack('<f', rd(rva, 4))[0]}")
        continue
    if a == "-x":
        rva = int(args[i + 1], 16); n = int(args[i + 2], 0); i += 3
        print(f"--- bytes +{rva:#x}: {rd(rva, n).hex()}")
        continue
    rva = int(a, 16); n = int(args[i + 1], 0); i += 2
    dis(rva, n)
