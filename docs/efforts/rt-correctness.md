# Effort: correct ray tracing (26 Nov - 1 Dec)

Goal: the game's own RT (translated builder + walkers, emulated intersect) producing the console picture.

| Symptom | Mechanism | Fix (switch, build) | Evidence |
|---|---|---|---|
| violet miss shading, purple notes (RT effectively off) | builder translation gaps | builder fixes + hit counter | play-rt2/3 |
| black rooms | hit allocator lost first hits | `PAIRED_FIRST` | hits 1,770 -> 3,703 |
| freeze on first RT load, user-save crash | no room for structures | `VICTORY_ARENAS_MB=2048` | play-rt2+ |
| random ~100 ms runs | CPU run-ahead: fills waited late | `PLACED_ORDER=1`, `PLACED_FILLS=1` | play-rt4/5 |
| garbage BLAS headers on dynamic structures | compacted size read before the GPU wrote it | `BVH_SIZE_ANSWER` (VIctory-NVIDIA #718) | builder faults -70 %, ~25 fps on S |
| overbright runs with no RT | RT heap placed above 2^37 (our directory reach) | `XMEM_RT_LOW` (play-rt8) | 2/10 -> 0 overbright |
| Series X: no RT at all, 2x bright, purple eyes | X's 24 GiB heaps above 2^37; first fix pushed two pools out | one reserved block below 2^37 per console (4e80e589, play-rt11x) | packed counts match S; office luma 1.97 -> 1.05 |
| rainbow face noise (mitigated) | walkers read stale bindings | walker rebind `TEX_REBIND` | 0/12 rainbow; root cause unknown (band-aid) |
| replaced packed structure bytes one submission late | `land()` ran after the submission's refresh, later refreshes deduplicated | `VICTORY_LAND_STAGE` (c8ad9aa3, not shipped) | 0 late bytes; blow-ups unchanged |

Ruled out along the way: VIctory-NVIDIA rebase (not faster or more correct, 29 Nov); raising the fault cap for every
page (stale CPU copies overwrite card writes); landing RT memory at call time (`VICTORY_RT_LAND`: 700-1,600 pages/f
already present, blow-ups stayed).

Open: walker blow-ups ([rt-stutter.md](rt-stutter.md)); the rebind band-aid; the 2^37 reach.
