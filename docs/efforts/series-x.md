# Effort: Series X profile

## Steps

| Date | Problem | Fix / finding |
|---|---|---|
| 29 Nov | X picks its own TAA, no upscaler; 17.5 GB VRAM | upscaler path made to work on `local/res` |
| 30 Nov | 4K output stopped (render-target heap) | S auto-sizes heaps to X sizes on large outputs (cfdddb9f) |
| 30 Nov | X 960p->1440p fits: 14.7 GB, 0 over-budget warnings; 46-51 ms/f | `PLAY_GTA6_SX.cmd` on `local/res10` |
| 30 Nov | fixed smear rectangle at a fixed screen fraction (pre-existing on S too) | early depth honoured (see [../architecture/shaders.md](../architecture/shaders.md)) |
| 1 Dec | office ~2x too bright, oversaturated on X in every run since play-rt8 | X reserves two 24 GiB heaps; `XMEM_RT_LOW` only held 16 GiB requests below 2^37, so X had **no RT structures** (packed 0 all run, 11/11 logs) |
| 1 Dec | first fix (4f7a40aa) gave purple eyes and violet haze | it pushed the next two memory pools above 2^37 |
| 1 Dec | proper fix 4e80e589 (play-rt11x) | one block below 2^37 reserved at start (S 40 GiB, X 60 GiB); every request >= 1 GiB placed inside; luma 1.97 -> 1.05, eyes brown, packed counts as on S |

## Cost

With RT real, X went from 48.5 to 52.4 ms/f. RT costs ~11.6 ms/f on X (ceiling run sxoff1: 40.8 ms/f with RT
work off). X 4K output: 81 ms/f, over budget, broken textures: not viable on 16 GB.

## Open

play-rt12 on X: 51.5 and 73.9 ms/f (the second with a walker blow-up) vs 52.4 for play-rt11x, so the X launcher
stays on play-rt11x until the blow-up is fixed. The 2^37 reach itself is a limit of our page directory.
