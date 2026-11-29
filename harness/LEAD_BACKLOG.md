# LEAD_BACKLOG (lead only). Rewritten 2026-11-29 19:00. History: archive/LEAD_BACKLOG_until_11-29.md.
Ordered within each group. Streams and their order: PRIORITIES.md.

## Correctness
- C-rtwriter: who writes the by-address RT data over render-target memory (lane rtc, in progress).
- C-green: green blotch on a face with past-cap faults filled (rtwsnu2 f1792).
- C-sx: Series X RT misses (bunk notes, violet eyes) once its upscaler works.
- C-grain: hair/glass dither grain: resolution first, then coverage exports (VIctory-NVIDIA #2043).
- C-faces: dark faces / rainbow face noise: re-check after C-rtwriter before chasing.
- C-h5: upstream translator batch H5 (HARVEST.md), one gate set + smoke.

## Speed
- S-walk: RT walkers via direct 4 GiB windows instead of per-load directory lookups (~21 lookups/step).
- S-cpu: #1062 MEMORY_OWNED verdict (lane cpu); then THIN/UNDER/LAND thread pools (28 threads).
- S-latency: Reflex off with FG means more input lag; try Reflex markers without the sleep later.

## Memory
- M-tex: texture-loader cap so freed VRAM stays free (VIctory-NVIDIA #2022, #2038, #2015).
- M-uma: UMA_PLAN.md (read-only buffers in GPU-visible memory via ReBAR, lazy copy-back, direct CBVs).

## Resolution / profiles
- R-switch: VICTORY_RENDER_SCALE + VICTORY_OUTPUT (4K monitor) (lane res, paused).
- R-sx: Series X upscaler (picker -> FidelityFX when DLSS serves) + fitting its 13.3 GB heap plan.

## Tooling
- T-live: live toggles (lane live, in progress).
- T-cache: carry the pipeline/shader cache across builds (klbf idea) so new builds don't start cold.
- T-exelock: a build outside the queue must not replace the exe a running job uses (rt3off2 died 11-29).
- T-replay-input: VIctory #3833 input record/replay for repeatable runs from real play.
- T-stallwatch: off since the low-memory reap 11-29 07:20; restart only when the user says so.
- Older tooling ideas (asyncq, hoststate, multiframe, places, slotcov, flip, locum, memmodel): archive file.

## Process lessons (11-29)
- Five workers at once again (rule was 3): the queue starved, reports interleaved, the user had to ask to step back.
- Workers ran to 400-540k tokens: hand over earlier.
- A metric fooled us twice (R/B warmth on glow artifacts; FG ratio with the display off): check the metric's
  failure modes before using it for a verdict.
- p1 everywhere starved p2 lanes for 4 h: p1 only per the STATUS rule.
