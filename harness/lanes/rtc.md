# rtc lane (11-29 evening): RT correctness, who writes what the walkers read by address
Base: local/play-rt5 24d30c9b. Handover: lanes/rtperf.md end. Worktree ext/vg6-rtc.

## Step 1: last-writer attribution
- local/rtc-diag d3b3596c (on cg-rtstore e68d5e14): VICTORY_RTC_WRITERS=1 notes every title write range at record
  (targets/depth, UAV views + root UAVs, copies, resolves, clears, CopyMemory DMA, immediate writes, builder views),
  joins them to the timeline at the title's ExecuteCommandLists, watches faulted pages, logs `rtc_writers`/`rtc_writer`
  (class, kind/back, pipeline, frames ago, before/among/after the walkers). Also the ORDER reset fix (order map of the
  frame before kept for order_of). + 47c45dba window vs title-buffer backing, rtc_held (arena-held pages by last
  writer, every 100 f); + 3cdd09e7 per-reader sections of the faults buffer (read_by=); + d54dce99 rtc_uncommitted
  (faulted "uncommitted" pages partly readable at 4 KiB). Head d54dce99.
- Run rtcw (menu x1 f2600, FAULT_CLASSES+STORES+GPU_TIMING+RTC_WRITERS): queued p2 18:33.
- rtcw1 RESULT (menu, f1100-2600; per-reader fault sections, so the counts are ~5x the old single-table numbers):
  - Steady faults 540-590 pages/f. 95% are the BUILDER's reads (section "shared" = Use::Builds only; 8 reader
    pipelines all got their own section): ~400-417/f "outside" (<4 GiB, incl. 0x0, same count every frame) and
    ~110-140/f uncommitted (none partly committed: rtc_uncommitted partly_readable=0). Walkers fault on only 15-25/f.
  - Walkers (f22a76fc, 6d7fe774, b58eb3ca) read by address the memory of textures that compute passes write via
    UAV: we keep those texels only in the host texture. Faulted 1-3/f: 1280x720 R32_UINT screen-probe lists
    (34fb51b8 TemporalResolve, dce085c0, 34992f2b, 9a33a94e, 6fad2980), 2048x120 R16F (6bb493a3 Inject), irradiance
    cache 1280x2560 R11G11B10 (a53a7977 IrradianceCache_Shade, c519f7a7 GatherCopy), 2048^2 RGBA8, MaterialMasks.
    Arena-HELD pages whose last writer is a UAV texture: ~250 (rtc_held f2500): 2304x576 R32_UINT
    Primary_SpatialFilter 78, 2048x512 R32_UINT Primary_Shade 64, 2304x576 R16F Primary_GatherCopy 41, irradiance
    cache 15, CacheScreenSpaceRadiance 640x360 15, DepthPyramid 512x256 11, ... Writers run every frame (last
    write = now-3 f), mostly before the walkers. Those arena copies hold title memory's bytes (zeros/stale).
  - Order diag fixed: S/S<R prefixes now filled (mostly "S": stores by address into texture memory without reads in
    the same list, e.g. into the irradiance cache: the reverse direction, not handled).
## Step 2/3: fix (lead approved 19:5x; base play-rt6 345f0625)
- local/rtc-fix (worktree ext/vg6-rtcfix): VICTORY_TEX_BY_ADDRESS=1 (src/texaddr.rs). Held/faulted pages inside a
  card-written texture mark it (builder-named pages excluded/unmarked). A list that writes a marked texture (UAV
  view or target) records, before its next by-address reader and at close, a compute pass that writes the texels
  into the arena pages in the console layout (per-page element->(x,y,mip) tables from victory_formats tile()).
  Marked pages may pass the 2048 fault cap (<=4096 pages).
- Merged local/cg-live (lead): VICTORY_TEX_BY_ADDRESS is a live switch (marking runs whenever the variable is set,
  the pass only when on). dc5d4efc: WARP test (pass vs victory_formats tile, byte-exact, 12 formats/layouts incl.
  256B_D R32_UINT/R16F/R11G11B10, 9-mip R32F, 64KB_S/_D): PASS. _X modes have no addressing -> left out.
  T4 PASS (prod+ship, 235 s). T1 running. 0828b664: element tables cached, XOR textures not marked.
