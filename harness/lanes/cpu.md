# cpu lane (11-30 late, speed worker #2): why walker dispatches go long (A), texture refresh bytes (B)
Branch local/walkwhy d8bc105a (on local/cpu10 2e7addba, worktree ext/vg6-cpu10). Diag only, all behind switches.
- GPU_TIMING+DRED: "timed dispatch: ms frame= ... [compute h] groups XxYxZ" (clamped group counts read back at list
  close); VICTORY_BVH_CALLS=1 "bvh call" lines (top/bottom builds vs updates, instances, vertex/index pages with a copy
  at the call); VICTORY_BFAULT_FRAMES=1 (+BUILDER_FAULTS=1) per-frame bfault_f; copystat texture line + "of the changed:
  MB under pages written since the last look, MB partly mapped". Script: scratchpad walkwhy.py <log>.
- c10gt1 re-read: the cut is f2185 (montage: car trunk -> plane field, f2189 frame); spikes f22a 383/403/374/130 then
  3592 924/562/260 over ~10 frames; the 10-s memory line there: 95.4 pages/f without a copy (18.5 by readers), faults
  in all 2048 since 18:36:13 (the cap was hit BEFORE the cut).
## wwhy1 (d8bc105a, user save, world+175, GPU_TIMING+DRED+BUILDER_FAULTS+BFAULT_FRAMES+BVH_CALLS; walkwhy.py, walkseries.py)
- A1, early-world episode f1278-1333 (= c10gt1 18:35:41-36:09): f22a 50-87 ms with groups 2200-3400 = steady (med 2354):
  per-group time 15-46x (us/group 27-38 vs ~1-2 around, 0.25-1 later). RAYS FLAT, WALKS LONG.
  Same window, every frame: builder 5062bc7a (vertex loads) uncommitted 100-200 + capped 20-60 pages/f, 190fbf0e (top
  level) uncommitted ~40/f, refit 5279ae36 low ~200/f (base 0), walker f22a uncommitted 20-100/f; title refits 33-36
  BLAS/f (flags 0x2b). Ends at f1333: the title builds 167 BLAS (0xa/0xb) and a new TLAS (1392 -> 802 instances);
  from f1335 all those faults ~0 and f22a 0.6-1 us/group. 200-f bfault: 5062bc7a uncommitted 90.8/f over 6561
  distinct pages, mostly "reserved" in the GPU heap (0x1e8bc10000..) or "free"; f22a 20.2/f over 1096.
  => walks over structures built/refit from memory we do not back (reads as zeros) - correctness, not console work.
  Who should have written those GPU-heap pages: NOT read yet.
- A2, the cut (f2168-2172, montage): 3592 85 ms with 18208 groups (steady 480: 38x), b58e 6914 (13x), us/group 1.2x:
  the title asks for more rays for a few frames (history reset?) = console-equal work, our per-ray cost amplifies it.
  (c10gt1's cut also had f22a 383-403 ms x4: no group counts there; wwhy1's f22a at the cut 17 ms, 4x per group.)
- "pages with a copy" at the build call: misleading (pages come before the GPU runs); use bfault_f.
- B (texture refresh bytes, copystat): burst 19:13:19-29 (341 ms/f, 7468 draws): hashed 354-410 MB/f, changed
  273-324, of the changed 179-229 under 64 KiB pages the title wrote since the last look (~65-70%), 239-247 partly
  mapped textures (~80%, streaming in). Steady: hashed 23-29, changed 2-7. => mostly real title streaming; ~1/3 of
  changed bytes are whole-texture re-uploads around the written pages (+~25% of hashed bytes unchanged). Lower bound
  for "real" (pages mapped in may not count as written).
- Next (proposed, not built): A1 = find who writes the GPU-heap pages 5062bc7a/190fbf0e read as uncommitted (FAULT_STORES
  + mapping history a8ed6b17 on this run's window), then back them (card-only arena pages for the GPU-heap window,
  memory.rs map(), switch-gated, ~50-100 lines); judge by bfault_f 5062bc7a uncommitted -> ~0 and f22a us/group in
  f1180-1335, 1 run. B = upload only written/new mips of partly mapped textures (<= ~1/3 of changed bytes).
  local/walkwhy is diag-only, not gated (no T1/T4): not for a play build.

