# Effort: RT walker blow-ups (the main stutter, 1 Dec, open)

Symptom: in some runs walkers take 50-915 ms/f for 10-60 s (Series X mostly; whole runs 58-74 ms/f instead of ~50).

## Measured

- `VICTORY_LIMIT_COUNT`: walker lanes stopped at the 4,096-iteration limit: 0-12/f calm, 1,300-21,700/f in
  blow-ups. Builder lanes at the limit: 0. The walks really run to the limit.
- `VICTORY_LIMIT_SAMPLES` (diagnostic, slows walkers ~5x): limit samples stand on zeros inside runtime-built
  structures (named "updated in place" ~1,450, "copied to" ~720, TLAS build ~215 of ~5k), or at uncommitted
  addresses that are 2-4x those structures' addresses (/2: 421, /3: 179, /4: 16 of ~760). Never in packed structures.
- Bursts of same-address packed-structure replacements (24-73 per 10 s vs 0-17) precede the first blow-up (2/2 runs).
- No-copy reads past the 2048 fault cap track blow-ups (77-285/f vs 0-27) but are a co-symptom: rln1 blew up with
  ~1 uncommitted page/f left.

## Tried

| Hypothesis | Test | Result |
|---|---|---|
| async capture (no drains) causes it | drain vs no-drain runs | not tied: bvq1 blew up with drains |
| memory pressure from missing drains | VRAM in blow-up vs calm | same 14.2-14.3 GB |
| builder index-ring stale read | UAV-ordered GPU peeks (bvw1) | our first peek raced; updates legal |
| RT memory missing at call | `VICTORY_RT_LAND` (rla1) | 0-17 placed vs 700-1,600 present; no change |
| VIctory-NVIDIA 49269a79 (keep pages of replaced packed structures) | `VICTORY_PACKED_KEEP` (rpk1) | sharp blow-up gone, walkers raised for 2 min, run worse; undecided |
| replaced bytes landed late | `VICTORY_LAND_STAGE` (rlo1) | real order bug, fixed; not the cause |
| base added twice to a node pointer | code reading (builder, refits, TLAS, walker) | address math matches hardware; 32-bit child pointers can't hold such addresses |
| compaction copy reads a different host copy | builder DLL Copy path | one dispatch, same directory; ruled out |

## Open lead

The bad BLAS addresses likely come from the TLAS instance descs as the GPU reads them: in bfz1 f1224 the CPU-side
descs were valid while 190fbf0e read 50 pages/f at uncommitted addresses. The desc table sits in an upload ring the
game rewrites per frame. Next: compare the descs the card copy holds at each TLAS build with game memory at
submission; if they differ, find why the refresh missed the write. Branches: `local/landorder` c8acb31e,
`local/limits12` e79327a1. Notes: `harness/lanes/hwrt.md`.
