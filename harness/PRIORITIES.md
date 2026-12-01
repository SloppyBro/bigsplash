# PRIORITIES (lead). Rewritten 2026-11-29 19:00 after a step back. History: archive/PRIORITIES_until_11-29.md.

## Goal (user, standing)
Complete correctness, consistency with the console build, and a somewhat performant run (user 11-29 23:00).
Symptoms (SCORECARD.md) are indicators of correctness, not targets. A change that INTRODUCES a symptom is a regression:
it does not ship until explained. Target individual symptoms only in the final stage, when few remain.
Correctness beats fps ("if we get the correctness instead of garbage and it costs fps, let's do it").
Speed target: RT build with frame generation >= 20 fps RENDERED (<= 50 ms/f) on the menu save and the user save.

## How we work (from 11-29 19:00)
- At most 3 workers. One main focus (RT correctness). A worker gets one item and hands over at ~250k tokens.
- Before a lane starts: one sentence of hypothesis, the runs it needs, and the stop rule.
- A/B inside one run (live toggles) as soon as that tool lands; until then >= 2 runs a side for RT.
- Judge FG only with the display on and the game in front; judge warmth with the console-match score + a look,
  never R/B alone.

## Streams
See PLAN.md (rewritten 11-30 09:10: areas A-H, play-rt9 bundle, order of work).

## Builds
| Ref | Commit | What |
|---|---|---|
| local/cgbase | b086a69f | base: CGBJ + H1-H4 + B2 |
| local/play-rt12 | 4ddde909 | PLAY_GTA6_RT.cmd (S) since 12-01 05:00: play-rt11x + console frame pacing (default) + derived list cap + no-drain sweep + slot refusals wait (no dropped draws) + async capture + profiler (off). S user save 36.0-41.8 ms/f, p50 33.4-35.0, p99 74-215 (2 of 4 runs with boat-load hitches). X n=1 73.9 (2nd run queued); menu FG n=1 +5-8 ms steady. Fallback PLAY_GTA6_RT11.cmd |
| local/play-rt11x | 4e80e589 | PLAY_GTA6_SX.cmd since 12-01 00:50: play-rt11 + xbright (one reserved block below 2^37 per console: X gets RT structures; office luma 1.05 vs 1.97; purple eyes gone). X 52.4 ms/f (RT now real). |
| local/play-rt11 | 200690d2 | PLAY_GTA6_RT.cmd / _FG.cmd / _SX.cmd since 11-30 23:30: play-rt10 + h6 + early depth + frame-time line + resolution switch + PRELUDE_UPLOADS=again (UNEXPLAINED: no mechanism yet, see backlog). User save S 42.9/43.6 ms/f (p50 36, p99 114-116, 1% low ~8), X 48.5. Faces/shirt/smear clean. Fallback PLAY_GTA6_RT10.cmd |
| local/play-rt10 | 9a94ffc3 | 11-30 16:50-23:30: play-rt9 + face fix (CARD_WRITES_KEPT with full-coverage rule) + switch defaults (minimal launcher). Faces clean 2/2, shirt clean. Fallback PLAY_GTA6_RT9.cmd |
| local/play-rt9 | 5d4f8167 | 11-30 14:15-16:50: play-rt8 + H5 + BVH_SIZE_ANSWER=1 + list trail. User save FG off 37-47 ms/f, builder faults 8-26/f. Fallback PLAY_GTA6_RT8.cmd |
| local/play-rt8 | a0c60baa | 11-30 07:30-14:15: play-rt7 + XMEM_RT_LOW=1 (RT heap held below 2^37: no more RT-less overbright runs). Menu FG on 45.2 ms/f rendered, 2.00 shown, packed 1017 |
| local/play-rt7 | a7e60e9c | 11-30 05:30-07:30: play-rt6 + cg-owned + xmem-fast (MAP_FAST=2, no ASYNC) + rtc (TEX_BY_ADDRESS=0 = rebind only). User save FG off 37.8-61 ms/f, menu FG on 46.2; rainbow 0/10, boat gap 0.4-1.2 s; overbright 2/10 (open) |
| local/play-rt6 | 345f0625 | fallback PLAY_GTA6_RT6.cmd; was the play build 11-29 19:00: play-rt5 + FG fix + cg-rtnotes |
| local/play-rt5 | 24d30c9b | previous play build: cgbase + dlss + alias_of + cg-rt + cg-arenas + #328 + cg-rtfill; env PLACED_ORDER=1 PLACED_FILLS=1 |
| local/cg-fgpace5 | 04e6e82a | FG fix on play-rt5 (+4-7 ms instead of +30-40) |
| local/cg-rtnotes | 66e9e99f | one fault note per page per wave (-2..3 ms on 3 walkers; user save clean) |
| local/cg-rtsafenotes | 45b2a49f | parked: correct data past the cap; +15-25 ms, green blotch |
| local/cg-owned | cf11eb9c | #1062 MEMORY_OWNED: write watch -2.8 ms/f prep, frame time within noise; one odd world-load window (653 ms prep) to recheck; candidate for the next play build |
| local/res10 | 8ebbe3d7 | PLAY_GTA6_SX.cmd since 11-30 20:00: play-rt10 + resolution switch, Series X 960p->1440p (sx101 63.2 ms/f, faces/shirt clean) |
| local/res | cfdddb9f | on play-rt9: 4K output (S auto X-sized heaps), Series X 960p->1440p fits (sxU1 46.1 ms/f user save); rebase to local/res10 on play-rt10 in progress |

## Decided (don't reopen without new evidence)
- No rebase onto VIctory-NVIDIA v2026.11.29.01 (not faster, not more correct); port pieces (#328 done, #1062 testing).
- Raising the fault cap for every page breaks the picture (stale CPU copies of card-written memory). Not that way.
- FG "1.00 shown/rendered" at night = display off, not a bug.
- The user-save spikes are not shader waits (0.0 ms pipeline waits); ICONIC's 80 ms cap won't help us.
- Older decisions: archive/PRIORITIES_until_11-29.md ("Decided").