- rtcla1 (menu, in-run alternation 120 f, f1900-3700): B-A ms/f +0.4, MEDIAN +0.1, p90 +0.4, card +1.8 (noise).
  Pass ran (4096+ tile-outs, 28 textures marked, 1-3 pages each: the walkers' faulted pages). Window A f2340 vs B
  f2460: same warm look, no garbage. Builder faults NOT changed by the fix: sampled frames are bimodal 20 / 300-360
  pages on both sides (A 193, B 224 mean) -> separate issue (builder reads null/unmapped, not fed by walker data).
  Faults split (FAULT_SPLIT): 252/f of which readers 22/f.
- rtcbm (dc5d4efc, full B menu x2): rtcbm1 DEVICE LOST f2001 (invalid call; base rt5/rt6 runs today: 0 losses);
  rtcbm2 73.5 ms/f, r_window .788, real_k16 .721 vs base rtwfb/rtwn 43-49 ms/f, .85-.89, .75-.80. Cause: marking
  took pages the BUILDER faulted (null-pointer reads hit any texture: 3840x2160 BGRA8, 1920x1080 RGBA16F, ...):
  big tables rebuilt on the recording thread + tile-outs of unrelated textures.
- rtclu x2 (user save, alternation): counselor face rainbow noise in rtclu1 on BOTH sides from f1819 (first B
  segment); rtclu2 clean; base runs (prt6us1/2, rtwbu1/2, rtwnu2) clean. Not attributable from alternation (B
  leaves texels in the pages); full A/B needed.
- 6c966617: only plain 2D shader-readable host textures. 59bc7755: faults' buffer in halves whenever armed; only
  pages the READERS found empty are marked (and may pass the cap). Queued: rtcdbg (6c966617, D3D12 debug layer),
  rtcm x2 (59bc7755 full B menu).
- rtcdbg1 (6c966617, D3D12 debug layer, menu f2620): no device loss, 21 tile-outs, no debug message from the pass
  (only the layer's usual ones: CopyBufferRegion/root SRV COPY_DEST states, big heaps, viewport). T1 PASS 59bc7755.
- rtcm x2 (59bc7755, reader-only marking, full B menu): rtcm2 48.3 ms/f, r_window .876, real_k16 .794 (= base);
  rtcm1 78.0 ms/f, r_window .839, and the BLINK the user saw: window-shot bottom-right luma mean |delta| between
  saved frames 2.69 (max 10) vs base rtwfb1/2 rtwn1/2 0.08-0.14, rtcm2 0.07, rtcbm2 1.51, rtcla1 A .07 / B .12
  (scratchpad flick.py). Cause (likely): the marked textures come in ping-pong PAIRS (irradiance cache 1280x2560
  R11G11B10 at 0x1f5970000 + 0x1f91d0000, 1280x2560 R16F, 1280x320 R32_UINT ...); only pages a reader found empty
  were marked, so one texture of a pair had texels at a page and its twin an old copy (held earlier) -> alternate
  frames light/dark. 6a631b8e: a marked texture takes all its held pages, its twins are marked with it.
  T4 running; rtcf x2 (menu) queued to re-measure.
- rtcu x2 (59bc7755, user save world+280, reaches boat): faces clean (no rainbow, no green); boat scenes match the
  console stills' look. Office/counselor luma (f1650-3100, frame mean; console v_1002-1056 = 28-49, ~34):
  rtcu1 128 (washed out), rtcu2 64; alternation rtclu1 63 / rtclu2 31. Base: rtwbu1/2 32/25, rtwnu1/2 121/38,
  prt6us1/2 34/47, rtwsnu1/2 32/39 -> base overbright 1 of 8, fix 3 of 4 brighter than console. Suspect: real
  irradiance-cache texels now reach the walkers (more bounce light), or the pair/half-marking (rtcm1 blink) state.
  rtcf x2 (menu) + rtcv x2 (user, world+280) on 6a631b8e queued.
- rtcf x2 (6a631b8e: whole marked textures + twins, 85 twins marked): BLINK GONE: bottom-right mean |delta| 0.09 /
  0.08 (base 0.08-0.14, rtcm1 2.69). ms/f 43.6 / 50.0 (base rtwfb/rtwn 42.8-49.2), r_window .871/.873 (base
  .849-.893), real_k16 .799/.794 (base .749-.802), devlost 0. T1 PASS, T4 PASS (6a631b8e).
- rtcv x2 (6a631b8e, user save world+280): user saw the blink + counselor rainbow face live. Blink (scratchpad
  blink.py: alternating bottom-right luma steps >1.5 per 100 saved frames, f1400-3700, cuts excluded): 19.1/17.4 vs
  base rtwbu 2.5/2.7, prt6us 3.7/14.7, rtwnu 8.2/15.8, rtwsnu 3.4/15.4. Rainbow face rtcv1 f1958/2334/2846, rtcv2
  mild; base 0/8. Office luma 38/40 (console ~34). VERDICT: not better than base on the user save; not for play.
- Next (no wider marking): ordering diag per tile-out (frame, list, writer, texture/twin, reader binds around it)
  + card read-back of one marked page before each frame's first walker (this frame / last frame / zeros).

## 11-29 night (rtc, 2nd hand): ordering/landing diag -> classification
- local/rtc-probe (worktree ext/vg6-rtcfix, on 6a631b8e): aa15130d VICTORY_RTC_ORDER=1 (rtc_order per list close: W:prog>tex
  write, C>/K> copy/clear, F:tex/pages pass, R:prog walker, P probe; rtc_submit per submission) + VICTORY_RTC_PROBE=1
  (rtc_probe: one irradiance-pair page vs this/last/twin/zero/cpu); 9c85205c: the probe also CHECKS every marked page
  on the card before the frame's first walker (pass shader -DCHECK counts differing dwords per page): rtc_check lines.
  VICTORY_RTC_FRAMES=a-b limits logging. Analysis: harness/tools/rtc_probe.py <log> [a-b]; metrics: tools/rtc_blink.py,
  rtc_rainbow.py (score >0.075 = rainbow; scene-blind: check hits on a sheet with --sheet), rtc_officeluma.py, rtc_flick.py.
- rtcp1 + rtcq1 (user save, world+280, diag on): CLASSIFICATION: no late landing (a), no twin parity (b) in steady state:
  rtcq1 2469/2484 frames every marked page (423 pages, 52 textures) = its texture's texels at the first walker; the
  probed irradiance page never = twin. Overwrite (c) only in bursts at cuts: 15 frames/run (f1349, 2566-8, 2770-4,
  3096...), all pages of one parity set (irr. cache + 6 related) hold bytes = none of this/last/twin/zero/cpu for 1-2
  frames, restored by the next pass. Always wrong: 267fb0000 (512^2 RGBA16F) and 2682b0000: no write ever noted.
  Artifacts NOT reproduced by either diag run: blink 2.0/1.5 per 100 (rtcv1/2 9.2/8.8, base 3.7-15.8 by rtc_blink.py),
  rainbow 0 frames (rtcv1 19), office luma 30-32 (console ~34); ms/f rtcp1 42.5. Intermittent; rainbow persists once
  started (rtclu1 both sides) -> suspected one-time overwrite of other data. Only builder/marked collision line in any
  run: rtclu1 (a rainbow run). Memory::land/place never unmarked.
- 6adffd7b fix: land() unmarks builder pages (packed structures + the VIEW range); unmark logs n/frame (counter).
  rtcl x2 (user save, probe on) queued 22:07 = B side; A side = rtcv1/2 (+ rtcp1, rtcq1 same pass).
- 0ad43b92: ClearRenderTargetView notes a write (texture_out + K> in the order log); a newly marked texture gets one
  pass at the next flush (FRESH). rtck x1 (diag on) queued: check 267fb0000/2682b0000 go clean.
- rtcl x2 (6adffd7b land() unmark, probe on, user save): blink 8.8 / 1.6 per 100, rainbow 0 / 0, office luma 41 / 28
  (console ~34), ms/f 53.0 / 48.7. A (6a631b8e): rtcv1/2 blink 9.2/8.8, rainbow 19/0, luma 38/40, 55.5/49.1 ms/f.
  Collision (unmark) lines: 0 in both rtcl runs, so the clean faces are NOT explained by the fix (rainbow is 2 of 6
  pass-on runs: rtcv1, rtclu1). rtcl1 blinks 8.8 with ZERO mismatching marked pages in f1442-3305 => the blink is
  not landing/parity/overwrite of marked pages; base blinks too (3.7-15.8). Next suspects: unmarked by-address
  data (faults past the cap, builder reads), or the title's temporal passes with now-real irradiance.
- Never-noted writers: rtcl1 267fb0000 written once f1116 and 4 of 6 pages held LATER (page joined after the last
  write); rtcl2 26b230000 (1280x720 RGBA16F) 1/17 pages wrong all run, F- W-. Fixes: 0ad43b92 (clears note a write;
  a newly marked texture gets one pass) + be00e161 (a page joining a marked texture gets one pass). rtck x1 queued
  p2 on 0ad43b92 (does NOT include be00e161): rerun on be00e161 with VICTORY_RTC_PROBE=1 and check rtc_check
  F-/W- textures go away. No T1/T4 gate yet for aa15130d..be00e161 (preflight WARN only); the pass shader source
  changed only under #ifdef CHECK.
- Open: the cut bursts (all pages of one parity set "other" for 1-2 frames at cuts) are not explained; the next step
  is to compare the burst pages with older snapshots of the texture (were they missed unnoted writes, or another
  texture's pass?).

## 11-29 late (rtc, 3rd hand): be00e161 gated; rainbow face cause = DXGI 35 packed as integers (d963ccb4)
- be00e161 T1 PASS, T4 PASS. rtce1 INVALID (my error: vg6_try without the play-rt6 switches -> no BVH builder, nothing
  marked, 0 rtc_check lines). Lesson: copy the full switch list from a previous job file (.runq/done/*.job).
- rtcx x3 (be00e161, probe on, user save world+280; scratchpad rtc_check_sum.py: clean = no bad page outside never-written
  textures; burst = >=10 pages of textures with ALL pages bad): rainbow 0/0/0; blink 2.1/2.4/1.8 per 100; office luma
  26.7/29.0/31.1 (console ~34); ms/f 77.3/58.7/47.3 (rtcx1: 151 textures/1916 pages marked vs 79/774, 133/864);
  devlost 0; builder-unmark (collision) lines 0/0/0; frames>=1400 clean 3599/4151, 5263/5306, 4943/5321; burst frames
  7/0/0 (rtcx1 f3381-2, 3677-8, 4087, 5227, 5445). Formerly wrong: 2682b0000 (64x64 R32_UINT) clean in all 3; 267fb0000
  (512^2 RGBA16F) clean in rtcx1, 1 of 11 pages differs in rtcx2/3 (712 dwords, W-: unnoted writer or another resource in
  that page). 26b230000-like (1280x720 RGBA16F twin) 1/59 pages, F ran, W-: same class.
- RAINBOW CAUSE (offline): mark kinds per run (first 64 lines): only rtcv1 (rainbow 19) marked an 80x320 pair of DXGI 35;
  no clean run did. DXGI 35 = R16G16_UNORM, but format() took it for R16G16_UINT (36) and loaded the texels through an
  integer view of a UNORM texture: WARP test 101684 of 131072 bytes wrong (80x320), every 35 case fails; all other
  formats exact. d963ccb4: 35 packs as UNORM (kind 24), 36 = R16G16_UINT, the WARP test covers every format (all pass),
  mark lines: all marks up to 1024 with size/mips/swizzle/frame. T1 PASS, T4 PASS. rtclu1's first 64 lines have no 35
  (later marks not logged then): its rainbow is attributed by kind only through rtcv1.
- rtcz x3 (d963ccb4, probe OFF, user save world+280): RAINBOW PERSISTS: rtcz2 counselor face rainbow from f1655 (looked:
  frame-1679), blink 10.3/100, 88.9 ms/f, 155 marks; rtcz1 face clean but OVERBRIGHT (office luma 120.5; its 28
  detector hits are false positives on the bright frames, looked: f2262, f2734), 43.5 ms/f, 76 marks; rtcz3 clean,
  luma 30.5, blink 2.2, 47.3 ms/f, 176 marks. devlost 0, unmark lines 0 in all. So DXGI 35 was a real pass bug but NOT
  the rainbow's cause. e17790a2 (test only): linear (sw0) layouts and every kind rtcz2 marked are exact on WARP.
- Pattern across all pass-on user-save runs: probe ON 0 of 7 rainbow (rtcp1, rtcq1, rtcl1/2, rtcx1-3); probe OFF 4 of 7
  (rtcv1, rtcv2 mild, rtclu1, rtcz2; clean rtcu1/2, rtcz1). The probe's CHECK pass runs host_texture() (ensure_state
  NON_PIXEL_SHADER_RESOURCE) on every marked texture once a frame before the first walker + copies/readbacks: it
  masks the rainbow (timing/state race, not bytes). Leads, not read yet: (1) the FRESH/tile-out pass is recorded in
  whatever list flushes next (any thread), its ensure_state may meet the same texture's write in a list recorded in
  parallel; (2) arena card copy vs CPU copy: take() re-sends only dwords that differ from the last taken, so after a
  pass a reused page keeps our texels where new title bytes equal the old (only matters if the face is read by
  address). Next: VICTORY_RTC_PROBE without the readback, or only the per-frame ensure_state, x3 probe-off-style runs.
- Confounds: rtcx1/rtcx2 ran beside my Idle -j2 test builds and the d963 T4 build (rtcx1 77.3 ms/f).
- VERDICT for play-rt7: NO-SHIP (rainbow 1 of 3 on d963ccb4 in the shipping config; overbright 1 of 3, as base 1 of 8).
- Lead 23:2x: bisect the probe. bfd043f7: VICTORY_RTC_PROBE_PARTS=reset (only rebind after the first walker's bind),
  states (only ensure_state SRV of every marked texture in that list), nocheck (pair copies/passes/read-back, no
  all-texture check). The probe has NO CPU wait (read-back harvested 8 frames later from shared buffers). Rainbow
  persists once started, so separate runs (x3 each), not in-run alternation. Queued rbr x3 (reset), rbs x3 (states);
  rbn (nocheck) next. Probe-on runs were also never overbright (0/7; probe-off pass-on 2/7 rtcu1 128, rtcz1 120;
  base 1/8 rtwnu1 121). Script: scratchpad lab.sh <label> <n>.
- BISECT (bfd043f7, user save, probe parts; every detector hit checked by eye, detector false-positives on bright or
  outdoor frames): reset (rbr x3): rainbow 0/3 (rbr3 hits = clean faces), luma 64/37/60, 41.9/54.2/52.9 ms/f.
  states (rbs x3): rainbow 1/3 (rbs2 from f1653, face as rtcz2); rbs1 clean face (its 44 hits are outdoor scenes it
  reached by f2437; its luma 82 includes them), rbs3 clean. => per-frame ensure_state is NOT what masks it; the
  rebind after the first walker's bind (host_pipeline/host_roots/host_heaps_set reset in draw.rs bind) is the
  candidate (0/3; chance at the 4/7 base rate ~8%). rbq x3 (reset again) queued 00:09 p1 for 0/6.
- Reading (not proven): the rainbow = the face draw sampling through wrong descriptors (random textures as colour).
  texaddr's pass calls SetDescriptorHeaps with ONLY its view heap (texaddr.rs Pipes::record, and record_check), which
  also unbinds the sampler heap; bind() resets host_heaps_set so the SAME DrawState re-sets heaps. Suspect a path where
  the pass or another internal pass is recorded and the list's binding cache is not invalidated (list close + reuse,
  list cuts/replay, a second DrawState on the same HostList, indirect/bundle paths). Next: grep every caller that
  records compute/heaps into a title list without draw.rs replay(); a cheap fix to test: after flush() records, set
  the title's heaps back immediately inside texaddr (both heaps), instead of relying on the next bind.
- Overbright: rbr1 64, rbr3 60 (console ~34), rbs not overbright (rbs1 luma polluted by outdoor). Not explained yet.

## 11-30 00:2x (rtc, 4th hand): binding read-out + fixes 78e5f8cc / 71c9ccae (local/rtc-probe)
- Code read (draw.rs bind, texaddr.rs record/flush): the pass sets heaps [own view heap only] (sampler heap unbound),
  compute root sig, PSO (the one slot shared with graphics), compute root consts/table/SRVs/UAV, a null-UAV barrier, and
  host_texture() transitions each texture to NON_PIXEL_SHADER_RESOURCE (tracked; bumps the list epoch, so table caches
  re-check states). The bind that ran flush() ALREADY reset host_pipeline, both host_roots and host_heaps_set; root args
  are set on every bind; flush at close() has nothing after it but our own passes. => no stale-binding path found.
- The "reset" probe part is NOT a pure rebind: probing() also turns on global-mutex bookkeeping in wrote()/flushed()/
  marked() (STARTS/WRITES/FLUSHES) on hot paths => timing change. The rbr 0/3 does not isolate the binding reset.
- 78e5f8cc (hardening, as asked): HostList keeps the title's heaps; bindings_replaced() after the pass/probe sets both
  title heaps again and stamps the list; State::bind compares the stamp and resets heaps/roots/PSO for ANY State.
- 71c9ccae (real bugs found reading texaddr/memory): (1) held(): a marked page held again at another arena place kept
  the old Built tables => the pass kept writing texels at the OLD place (other memory by then); (2) gone() freed arena
  places without unmark; (3) a texture marked AFTER a builder structure landed on its pages marked those pages too
  (memory.rs spans loop) and land() early-returns for an unchanged structure before its unmark => texels over BVH
  data for good (fits "rainbow persists once started"; the collision log only saw the land-after-mark order).
  New log lines: "a marked page held at another place", "...holds a structure of the builder's; left out".
- Gates 71c9ccae: T1 PASS (lap gate 299 s), T4 PASS (prod+ship, 152 s).
- rbq x3 (bfd043f7, probe parts=reset): rainbow 0/3 (rbq2's 11 hits looked: outdoor/cutscene, false), luma 31.9/38.8/
  63.8, blink 1.6/2.9/1.7, 49.4/52.1/39.8 ms/f. => reset part 0/6.
- rcf x4 (71c9ccae, probe OFF, user save world+280, play-rt6 switches + TEX_BY_ADDRESS): RAINBOW 1/4: rcf4 counselor
  face rainbow (looked: f2212-2756 and f3020-3060); rcf1 hits = outdoor/title card (looked, and its office frames
  f2201-2609 clean), rcf2 hits = shelf/cutscene (clean), rcf3 0. Luma 67.4(outdoor-polluted)/30.1/39.0/37.5; blink
  4.3/2.6/9.5/7.9; 57.7/51.8/70.8/57.8 ms/f (rbq 39.8-52.1); devlost 0. New log lines (remap, structure left out,
  gone unmark): 0 in all 4 runs => those paths never ran; the binding hardening does not remove the rainbow.
- Reading: the binding cache was not the cause (heaps now restored + every State invalidated; rainbow still 1/4).
  Reset-part 0/6 vs probe-off 5/11 is then most likely the probe's side effects: probing() takes global mutexes in
  wrote()/flushed()/marked() on hot paths (timing) -> a race. Next: lead (1) FRESH passes recorded on whichever list
  flushes next (another thread's list, other submission order); test: FRESH only on the list that held/marked, or
  a reset-part build with the bookkeeping mutexes off (VICTORY_RTC_PROBE gating split) to see if the 0/6 survives.
- VERDICT play-rt7 (71c9ccae): NO-SHIP (rainbow 1/4).
- rcm x2 (menu, 71c9ccae): alive, reach 1/1, real_k16 .764/.779 (base .749-.802), 57.9/49.4 ms/f; no new symptom seen in the judge lines.
- Lead 01:1x: race. (1) 2618a7b0 VICTORY_RTC_PROBE_PARTS=locks (bookkeeping mutexes only); rbk x4 queued p1 01:21.
  (2) premise check: tile-outs already go on the writing list; FRESH (only cross-list path) postdates rainbow runs
  rtcv1 (dc5d4efc) / rtclu1 (6a631b8e); Built already versioned; one host queue. Held for rbk result + lead's call.
- rbk x4 (2618a7b0, parts=locks): rainbow 1/4 (rbk1 from f1659, looked), luma 39.7/29.4/37.9/37.6, blink 9.0/2.0/8.2/
  9.5, 58.0/48.6/49.9/49.5 ms/f. => locks do NOT mask it; the rebind does (reset 0/6 + full probe 0/7 vs off 5/11 +
  locks 1/4). Lock sites (STARTS/WRITES/FLUSHES) are diag-only maps; no bisect needed. Stale binding is NOT the pass's
  (78e5f8cc restores those; rcf still 1/4). Kinds marked before f2300: none exclusive to rainbow runs.
- 68c5ae42: every walker bind re-sets all bindings (VICTORY_TEX_REBIND=0 off) = mitigation; source still unknown.
  T1/T4 started; rcw x4 (user save, probe off) queued p1 01:5x.
- 355ea06b diag: rtc_bound log (walker's cache vs what bind last set on the list, incl. which State set the heaps); rcb x2 queued p1.
- 68c5ae42 T1 PASS, T4 PASS. rcw x4 (user save, probe off): rainbow 0/4 (rcw1 hits = outdoor/pool, looked; office faces
  of rcw1/rcw4 looked clean) => with a rebind 0/10 (rbr, rbq, rcw). Luma 54.0 (reached outdoor by f2840)/37.0/28.8/65.2;
  rcw4 65.2 (fast run 40.5 ms/f; the luma window is fixed frames 1650-3100, so fast runs cover other shots: rbq3 63.8,
  rbr1 64 were fast too; its frames look normally lit) = outside 25-47, not resolved. Blink 7.4/9.4/1.9/1.9; 54.4/51.1/
  47.1/40.5 ms/f; devlost 0. Menu x2 (rcwm) queued.
- rcb x2 (355ea06b = 68c5ae42 + rtc_bound): rtc_bound 0 mismatches in 32768 / 65536 walker binds checked. rainbow 0/2
  (rcb2's 56 hits = an OVERBRIGHT run, luma 127.3, face bright but no noise, looked). => with a rebind: rainbow 0/12;
  overbright >100 1/12 (base 1/8). No mismatch means only: no other bind() path leaves a walker's cache stale; internal
  passes that set PSO/root/heaps directly (not through bind) are invisible to this check, so timing is NOT proven.
- rcwm x2 (menu, 68c5ae42): reach 1/1, real_k16 .733/.777 (base .749-.802; rcwm1 a bit low), 58.9/50.8 ms/f, devlost 0.
- HANDOVER (rtc, 4th hand, ~250k): candidate 68c5ae42 (T1+T4 PASS). Open: (a) stale-binding source (next: wrap the
  internal SetPipelineState/SetCompute*/SetDescriptorHeaps sites that run on title lists to update bound_by_bind, rerun
  rtc_bound); (b) the office-luma window is fixed frames, so fast runs read 60-65 (rcw4, rbq3); (c) overbright 1/12.
