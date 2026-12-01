# Effort: the memory model (speed lever, mostly not built)

## Sizing (play-rt11, S, ~43 ms/f)

~21 of ~24 ms prep is memory work. Max gains per idea: game buffers mapped in place ~10 ms/f; GPU-written data kept
on the card 5-8; write tracking only where the card holds copies 3-6; aliases keyed by physical page 0.3-1
(correctness). Table: [../architecture/memory.md](../architecture/memory.md).

## Hypotheses tested and rejected

| Hypothesis | Test | Result |
|---|---|---|
| stale alias copies explain the post-load builder faults | header bytes in title memory vs card copy vs pool page (xmh1) | identical in 2,413-3,291 of ~2,500-3,300 faults per window |
| page mappings applied out of queue order cause the faults | copy-queue state at each mapping call | all 32,768 batches on the copy queue, none behind an unpassed wait |
| sweep frees only with nothing in flight (memory pressure) | code + VRAM | `retire()` already waits on fences; VRAM equal in calm and blow-up |
| our refresh delays streaming textures | latency from title mapping to card copy (xmt1) | 1-2 frames; the delay is when the title maps pages / picks detail |
| VIctory-NVIDIA #3838 copy-back by memory class | upstream history | reverted the same day: faces pulled to a point (6 issues), +1 fps |

## Design for "GPU-written data stays on the card" (not built)

A GPU-written 64 KiB block stays on the card; title views of it go no-access; the first touch (title fault, kernel
write hook, our refresh) waits for that block's own flight and lands it through a side view; blocks touched between
GPU writes go back to eager landing. Same shape as VIctory-NVIDIA #4526 (open). Hard limit: ~2/3 of landed pieces sit
in the title's private write-combined allocations with no second view (Mangrove fork: 59 %), so lazy landing reaches
about a third until that is solved.

## Built and shipped from this effort

Async capture read-back (harness honesty), console frame pacing, no-drain sweep, refusals that wait
([frame-pacing.md](frame-pacing.md)). Built, not shipped: CBV runs ([descriptors.md](descriptors.md)), placed readers
([boat-load.md](boat-load.md)).

## Research used

