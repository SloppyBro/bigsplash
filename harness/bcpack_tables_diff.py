"""Local only (never in the repo): compare BCPack constant tables in VIctory's bcpack-tables.bin layout (128 x 9
u16 model frequencies, rank tables 256+64+256+64+64 B, 512 u16 BC7 control words, then 255 dictionary entries per
format: BC1 6+16 B, BC3 8+32 B, BC4 2+16 B, BC5 4+32 B, BC6H u8 + 12 u16 + u8 + 16 i16, BC7 u16 + 24 u16 + 2 u8 + 32
i16, little-endian) with our calibrated history (bcpack_history_all/bc7.json, bc6h.json).

Dictionary entry j is what a reference d = j + 1 blocks before the chunk's first block reads; our history entry
k = 256 - d (bcpack.cpp: hist[256 + i - de]) -> k = 255 - j.

usage: python bcpack_tables_diff.py <tables.bin> <history dir>
"""
import json
import struct
import sys

MODELS, BUCKETS, DICT = 128, 9, 255


def parse(path):
    b = open(path, 'rb').read()
    o = 0

    def take(n):
        nonlocal o
        v = b[o:o + n]
        o += n
        return v
    take(MODELS * BUCKETS * 2)
    take(256 + 64 + 256 + 64 + 64)
    take(512 * 2)
    plain = {}
    for name, ep, ix in [('bc1', 6, 16), ('bc3', 8, 32), ('bc4', 2, 16), ('bc5', 4, 32)]:
        plain[name] = [(list(take(ep)), list(take(ix))) for _ in range(DICT)]
    bc6 = []
    for _ in range(DICT):
        take(1)
        e = struct.unpack('<12H', take(24))
        mode = take(1)[0]
        ix = struct.unpack('<16h', take(32))
        bc6.append(([list(e[q * 3:q * 3 + 3]) for q in range(4)], mode, list(ix)))
    bc7 = []
    for _ in range(DICT):
        ctrl = struct.unpack('<H', take(2))[0]
        rows = struct.unpack('<24H', take(48))
        bits = list(take(2))
        ix = struct.unpack('<32h', take(64))
        bc7.append((ctrl, [list(rows[r * 8:r * 8 + 8]) for r in range(3)], bits, [list(ix[:16]), list(ix[16:])]))
    assert o == len(b), (o, len(b))
    return plain, bc6, bc7


def bc7_ours_from_dict(entry):
    """(endpoints[24] 8-bit left-aligned, indices[32] 4-bit left-aligned) in our slot order: sub*8 + e*4 + c (c = R G
    B A); rows the reference lacks repeat row 0 (VIctory: rows past the reference's subset count build on its first)."""
    ctrl, rows, bits, ix = entry
    subsets = (ctrl & 0xff) >> 6
    ep = [0] * 24
    for sub in range(3):
        r = rows[sub] if sub < max(1, subsets) else rows[0]
        for e in range(2):
            for c in range(4):
                ep[sub * 8 + e * 4 + c] = r[c * 2 + e] >> 8
    out_ix = [0] * 32
    for st in range(2):
        b_ = bits[st]
        for p in range(16):
            v = ix[st][p] & ((1 << b_) - 1) if b_ else 0
            out_ix[st * 16 + p] = (v << (4 - b_)) & 0xF if 0 < b_ <= 4 else 0
    return ep, out_ix, subsets, bits


def main():
    plain, bc6, bc7 = parse(sys.argv[1])
    h7 = json.load(open(sys.argv[2] + '/bc7.json'))
    E, EB, EC = h7['historyEndpoints'], h7['historyEndpointBits'], h7['historyEndpointConfirmedBits']
    I, IB = h7['historyIndices'], h7['historyIndexBits']
    stats = dict(ep_slots_known=0, ep_slots_agree=0, ep_slots_conf=0, ep_conf_agree=0, ix_known=0, ix_agree=0,
                 entries_with_any_known=0, entries_fully_unknown=0)
    bad = []
    for j in range(DICT):
        k = 255 - j
        ep, ix, subsets, bits = bc7_ours_from_dict(bc7[j])
        anyk = False
        for s in range(24):
            d = EB[k][s]
            if d:
                anyk = True
                stats['ep_slots_known'] += 1
                m = (0xFF << (8 - d)) & 0xFF
                ok = (E[k][s] & m) == (ep[s] & m)
                stats['ep_slots_agree'] += ok
                if EC[k][s]:
                    stats['ep_slots_conf'] += 1
                    mc = (0xFF << (8 - EC[k][s])) & 0xFF
                    stats['ep_conf_agree'] += (E[k][s] & mc) == (ep[s] & mc)
                if not ok and len(bad) < 12:
                    bad.append((k, s, E[k][s], ep[s], d, subsets))
        for s in range(32):
            d = IB[k][s]
            if d:
                anyk = True
                stats['ix_known'] += 1
                m = (0xF << (4 - d)) & 0xF
                stats['ix_agree'] += (I[k][s] & m) == (ix[s] & m)
        stats['entries_with_any_known' if anyk else 'entries_fully_unknown'] += 1
    print('BC7 dictionary vs our calibrated history:')
    for kk, v in stats.items():
        print(f'  {kk}: {v}')
    print('  first endpoint disagreements (entry, slot, ours, theirs, our known bits, their subsets):')
    for x in bad:
        print('   ', x)
    # How many dictionary entries have endpoint slots our calibration does not know at all.
    unknown_slots = sum(1 for j in range(DICT) for s in range(24) if EB[255 - j][s] == 0)
    print(f'  endpoint slots unknown to our calibration: {unknown_slots} of {DICT * 24}')
    h6 = json.load(open(sys.argv[2] + '/bc6h.json'))
    eh = h6.get('endpointHistory')
    if isinstance(eh, list):
        agree = known = 0
        for j in range(DICT):
            k = 255 - j
            ours = eh[k]
            theirs = bc6[j][0]  # [ep][rgb]
            for ch in range(3):
                for q in range(4):
                    if ours[ch][q]:
                        known += 1
                        agree += ours[ch][q] == theirs[q][ch]
        print(f'BC6H endpoints: {agree}/{known} non-zero calibrated values equal the dictionary (raw compare)')


if __name__ == '__main__':
    main()
