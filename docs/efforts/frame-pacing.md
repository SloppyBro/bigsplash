# Effort: console frame pacing (in play-rt12)

## Problem

`frame.rs` paced by wall clock and dropped the period the title passes to `SetFrameIntervalX`. The title (33.3 ms,
period 3) polls its origin with timeout 0 and waits INFINITE for the flip before each present. Our origin wait never
throttled (2.0 waits/f, 0.0 ms asleep): the title ran ahead until the 256-list cap stopped the submitting thread
mid-frame. Cap waits measured 5-30 ms/f, all "card had not run yet".

## Changes (branch `local/xpace`, merged into play-rt12)

| Commit | Change |
|---|---|
| dc03751a | `VICTORY_FRAME_PACE=console`: a flip = the card has run the copy of that frame into our back buffer; origin waits for frames past their deadline to flip; an early present waits for its origin; 1 s guard counts cut-short waits |
| ed3ca04d | list cap under console pacing = (period + 1) x measured lists per frame, floor 256 (860 in runs); no tuned constant |
| 905b71b9 | `VICTORY_SWEEP_SETTLE`: the sweep no longer drains (everything it frees is held by the lists naming it and freed via `retire()` after the fence) |
| 068e8ccb | a refused descriptor table waits for landings one at a time instead of dropping its draw |

## Results (Series X, 2 runs per side)

Steady GPU-bound windows: 44-46 ms/f (pacing) vs 51 (off), same evenness (sd 17-20). Depth stays 2 frames; the flip
binds; guard never fired; no unpresented frames. Whole-run numbers are dominated by walker blow-ups on both sides.
Series S user save on play-rt12: 36.0-41.8 ms/f vs 42.9-43.6 (play-rt11).

## Notes

- The earlier "drains prevent the walker blow-up" tally (0/4 vs 2/2) was a false lead (bvq1 blew up with drains).
- The sweep drains of 0.06-6 s were the worst frames once the cap followed the period; removed by 905b71b9.
- Open: S menu run with frame generation 5-8 ms/f slower in steady stretches (n=1, FG not engaged).
