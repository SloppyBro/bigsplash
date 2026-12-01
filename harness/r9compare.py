"""r9compare: R9G9B9E5 alias copies vs their R32_UINT sources at given texels (port, 2026-11-26).
  python harness/r9compare.py <dir of `replay --images --raw` output>"""
import glob, os, struct, sys

d = sys.argv[1]
POINTS = {"note 1640,660": (2187, 880), "note 1600,720": (2133, 960), "note 1720,840": (2293, 1120), "control 1500,250": (2000, 333)}

def raw(rid):
    f = glob.glob(os.path.join(d, f"{rid:05d}.0_*_f*_*x*x*.bin"))
    if not f:
        return None, None
    dims = f[0].rsplit("_", 1)[1].split(".")[0].split("x")
    w, h = int(dims[0]), int(dims[1])
    data = open(f[0], "rb").read()
    return (data, w, len(data) // (w * h)), w


def value(t, x, y):
    data, w, bpt = t
    at = (y * w + x) * bpt
    if bpt == 8:   # a 16-bit float RGBA stand-in
        return "f16", struct.unpack_from("<4e", data, at)
    u = struct.unpack_from("<I", data, at)[0]
    return f"{u:#010x}", tuple(round(v, 4) for v in r9(u))

def r9(u):   # DXGI R9G9B9E5_SHAREDEXP: 9-bit mantissas, 5-bit exponent (bias 15, mantissa / 512)
    e = (u >> 27) & 31
    s = 2.0 ** (e - 15 - 9)
    return (u & 511) * s, ((u >> 9) & 511) * s, ((u >> 18) & 511) * s

for name, (x, y) in POINTS.items():
    print(name, f"at {x},{y}")
    for alias, src in ((1694, 1695), (1675, 1676)):
        a, _ = raw(alias); b, _ = raw(src)
        if a is None or b is None:
            print(f"  r{alias}/r{src}: missing dump"); continue
        ka, va = value(a, x, y); kb, vb = value(b, x, y)
        print(f"  r{alias} (f67, {a[2]} B/texel) {ka} -> {va} | r{src} (f42 as R9G9B9E5) {kb} -> {vb}")