# cpu lane (11-30 night, speed worker): local/cpu10 (worktree ext/vg6-cpu10)
## Task 1: cheap CPU picks
- 2e7addba: VICTORY_PASSES_HOT (foxhound, Dastano PR #13; live switch via VICTORY_LIVE_AT/FILE; default 0 = off) +
  wide_threads() in a OnceLock (foxhound e659ba8; our 1/4 clamp 2..6 kept). Unit tests live:: + wide_tests 7/7
  (incl. foxhound hot_helpers_run_every_job). Host-only: no translation change.
- PR #89 (preludes on their own thread) NOT ported: built on foxhound's prelude pool (PRELUDES/PRELUDES_KEPT,
  PreludeUpload) and SUBMIT_SPLIT's sending thread; ours records late uploads/card writes inside prelude(). Not clean.
- Judge (vg6_judge.py, old copy archive/old_versions/*livetail): live sides now show "1-s prep" (sum of the 1-s
  preparing line's parts), "refreshes" (its refresh ms/f), and per-side p99 / 1% low / >50 / >100 ms from the
  frame-time lines' times (each frame placed by time); B-A adds p99, 1%low, 1-s prep, refreshes.
- Run c10ph (user save, switches_smoke env as p10db1): PASSES_HOT 1000/1/0 rotating every 200 frames f2000-f7800
  (sides: A=0, B=1000, C=1). Mechanism, steady segments paired with neighbouring A: refreshes B -0.35 (median,
  -1.1..+0.2), 1-s prep B -0.75 / C -1.15 ms/f median (spread -7.7..+2.5, scene drift); ms/f and tails follow the
  scene (the world+94..136 s burst falls on B/C/A segments). Verdict: <= ~1 ms/f prep, no measurable frame gain;
  leave opt-in (=1 is free, =1000 spins 6 helpers). Pictures fine by eye vs p10db1 (same cutscenes).
## Task 2: slow card stretches
- Offline (scratchpad winfault.py over c10tl1/p10db1): slow 5-s windows (57-146 ms/f, card 45-118 ms/f busy) have
  ~0 fault pages (0-4/f); fault bursts are only at world load. So not the fault/no-copy mechanism of 11-29.
- c10tl1 f~3440 (111.6 ms/f): 5175 draws/f (steady ~3300), dozens of first pipeline binds, texture refreshes
  56.7 ms all threads / 210 MB/f, prep 60.7, card ~67% busy: a content burst (new area/cut), not a walker-only state.
- c10gt1 (GPU_TIMING=1 + DRED, user save; serialized: 115 ms/f, reached f3509; scratchpad timblk.py): steady world
  timed card 35-50 ms/f, walkers 13-24 of it (~40%; f22a/6d7f/3592/b58e 2-6 each). Spikes = single walker dispatches,
  two episodes, both with 0 fault pages: after world load (f22a 60-118 ms each, 18:35:41-36:09) and at a cut
  ~world+150 s (3592426e 924/562/260 ms, f22a 404/383/374, b58e 250/113). 135 walker cmds logged: 32 >= 50 ms,
  11 >= 100 ms. Content bursts after the cut (prep 97-124, texture uploads 10-20 ms/f) are CPU-led, not walkers.
- So: steady card cost = walkers ~40%; the user-visible >100 ms frames = long walks over data that is present
  (structures mid-rebuild at load/cut?), a correctness/walk-length question, not cost per step.
## Reserved-buffer mirror: estimate (not built)
- Saves per node step 2 of 3 dependent loads (directory entry + nonuniform descriptor). Evidence for the size:
  WALK_CACHE (removes only the directory load on same-page steps) gave -14% walker time fast mode (n.s.).
  Estimate -25..-45% walker time: steady ~15 ms/f timed -> 4-7 ms/f card, frame ~-3..-5 ms/f (card co-limiter);
  spikes shrink proportionally but stay (924 -> ~550 ms).
- Cost: 128 GiB reserved buffer (2^21 x 64 KiB tiles; check MaxGPUVirtualAddressBitsPerResource), arenas + card
  copies re-made as placed resources in heaps (today committed: uav_buffer/shared_buffer), UpdateTileMappings per
  directory fill (append-only; unmap on give-back after the card), PC-memory pages cannot back tiles -> fallback;
  translator: walkers read via window handle + lo, CheckAccessFullyMapped -> old directory path (faults kept);
  builder unchanged; aliasing barriers copy->mirror. ~800-1200 lines, 3-5 days with T1/T3/T4 + game runs; risk
  medium-high (aliasing coherence, mapping cost). Cheaper first: port WALK_CACHE 96369816 (gated), a uniform-handle
  path when WaveActiveAllEqual(copy), and find why walks go long at load/cut.

# cpu lane (11-30 evening): prep on play-rt10 9a94ffc3 -> branch local/cpu10 (worktree ext/vg6-cpu10)
Tools (scratchpad, not in harness): prep.py (1-s submit split averaged), crit*.py (5-s window correlations).
## Is prep the limiter? (lead check, steady world windows <60 ms/f, p10da1/p10db1/sxU1, n=39/43/40)
- ms/f ~ 17.7 + 0.78*prep + 1.26*gpu-wait (pooled n=122). Windows at the 30-fps cap (33.4 ms): prep 18.5-18.9, gpu 0.4-0.8;
  the rest (42.6-45.5 ms/f): prep 22.4-25.4, gpu 5.2-7.2. Title threads wait 9-15 ms/f at presents for the submit thread.
- Card idle 9-11 ms/f, 5-7 of it while the submit thread works = the most a prep cut can give (to the cap).
- Timeline c10tl1 (VICTORY_TIMELINE, ext/cpu_logs/c10tl.{240,290}.txt): 290 s steady 36.6 ms/f: card RUNNING 27.9 ms/f,
  submit thread ran 31.0 ms/f. 240 s (57 ms/f, one 136 ms frame): card running 47.5 ms/f, chain 38 of 57 ms = the card.
- Verdict: prep is a co-limiter in steady windows (worth <= ~6 ms/f, to the cap); slow windows are card-led. Stopped
  for a lead decision (11-30 19:00).
- Steady submit-thread split (timeline 290): refreshes ~15 (ahead of writes 6.0, lists' steps 5.4, last 4.0), card copies
  4.9, asking 3.1, title bytes under flights 2.1, sending 1.4. 1-s counters: 52.7k ranges/f sent up to card copies.
## Done
- 63b355de frame-time line every 5 s (VICTORY_FRAME_HIST, on; "; times" list); vg6_judge.py prints
  "frames N: avg fps, p50, p99, worst, 1% low, >50ms, >100ms" when the times are there (old copy in archive/old_versions).
## Candidates read (not ported yet): foxhound e659ba8 (wide_threads once), PASSES_HOT (helpers awake per submission;
  atomic, live-able), PR #89 preludes away, SUBMIT_SPLIT (needs RELAY 2 + RELAY_COPY: both our defaults), ASK_FIRST
  (redoes the asking after flight waits: <=0.7 ms here), CARD_BATCH (card time, not prep), HELPER_PRIORITY.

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
- User save (world+150, FG off): A ownau 67.6/50.2 ms/f (w90 93.8/79.3, worst 97.8/94.0); B ownbu 63.2/52.0
  (w90 115.1/100.9, worst 131.6/111.3). prep A 34.9/27.9, B 29.1/27.6; watch 10.2/8.1 vs 7.1/6.7; askings
  5.65/3.71 -> 2.48/2.51 ms/f. B's worse windows are card-led ("on the GPU" 73-107 ms, prep 16-42), as in Cause 2.
- Open: the load-transition window B 3680 (ownbu1: one frame, prep 653 ms, refreshes 226 ms, askings 28 ms) and 265
  vs A 168/138 ms/f. Before the judge window; n=2, not read further.
## Verdict (19:25)
- #1062 does what it says: kernel askings -50 % (MB 5550 -> 1900 a frame), watch -2..3 ms/f, prep -1.5..3 ms/f.
  ms/f within noise (menu 41.3 vs base median 42.5 over 5; user 57.6 vs 58.9); the user save's worst windows are card
  and texture streaming, which this does not touch. Pictures equal. Candidate for play-rt6 after a look at the load stall.
