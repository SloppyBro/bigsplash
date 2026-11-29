# cpu lane (11-29): CPU overhead + stutter on play-rt5 24d30c9b
Laptop lane name: cpuov ("cpu" collides with locks/cpu.lock). Tool: scratchpad win.py (5-s frame lines + texture/heap/pipeline lines per window).

## B: what are the user-save "worst frames" (prt5us1 / prt4us1 logs, FG on)
- "worst 301.6 / 338.5" are 5-s WINDOW means (judge: no per-frame times in the log), i.e. 5 s at 3 fps, not one hitch.
- Not shaders: every window "0.0 ms waiting for pipelines", "dropped 0 without a host pipeline (0 being made)",
  pipeline library loaded 324 MB, "its last save wrote 0 MB", builds=0s. Our rule (pipeline/make.rs): wait up to
  VICTORY_PIPELINE_WAIT_MS (500, shared per frame; screen passes VICTORY_SCREEN_WAIT_MS 10 s; >1 s in making not
  waited), then draws dropped while it compiles. Nothing to wait for in these runs -> ICONIC 80 ms cap not ported.
  Upstream VIctory #3789/#3798: open, CLI warm-up reports only.
- Cause 1, texture streaming (21 of 25 windows >=120 ms): worst window prt5us1 12:02:37 = 301.6 ms/f with texture
  refreshes 194.6 ms/f all threads (89.5 ms "waiting for title memory to hold still"), heap pass textures 112.8 ms,
  600 MB textures, +18.8k slots uploaded in 5 s; card 22 % busy. corr(ms/f, heap-pass textures) 0.82, texref 0.82.
- Cause 2, card (9 of 25, overlapping): "on the GPU" 67-110 ms windows (e.g. 12:01:01 87.8, 11:17:41 110.4): the
  RT walker spikes (rtperf: f22a76fc one dispatch up to 347 ms) -> walker lane, not here.
- Next for B (not started): texture refresh path cost on streaming bursts (heap pass textures, remap waits).

## A: #1062 MEMORY_OWNED -> local/cg-owned
- cf11eb9c = play-rt5 + VIctory-NVIDIA 59e7a013; one conflict (failed arena: ours give_back kept, + disown).
- T4 PASS (prod+ship, 190 s); watch unit tests 47/47 incl. the ported one. T1 PASS (cpuov, vs cgbase 01e44d3: 0 lost, windows play+diag PASS).

## C: miranda switches (lead 11-29 17:20)
- In our tree: only the pools, VICTORY_THIN_THREADS (default 8), UNDER_THREADS (6), LAND_THREADS (cores/4 clamped 1..4
  = 4 here). Not in ours: HELPER_PRIORITY (foxhound cores.rs only, not ported), TEXSPK_PASS_MS and PASSES_HOT (in no
  tree we hold). ownth (12/8/8) A/B skipped (lead 18:40: narrowed focus).

## A/B #1062 (FG off, PLACED_ORDER+FILLS, menu save f3100)
- A play-rt5: ownam 49.6/50.2 ms/f (gpu wait 10; earlier same build rtpfill 41.4/42.5/41.6, gpu 4-5).
  B cg-owned: ownbm 41.9/40.6. Fair base = all 5 A runs, median 42.5: B ~-1..-2 ms/f; vs ownam alone -8.6.
- prep 21.0/23.0 vs A 23.8-26.4 (5 runs); watch 5.7/5.9 vs 7.9-8.9; kernel askings 5.3 -> 2.85 ms/f,
  5550 -> 1900 MB/f (count ~390 both: the megabytes fall, as the author found).
- Picture: K16 pairwise SSIM A~B min 0.860 within same-build spread (0.804 rtpfill .. 0.932 ownam); black <=0.3.
