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

## 12-01 00:xx (rtc, 5th hand): ROOT CAUSE of the office light flip. Base local/play-rt11 200690d2; branch local/rtc11
## (worktree ext/wt-rtc11). Scratchpad tools: flk.py (flip counter), feat.py, auc.py, rb.py.
### Symptom meter (offline, all runs on disk): flk.py, C=0.7 T=5 LO=1300 HI=3600
- Saved frames (every 8th) in f1300-3600, consecutive pairs of the same shot (rank corr of 96x40 gray >= 0.7); a FLIP = two
  steps of whole-picture luma >= 5 of opposite sign. Clean runs 0 (brlc1/2/4, p10ua1/ub1, p11ua1/ub1), flicker runs
  7-74 (brlc3 45, rbr3 56, psmoke_4a9b8641 37, p10da1 7, h6ut1 36, p9bc1 32). Look (brlc3 f2551/2559, p10da1 f2140-2284):
  the WHOLE background wall gets a uniform warm fill and goes dark again; Lucia's face is darker in the lit frames
  (exposure follows), silhouette edge crisp: a diffuse (GI-like) term flips, not a shadow edge. Console stills: wall dark.
- Rate (flips>=5 / runs, user save, >=250 frames): 59 of 139 runs (~40 %) on every build from play-rt5 to play-rt10
  (e.g. play-rt6 3/6, a0c60baa 4/9, 5d4f8167 6/12, 9a94ffc3 2/3, H6 643abb3f 1/2, faces2 bf935690 1/3). play-rt11
  200690d2: 0/2 RT-on S (p11ua1/ub1) + 0/1 X (p11sx1) + 0/2 RT off (hwoffa1/b1). Probe-on rtc runs 1/7 (rtcp, rtcq,
  rtcx1-3, rtcl1/2); texaddr pass on (probe off) 16/26: the pass does NOT cure it.
- Rule-out (existing counters): no 1-s log counter separates F from clean runs (auc.py over every numeric field of every
  log line in the window, 59 F vs 80 clean: best AUC 0.77 = traffic volume: submissions' own bytes, landed MB, refreshes,
  merge-under-writes pages). Memory report (structures gone/came, faults/f, cap reached) does not separate either.
### Step 1: prior art (VNV/foxhound read in ext/ clones 12-01; emulators from their public design, NOT re-read today)
| impl | flicker in accumulated GI/RT under emulated memory: approach | shortcomings |
|---|---|---|
| VNV 9a427c14 (HW RT) | every shader write copied back under HW RT: with GPU writes left on the card (UNIFIED_BACK) "DXR lighting swapped between two states every frame" (28-62 blinks/1000 f vs 14): host-built structures read stale title data | coherence fix by brute copy-back (traffic); HW-RT specific; 14 blinks/1000 remain |
| VNV 188a96ea/#1995, 89c56d3f, 826ba150, e1681b6c, #1736 | fade unusually bright diffuse probes, neutral probe light, scrub NaN/violet probes, tiled ambient GI | band-aids on probe VALUES; #1995 and #1736 reverted upstream; never named a cause |
| foxhound / trustno1 findings.md #4 | "outdoor flicker" = one bad indirect record uses up its list budget, later draws empty (VICTORY_INDIRECT_REST=0 experiment) | other class (dropped draws), suspected only |
| Whiplash GPU_RESIDENT | GPU-written 64 KiB pieces authoritative on the card, CPU touch pulls back (ownership instead of copies) | crash ~2 min in |
| Xenia | resolves mark guest memory GPU-written, no re-upload of stale CPU bytes over them; texture cache invalidation by write-watch | flicker in titles where resolve/invalidation ordering is wrong |
| RPCS3 | surface cache keeps GPU-written surfaces authoritative; strict mode / write color buffers flush them back | flicker/garbage when a surface is re-read from stale guest memory |
| Dolphin | EFB copies to texture only vs RAM (accuracy) | flicker in games whose CPU reads the RAM copy |
| ours rtc texaddr (6a631b8e..68c5ae42) | texels of card-written textures into the by-address arena pages | ping-pong pairs half-marked blinked (rtcm1, fixed by twins); office flip unchanged (16/26) |
Common thread: the flips come from a reader that sees a stale/foreign copy of GPU-written temporal data (copy-back
order or a second copy); every fix that lasted made the reader see the console's single memory, every masking fix was reverted.
### Step 2: mechanism counter (in flight)
- 4451220a VICTORY_RTC_FLICK=<a>-<b> (=1: 1300-3700): one `rtcf` line a frame: walkers' empty pages by class (held,
  uncommitted, card texture, capped = title memory left out past the 2048-page fault cap, given), builder's empty pages,
  packed structures landed new / again (whole packed bytes re-sent over the card's unpacked copy after AGAIN=8 frames) /
  header changed, gone, dispatches reading/building, title bytes merged under flights' writes (runs, bytes).
- Queued p2 (user save, play-rt11 env as p11ua, S, stop f4800): rfa (as base) and rfe (+VICTORY_EARLY_DEPTH=0: play-rt11 is
  0/5 so far; early depth = the only console-semantics change in rt11 that touches UAV-writing pixel shaders).
  Read: flk.py per 8-frame window vs the rtcf counters of the same frames.
- Reading the runs: python <scratchpad>/rtcf_read.py rfa1 (copy in harness/tools/rtc_flick_counters.py): counters summed per
  8-frame step, flip steps (|luma step| >= 5, same shot) vs quiet steps (< 2), plus the run's flips. A counter that is
  higher on flip steps in a flicker run (and ~0 in clean runs) is the mechanism lead; then fix per console semantics.
- Candidates the counter separates: (a) walkers reading title memory past the 2048-page fault cap (`capped`: zeros for
  the rest of the run; per-run luck which pages made it = bimodal per run, mid-run onset when rays first need them);
  (b) packed structures re-sent whole after AGAIN=8 frames (`land_again`: packed bytes over the card's unpacked copy);
  (c) structures gone/changed; (d) title bytes merged under flights' writes (`merged_*`).
- 00:0x lead: user watched ssfg1 (play-rt11 200690d2, S + FG, user save): office "very much flickering", cafe wall near-black.
  flk.py ssfg1 (f1000-4000): 25 flips (f1863-3079; looked f2863-2903: wall lit/dark every 8 f, a bright halo around
  Lucia's hair in the lit frames). So play-rt11 is NOT cured: 1 of 4 RT-on S runs so far. ssfg1 has no rtcf counter
  (base build); rfa/rfe carry it.
- (xbright 12-01) X runs have packed structures 0 all run (24 GiB heaps above 2^37; fix 4f7a40aa local/xbright): do not use X runs for RT/flicker evidence before that fix. Cafe black wall: S has it with packed normal (ssfg1), so not the X heap class.
- rfa1 (4451220a, play-rt11 env, user save, stop f4800): CLEAN (1 flip, f1170 = world load). Counters per 8-frame step
  (flip n=25 / quiet n=296): walkers_empty 156/137, of them card_tex 59/59 (~7/frame every frame: walkers read pages
  of card-written textures that never get a copy), capped 24/21, uncommitted 74/56, held 0; builder_empty 546/234;
  land_new 10/4, land_again 0.7/0.3, gone 15/5; merged runs 154k/128k. Nothing separates in a clean run (as expected);
  baseline for the flicker sample. rfe1 (EARLY_DEPTH=0) next.
- rfe1 (same + VICTORY_EARLY_DEPTH=0): FLICKER, 28 flips (f1383-3127). ssfg1 (EARLY_DEPTH=1) flickers too => early depth
  is neither cause nor cure.
- VERDICT of the counter (tools/rtc_flick_corr.py <run>: Spearman of |luma step| vs each rtcf counter over same-shot
  8-frame steps, f1300-3600): in the FLICKER run rfe1 no by-address counter follows the flips: walkers_empty/uncommitted
  rho -0.20, card_tex -0.10, capped +0.02 (cap never reached in rfe1: faulted_all ~1250), builder_empty +0.07,
  gone -0.06, land_new -0.03, land_again ~0; merged_runs +0.22 and reads +0.29 (dispatch counts: scene load, also +
  in no direction in the clean run rfa1, where walkers_empty/uncommitted +0.39 come from camera moves/cuts).
  => The flip is NOT driven frame to frame by the by-address memory model (walker zero pages, fault cap, packed
  landings/re-sends, structures gone, title bytes merged under flights). Nothing for the memory worker from this side.
- Look (ssfg1 f2863/2903): lit frames carry a bright halo around Lucia's hair = a SCREEN-SPACE pass (screen probes /
  spatial filter / temporal resolve: 34fb51b8 TemporalResolve, Primary_SpatialFilter, Primary_Shade, CacheScreenSpaceRadiance).
### HANDOVER (rtc, 5th hand, ~200k tokens)
- Branch local/rtc11 4451220a (diag only, VICTORY_RTC_FLICK). Runs rfa1 (clean), rfe1 (flicker 28), base ssfg1 (flicker 25).
  Tools: tools/rtc_flips.py (C=0.7 T=5 LO HI env), tools/rtc_flick_counters.py, tools/rtc_flick_corr.py.
- Next (counter, not by eye): name the resource that flips: per frame a card-side mean (tiny reduce pass, read back 8
  frames later) of the screen-space GI targets and the irradiance-cache pair, written by the programs above; the one
  whose mean steps with the picture is it; then who writes it in the flip frame. Mechanism class left after this run:
  card-side ordering of the GI passes (title barriers -> one global UAV barrier; enhanced barrier groups; queues merged
  across title queues by VICTORY_MERGE_SUBMISSIONS) and the temporal history the passes read (ping-pong selection).

## 12-01 01:xx (rtc, 6th hand): name the flipping resource. Branch local/rtc11 rebased on play-rt11x 4e80e589 (f475399b counter).
### Prior art, extended (upstream read 12-01: git logs of ext/ clones + GitHub issues/PRs, read only)
| where | what | bearing |
|---|---|---|
| VIctory #3750 + 2 updates (gtport646) | prison cell / diner bounce light dark per launch, can flip mid-run; 3 causes fixed: (1) CS_GenerateShaderBinOffsets 8dd8d739 as two 32-lane halves (hits rejected by shader-ID, stored 0); (2) compacted-size copy before the builder ran; (3) Box16/Box32Rehydration caa78b8c/28918b71 counted-in-threads partial groups on 32-lane hosts (garbage roots 41% -> 1.3%; IC cells with a room: diner 0 -> 233-411), VICTORY_COUNTED_HALVES; their missed case: v_cndmask selects by EXEC zeroing inactive lanes before DPP prefix sums | cafe black wall candidate. Ours: (1) paired form by default (emit/mod.rs paired_first, 11-28); (2) BVH_SIZE_ANSWER (play-rt9+); (3) lower.rs counted_in_threads + partial_active masks ballots/reductions/lane masks; the cndmask-by-EXEC case not verified yet |
| trustno1 #851 VICTORY_PROBE_NEUTRAL, #1995/#2138 probe fades/seams | probe values replaced/faded | band-aids (rejected class) |
| trustno1 #4501 | both prologue irradiance-cache PSOs prebuilt (a53a7977, b2efa9e5): a dispatch waited/dropped on a pipeline still being made | ours: check "dropped ... without a host pipeline" in flicker runs |
| trustno1 9a427c14 | DXR flicker: lighting swapped between two states every frame when GPU writes stayed on the card | HW-RT only |
| trustno1 #554 | CS_RaytracingResolve left out keeps old bytes in probes (builder off) | not ours (builder on) |
| miranda e0db187 / VI-BR-PORT 1c65319 | title barrier groups read; VICTORY_GROUP_WAITS picks which wait for earlier shader writes (default: every group waits) | ordering: ours waits on every group (unchanged) |
| trustno1 94282db7 VICTORY_UAV_FOLD (off) | folds a call's UAV barriers | perf, off |
| mandy ce55bf1c | reflections' guard follows the indirect CS_UpdateHistory | band-aid |
| mandy f9b84a42 findings | "the tour's rendered frames hold no flash" | n/a |
No upstream names an every-N-frames GI flip with the builder on.
### Lead to test: the 8-frame beat is OUR capture
- Diag runs save every 8th world frame (capture.rs wanted(): in_world every 8) and a saved frame is read back AT ONCE:
  host.rs present `read_now` -> Host::execute = "runs closed lists and waits for them, and with late for everything sent
  to the card before them, which is settled first". So every 8th frame is a full settle (flights landed, copy-backs).
  The flip meter samples exactly those frames; the play launcher clears VICTORY_CAPTURE (no settles).
- c?: VICTORY_CAPTURE_EVERY=<n> (0: no in-world shots); popwatch: `pop_luma` per frame (async read-back, no settle; now
  also for composed S presents). Plan: per-frame luma with EVERY=8 (do steps land on the settled frames?) and EVERY=0.
- Dump runs gisa/gisb (58ba4f73: dump_stat = raw means + hash + writer programs per texture per frame, frames 2384-2447,
  VICTORY_DUMP_PNG=0; every listed frame settles too): queued p2 00:54.
### Cafe black wall: intermittent, not every run
- Cafe = the shop interior f~1100-1300 (console v_978/984: cream wall lit, frame luma 40, wall 58). scratchpad cafe.py
  (rank-corr to xbsc1 f1232/1184): RT-on S runs 34-41 (xbsc1 39, p11ua1 37, rfa1 40, brlc1-4 34-41), RT off 45;
  ssfg1 f1127 23 (wall 25) = dark. ssfg1 also flickers in the office: same-run state, to check in the dump runs.
- gisa1 (58ba4f73, dump window f2384-2447, every frame settled + ~1.5 s wall per frame): flickers before the window
  (21 flips by rtc_flips.py C=0.7 T=5); in the window the picture runs away: luma 40 (f2384-2390) -> 60-94 -> 117-197 ->
  255 (f2442+), wrecked after it. Nearly every lighting/post texture follows (rho .9+: luminance pyramid 7x4..960x540
  R11G11B10, 640x360 R32_UINT chain, 1920x1080 RGBA16F): the dump window is too intrusive (dt of seconds) to name a
  source. Tool: tools/rtc_dumpstat.py <run> [a-b]. Cafe in gisa1 lit (median 40, wall 45-104) while the office flickers:
  the cafe dark state is NOT the flicker's run state; ssfg1 (the only dark-cafe run) is the only FG-on RT S user-save run.
- Queued: gisb (10b5ea79: pop_luma 60-500 s + same dump window), gic (EVERY=0: no settles, pop_luma), gfg (FG on, pop_luma).
  Tool: tools/rtc_popluma.py <run> [a-b] (flips = luma step >= T reversed within W frames; steps on/after saved frames).
### RESULT gisb1 (pop_luma, every frame, no wait): the flip is a SAWTOOTH, the 8 is our sampling
- Office f2080-2383: whole-picture luma RAMPS UP ~+1/frame from ~30 to ~44 over 10-30 frames, then DROPS ~10-14 in ONE
  frame, then ramps again (drops at f2092, 2114, 2126, 2134, 2174, 2238, 2254, 2284, 2305, 2319, 2328: irregular,
  NOT on the saved/settled frames: 7 of 51 steps on a saved frame, 135 saved of 859). Saved frames every 8 alias that
  into "flips every 8 frames". Look: ramp top f2280 = background wall lit warm (+ hair halo); right after a drop
  f2288 = wall dark = clean runs (rfa1) = console v_1014.
- Reading: a temporal GI accumulation GAINS energy frame over frame (loop gain > 1) and something RESETS it at irregular
  intervals; without resets it runs away: both dump windows (every frame settled, 1.5 s each) climb to white (gisa1
  40 -> 255 in 58 frames). Clean runs: no ramp (wall dark, as console). Same programs/sizes/translations in flicker and
  clean runs (rfe1 vs rfa1 log lines). By-address counters at the drops: nothing (rtcf at drop frames = quiet frames).
- GI ping-pong pairs (gisa1 dump, before the runaway): distinct resources, written odd/even frames as expected (irradiance
  cache 1280x2560 R11G11B10 a53a7977 + R16F b58eb3ca/c519f7a7; 2304x576, 2048x512, 1280x320 R32_UINT; 2048x120): no
  aliasing of a pair, no twin left unwritten.
- Quarters (pop_luma q = TL,TR,BL,BR; gisb1 f2271-2331): only the RIGHT half ramps (TR = the background wall behind Lucia
  17 -> 55 in ~12-25 frames, BR 20 -> 45), the left half stays (TL 47-49, BL 30-32) => NOT exposure (global), a local
  GI term. The ramp is ~LINEAR (+1.5/frame on TR), the drop to 17 is one frame: an accumulator that ADDS each frame
  without decaying (like lerp(h,s,a) done as h + a*s, or a weighted average with a wrong weight/count), reset when the
  title rejects the history. Candidates to check next (not read yet): the temporal resolve's history weight/count
  channel (34fb51b8 TemporalResolve, CacheScreenSpaceRadiance), VOP3 accumulator neg/abs modifiers (trustno1 1799baa6
  "v_fmac/v_mac's accumulator takes its VOP3 abs/neg bits": check ours), and what decides per run (40 %).
### HANDOVER (rtc, 6th hand, ~200k tokens) 12-01 ~01:45
- Branch local/rtc11 (worktree ext/wt-rtc11) on play-rt11x 4e80e589: f475399b rtcf counter, 58ba4f73 dump_stat
  (VICTORY_DUMP_TARGETS + VICTORY_DUMP_PNG=0), 10b5ea79 VICTORY_CAPTURE_EVERY + pop_luma (VICTORY_POP_WATCH=<s>-<s>,
  composed S presents too), be65804b VICTORY_FMAC_MODS=1 (port trustno1 1799baa6: VOP3 v_fmac/v_mac accumulator
  abs/neg; OFF by default, in the shader-cache key; cargo check clean; no T1/T3/T4 yet).
- Metric: tools/rtc_popluma.py <run> [a-b] (per-frame, no settle) + the TR quarter ramp; rtc_flips.py on saved frames
  only aliases the sawtooth. Dump windows (rtc_dumpstat.py) run away to white: not usable to name a source.
- Queued: gic (EVERY=0, pop_luma 60-400 s, world+110): does the sawtooth live without any settle? gfg (FG on): the cafe.
- Next: (1) offline: which programs change with VICTORY_FMAC_MODS=1 (translate both ways; are 34fb51b8 / a53a7977 /
  CacheScreenSpaceRadiance / Primary_* among them?); if yes, A/B 2 runs a side with pop_luma (judge: no TR ramp,
  rtc_popluma flips 0) + T1/T3; (2) if not: async per-frame stats of the GI history pair (copy at the writer's list
  close into a frame ring, harvest 8 frames later, no settle) to find which buffer ramps first; (3) what resets it
  (irregular 10-30 f) and what makes 40 % of runs ramp at all (same translations in flicker/clean runs).
- Cafe black wall: intermittent (ssfg1 only: FG on); gisa1 office flickers with a lit cafe -> separate state; gfg checks FG.
- gic1 (10b5ea79, VICTORY_CAPTURE_EVERY=0: no settles at all, pop_luma): SAWTOOTH PRESENT, stronger: TR quarter 11-13 ->
  55-58 in 10-20 frames, one-frame drops (f2608, 2616, 2630, 2648, 2665, 2695, 2714, 2729, 2737, 2745); rtc_popluma 47
  flips f1300-3400. => the settles are neither cause nor cure; the "every 8 frames" is only the saved frames' sampling.

## 12-01 01:2x (rtc, 7th hand): VOP3 v_fmac accumulator modifiers (be65804b VICTORY_FMAC_MODS=1)
- T1 be65804b (switch off = default): PASS (lap gate 302 s; 2717 translations changed vs the old 01e44d3 baseline, as for
  every rt11 commit; 0 lost).
- Spec (ext/sdk/amd_isa/amdgpu_isa_rdna2.xml): V_FMAC_F32 ENC_VOP3 lists VDST, SRC0, SRC1 only (no SRC2 operand);
  VOP3 ABS/NEG: "If NEG[N] set, take the floating-point negation of the N'th input operand". The accumulator read of D
  is implicit: the spec does not say whether ABS[2]/NEG[2] apply to it. Evidence must come from the title's code
  (AMD's compiler sets the bits only if the hardware honours them).
- gfg1 (FG on, 10b5ea79): cafe lit (10 cafe frames f1150-1230, luma median 37.1; ssfg1 28.1, rfa1 39.8) => the dark
  cafe is not FG's; office sawtooth present (gfg1 f2600-2610: TL 36 -> 55 then 38 in one frame).
- Tool: tools/rtc_sawtooth.py <run>... [-ra-b]: teeth (rise >= 8 over 12 frames, mostly monotone, then a one-frame
  drop >= 8) per quarter from pop_luma. gfg1 83, gisb1 51, gic1 77 (all flicker runs; no clean pop_luma run yet to
  calibrate cuts/pans).
- VERDICT FMAC_MODS (offline, no game run): NOT the cause, and a no-op for this title. Laptop lane rtc11, data/shaders_all
  (25,889 containers, 25,687 programs) translated with VICTORY_FMAC_MODS unset vs =1 at host wave 32: 0 emitted hashes
  differ (GI programs 34fb51b8, a53a7977, b58eb3ca, c519f7a7, e6d8226a, 2fe07814, 27eda70a, ... all in the corpus).
  Disassembly (victory shader-info --disasm, scratchpad macbits.py): 410,820 VOP3-encoded v_fmac/v_mac/v_fmac_legacy
  in shaders_all + 77,209 in shaders_v2 (run dumps): ABS[2] set 0, NEG[2] set 0 (ABS/NEG on src0/1: 2,925 / 368,676),
  SRC2 field 0 in every one. The title's compiler never sets the accumulator's modifiers, so be65804b changes nothing;
  the spec does not define them for MAC either. Leave it off (or drop it); no T3/T4/game runs needed.
- Next (step 3): 0ea34711 diag VICTORY_GI_WATCH=<s>-<s> (+VICTORY_GI_PROGS, VICTORY_GI_STRIDE): per frame, at the
  present, copies every texture the GI passes (40 writer programs by default) wrote that frame into read-back buffers
  and logs `gi_stat f= res= WxH fmt= w=<writers> mean=r,g,b,a q=TL,TR,BL,BR bad=` from a thread once the submission
  ran (no wait). T1 PASS (windows play + diagnostics compile). Run giw queued p2 01:37 (user save, gic env + GI_WATCH).
- f0c63dbe: gi_stat also reads R8G8_UNORM and R8/R8G8/R16 integer formats raw (34fb51b8 TemporalResolve writes a
  1280x720 R8_UINT and an R8G8_UNORM: a history count/age candidate). giw requeued on f0c63dbe p2 01:48 (parking a
  swsmoke label needs `runq_stop.sh 'swsmoke\ giw'` from a script file: the Bash tool collapses `\`).
- Tool: tools/rtc_gistat.py <run> [a-b] [TL|TR|BL|BR]: per GI texture and statistic (rgb, alpha, quarters), Spearman of
  its frame steps with the picture quarter's steps at lags -3..+3, and how many picture drops it drops with.
- RESULT giw1 (f0c63dbe, user save, gic env + GI_WATCH 60-400 s, stride 4; COLD cache 49.8 ms/f; flicker: 82 teeth,
  gi_stat on 2450 of f1031-3565). Office f1640-2100 (picture quarter BR, 21 drops >= 8), tools/rtc_gistat.py:
  - SAME FRAME as the picture (lag 0): 0x..5850 1280x720 R11G11B10 written by 63381c32 SpatialFilter_Std, ff6fdf23
    SpatialFilter, 34fb51b8 (rho .91, drops with the picture 18/21; qBR 0.6 -> 4.9 then 1.2 in one frame) and
    e6d8226a CacheScreenSpaceRadiance's 640x360 R11G11B10 (rho .98; every other frame).
  - ONE FRAME LATER (lag -1, rho .89-.94): 34fb51b8's 1280x720 R32_UINT (R9G9B9E5) outputs (..ee10, ..ec30, and
    ..bd070/..bc440 shared with 71883e40): they consume the frame before and drop a frame after the picture.
  - NO sawtooth: 34fb51b8's state pairs (R8_UINT ~100-105, R8G8 ~0.70, R16F ~-1.4 / 0.70), the SpatialFilter RGBA16F
    ..5760, irradiance cache 1280x2560 pairs, Primary 2048x512/2304x576/1280x320/768x192. Screen-probe Inject
    6bb493a3 / RadianceSpatialFilter 8cb27ccf write only on a few frames (1863-1883, 2016-2051), not at the drops.
  - Reading (not proven): a screen-space radiance FEEDBACK loop with gain ~1: picture -> CacheScreenSpaceRadiance (f)
    -> 34fb51b8 probes (f+1) -> spatial filters -> GI ..5850 -> lighting -> picture; a linear ramp = an integrator
    (bounce energy not attenuated: albedo/exposure factor of the cached radiance, or the cache read as this frame's
    instead of last frame's). The RESET is in ..5850 at frame f itself (its R9G9B9E5 inputs are still high at f).
    The history count/age textures do not ramp: not a "count lost" accumulator.
### HANDOVER (rtc, 7th hand, ~170k) 12-01 02:2x
- Branch local/rtc11 (ext/wt-rtc11): + 0ea34711 / f0c63dbe diag VICTORY_GI_WATCH (gi_stat). be65804b FMAC_MODS: no-op
  for this title (drop it or leave off). Tools: rtc_sawtooth.py, rtc_gistat.py, rtc_giseries.py (<run> <a-b> <Q>
  <res-suffix>[:stat]...).
- Next: (1) which of the three writers of ..5850 (63381c32, ff6fdf23, 34fb51b8) makes the drop and the climb: a
  per-DISPATCH readout (copy after each writer's dispatch on the title list, same read-back thread) for the office;
  (2) the loop gain: CacheScreenSpaceRadiance's output vs its input (the lit picture) and who reads it (f22a76fc
  TraceRays / b48d48f8 RayMiss?): check its exposure/pre-exposure constants (root constants per frame) against the
  frame they come from; (3) the CPU-reference check (wave_interp) of e6d8226a, 63381c32, ff6fdf23, 34fb51b8 on a
  capsule of the office (none of them is in the farm's capsules: farm/summary.md has no hit) = is any of the loop's
  passes translated wrong; (4) a clean pop_luma run for calibration (all 5 pop_luma runs so far flicker).
- Cafe: gfg1 (FG on) lit; the dark cafe was ssfg1 only.

## 12-01 02:xx (rtc, 8th hand): exposure/constants of the screen-radiance loop
- Upstream (clone logs + gh issue search VIctory/foxhound, read only): no issue/commit on exposure/pre-exposure with
  DLSS/FSR or a GI feedback ramp. Related only: mandy 2441991ca (loose-LDS lowering broke the exposure histogram:
  white blowouts; ours: not that path), VIctory docs 2e3443608 (PS_CalculateExposure adapts from a previous-exposure
  texture), victory-gta6 a6c2dc34/8808916f (DLSS exposure from the scene: reverted).
- DLSS path (dlss.rs): title creates FSR with flags 0x29 (HDR | DEPTH_INVERTED | AUTO_EXPOSURE); DLSS gets
  use_auto_exposure and the title's pre_exposure; its output goes to the title's output texture only. No title
  exposure resource is written or replaced by us (code read; runtime values: gix).
- Code read (title ISA, shaders_all, victory shader-info --disasm on the laptop):
  e6d8226a CacheScreenSpaceRadiance: 2x2 loads of the 1280x720 picture input (t84) x s24, Karis weights
  1/(1+lum*E) with E = a 1x1 texture (t65, loaded at 0,0), average x s25, store 640x360 (u45). s24/s25 = dwords 0/1
  of a raw buffer t90 (stride 16). ff6fdf23 SpatialFilter: every radiance sample x t90[0], Karis 1/(1+lum*s73),
  inverse Karis 1/(1-lum*s73), result x t90[1]. So t90 = (to linear, back to pre-exposed): the loop's gain per pass
  is t90[0]*t90[1] (console: 1, or E_now/E_prev while exposure moves). Prime suspect: t90's values as the card sees them.
- ffd3d68a/b057aa97/ee9cc9a1 diag (local/rtc11): dlss_disp (pre_exposure, reset, upscaler textures read back under
  tags d1550000+i), gi_read (each watched reader's SRV textures once: size, fmt, last writer), gi_stat r=/lw=,
  gi_buf (title memory's first 8 dwords of every buffer view a watched reader reads, per frame, + last UAV writer),
  gi_bufc (the same 8 dwords of the host copy, copied at the present, read back without a wait).
  VICTORY_GI_READS (default e6d8226a,34fb51b8,63381c32,ff6fdf23). Run gix queued p2 (giw env + reads incl. f22a76fc,b48d48f8).
- 34fb51b8 TemporalResolve (ext/shader_dumps container, disasm on the laptop): no t90/t65; reads raw buffers t92/t93
  (stride 16, same family). History samples x t93[0], Karis 1/(1+lum*k), then lerp toward the current frame
  (h + (c-h)*a): t93[0] = the history's re-exposure (console: E_now/E_prev). If it sits > 1 the history gains every
  frame. gix logs t92/t93 too (34fb51b8 is a watched reader).
- RESULT gix1 (ee9cc9a1, user save, giw env + reads; flicker: 78 teeth, rtc_popluma 41 flips): EXPOSURE RULED OUT.
  tools/rtc_gibuf.py gix1 <a-b> [Q] (SHOW=<addr suffix> prints a buffer's series).
  - t90/t92/t93 = two 16-byte buffers 0x1dd63ffd0/..ffe0 (ping-pong), written by 3fe821a8 every frame:
    (E, 1/E, 8, 0.125) with E ~119-135 in the office; d0*d1 = 1 exactly in all 1074 frames; E moves <= 1 %/frame
    and smoothly through the ramps (f2160-2330: E 135 -> 119 -> 125 while the picture saw-tooths 17 -> 42 -> 18).
    Host copy (what shaders read) = the GPU's newest; title memory lags one ping-pong cycle (normal copy-back).
  - dlss_disp: pre_exposure = 1.0 every frame (2256 dispatches), reset 0; the title gives no exposure texture to the
    upscaler (AUTO_EXPOSURE); DLSS writes only the title's output texture. Nothing of ours touches the title's exposure.
  - gi_read: e6d8226a CacheScreenSpaceRadiance reads 0x18640445140 1280x720 RGBA16F = the upscaler's COLOUR INPUT
    (tag d1550000; last writer 5c6224a6), the 1x1 R32G32B32A32F exposure texture (98bd9f9a, ping-pong) and the E buffer.
  - rtc_gistat gix1 1640-2400 BR: same-frame rho with the picture: DLSS output .97, e6d8226a 640x360 .96, colour input
    .93, GI texture ..aded00 (34fb51b8+63381c32+ff6fdf23) .78; 34fb51b8 R9G9B9E5 outputs lead by one frame (lag -1 .88).
  - Cold/warm cache does not separate flicker from clean runs (most of both are warm NOANCHOR).
- Next (queued p2 02:45): gis (0e2952a0 gi_step: the 1280x720/640x360 R11G11B10 targets of 34fb51b8/63381c32/
  ff6fdf23/e6d8226a copied on the title's list right before each writer's dispatch) = which writer climbs/resets.
- gis1 (0e2952a0) INVALID: device lost f1318 in a list of 63381c32/ff6fdf23 = my diag (step read-back buffers read
  at the present and recycled/released before the title list that copies into them had run). 566f3fac: step copies
  read in read_backs() after their own list ran (HostList::after_run; held until list reset). gis requeued p2 03:19.
- RESULT gis1 (566f3fac, flicker: 78 teeth; tools/rtc_gistep.py <run> [a-b]): THE RAMP AND THE RESET ARE BOTH
  34fb51b8 TemporalResolve's. Per frame the GI texture (1280x720 R11G11B10, one resource) is written in order
  34fb51b8 -> 63381c32 -> ff6fdf23; the spatial filters keep its mean (sf/tr 0.99-1.01, 1.03-1.13 only right after a
  reset). 34fb51b8's output/input = 1.04-1.5 every frame of a ramp (f2300-2311: 1.06 -> 2.78, ~+0.13 a frame, additive-
  looking), then one frame 0.10-0.34 (reset to ~0.3-0.45 = the clean/console level) at irregular intervals (2312, 2317,
  2328, 2338, 2345: 5-11 f). The cache (e6d8226a 640x360) follows the picture one frame later (0.26 -> 0.65 in a ramp):
  the loop is picture -> cache -> probes -> TemporalResolve (gain > 1) -> GI -> picture.
- ISA of the blend (34fb51b8 @0x1574..0x162c): hist = gather(history) * t93[0] (E), w = 1/(1+lum*k),
  out = cur + (hist*w - cur) * a (v_fma with NEG on src2, then v_fmac); a = v34*v35*v10. Not read yet: where a and
  the history validity (the reset) come from; which history pair (R9G9B9E5 1280x720, ..ee10/..ec30 in giw1) it reads.
- Queued p2 03:51: rtcg (capsule of 34fb51b8/e6d8226a/63381c32 at frame 2300, 2 frames, before/after textures,
  ext/caps/rtcg1; pop_luma on to confirm a ramp there). Next hand: `bash capsule_check.sh ext/caps/rtcg1` =
  wave_interp (console semantics) vs our card output for 34fb51b8 in a ramp frame: equal -> inputs/ordering (history
  pair, lerp weight inputs); different -> translation of TemporalResolve (input-dependent, since 40-60 % of runs).
### HANDOVER (rtc, 8th hand, ~170k) 12-01 03:55
- Branch local/rtc11 (ext/wt-rtc11) 566f3fac: diag only (dlss_disp, gi_read, gi_buf/gi_bufc, gi_step; HostList::
  after_run). Tools: rtc_gibuf.py, rtc_gistep.py (+ rtc_gistat/rtc_sawtooth/rtc_popluma). No fix yet; no switch.
- Exposure/pre-exposure/DLSS: ruled out (gix1). Spatial filters: ruled out (gis1). Culprit pass: 34fb51b8.
- Cafe dark wall (ssfg1 only, 1 run): not looked at this hand (separate case).

## 12-01 04:0x (rtc, 9th hand): capsule of TemporalResolve
- rtcg1 (566f3fac, capsule f2300-2302 of 34fb51b8/e6d8226a/63381c32): a CLEAN run (rtc_sawtooth 2 teeth f1300-2510; office
  q steady at f2300) and the check is VOID: all 3 dispatches are indirect; the interpreter took the card's arguments from
  the before-state = zeros (no clamped-record read-back on rtc11) -> 0 groups -> "interp: equal" means nothing. With
  WAVE_INTERP_INDIRECT=blob (title's args 9864,1,1, likely stale) it stops at pc 0x29c: stencil plane not captured.
- 777c0f73 (local/rtc11): ported from local/capture-cg eaaf443a (stencil planes), 5df647f7, ce056da7 (clamped indirect
  record read back as copy u64::MAX - 4). cargo check OK. Run rtch queued p2 04:00 (same env, frames 2296+5,
  ext/caps/rtch1). Plan: capsule_check + WAVE_INTERP_LANE one-pixel trace on the office wall (TR quarter) in a ramp frame.
- ISA notes (34fb51b8): the history blend is a lerp, out = cur + (hist*w - cur)*a (Karis space, k = cb[0x90] x 1x1 tex),
  so with a <= 1 and bilinear weights summing <= 1 it cannot exceed max(cur, hist): a gain > 1 needs a > 1, weights > 1,
  or a history scale t93[0] x t92_prev[1] != 1 (gix1: E-ratio, ~1). cur = t92[0] x probe, out = t92[1] x result.
  The R9G9B9E5 output goes to table entry 0x2e0 or 0x2c0 (+ 0x280/0x2a0) by a cbuffer word (cb s[60:63] +0x2c,
  s51), packed store 0x260 or float store 0x320 by cb2[0x2a0]: a per-frame PARITY chosen by constants, history read
  through other entries (0x0a0/0x1a0 gathers): if constants and tables come from different frames the pair
  goes out of phase (a per-run state would fit 40-60 %). To read from the capsule.
- rtcg1 TR bindings (textures.jsonl, copy id = 1<<62 | table slot<<32 | dword offset): UAV entries 0x2c0 and 0x2e0
  are ONE resource, 0x280 and 0x2a0 one, 0x260 and 0x320 one (all R32_UINT 1280x720): the cb[0x2c] selection (=1 at
  f2301) changes nothing in this frame. History SRVs (R9G9B9E5, fmt 67): 0x0a0, 0x120, 0x1a0, 0x1e0. Title memory holds
  our 'vVIE' handle descriptors, not V#s (decode via views.jsonl only). Tool: scratchpad rtc9/capread.py <cap> <va> <len>.
- KEY (gix1 re-read, gi_stat r= lines): TemporalResolve's per-pixel input X = a 1280x720 R11G11B10 it reads (TR quarter),
  last writer 940c2635 = CS_FinalGather (tile-list indirect, 8x4 groups over 16x16 tiles; 2dc364df = list at 0,
  940c2635 = list at +tiles(80x45)). X is ~5-7 in every ramp frame and ~0.2-1.6 exactly at the reset frames (2288-91,
  2306, 2311-12, 2323, 2330, 2333-34, 2339), partial per quarter at some (2307 TR 4.4 / BR 0.5). The GI ramp is TR
  following a too-bright X (lerp toward cur); the reset is X being right for a frame. Clean rtcg1: X TR-quarter 0.50,
  GI 0.53 (captex.py). => the fault is upstream of TR: FinalGather's output (or what it reads) ~10x too bright in most
  frames of flicker runs. TR is NOT the culprit (rtch parked; superseded).
- Queued p2 04:14: rtci (777c0f73, capsule f2294 x4 frames of 34fb51b8, 940c2635, 2dc364df, e6d8226a; clamped
  indirect records, stencil): FG args + tile list + X before/after each FG dispatch + interp verdict of FG.
  Tools: scratchpad rtc9/captex.py <cap> <seq> <copy id hex> [before|after] (quarter means R11G11B10/R9G9B9E5/RGBA16F).
- RESULT rtci1 (777c0f73, flicker run: 55 teeth; capsule f2294-2298, 16 dispatches; per frame 2dc364df -> e6d8226a ->
  940c2635 -> 34fb51b8, i.e. FinalGather runs BEFORE TemporalResolve). FG writes X at table entry 0x180 (R11G11B10,
  TR reads it at 0x160), Y at 0x1a0, R9G9B9E5 at 0x1c0/0x1e0 (one resource). 2dc364df (list at 0) writes nearly all of
  X; 940c2635 (list at +3600 tiles) a few tiles.
  - Interp first ran every pixel down the sky path (depth view of the D32S8 resource had no captured state: the capture
    reads a read-only resource back once a frame under its first view, here the stencil view). Fixed in the tool:
    local/capture-cg 37719895 (wave_interp: a view without state takes the same dispatch's before-state of its
    resource). Laptop lane rtccap = local/capture-cg 37719895 (sync-src done).
  - VERDICT (interptex.py, card = in-game after-state, interp = console semantics on the same captured inputs), X:
      dark frame  138: card q 1.32,0.56,1.00,2.19  interp 0.90,0.30,0.72,1.14
      bright frame 210: card q 1.86,5.12,2.88,2.76 interp 1.09,0.82,0.66,0.99 (TR quarter p50 1.78 vs 0.45, p90 14.9 vs 2.0)
    Pixel (1000,100) in 210: card 6.44, interp 1.00 (stored at pc 0x24b0, group 3819 lane 0; console trace in scratchpad
    rtc9/rtcl210.trace, WAVE_INTERP_LANE=3819,0,0,0,0). Clean runs: X TR quarter ~0.35 (rtcj1 p50 0.354, rtcg1 0.50).
    => the card's FinalGather output exceeds console semantics by an input-dependent factor (1.5x to 6x on means, up to
    ~20x per pixel), largest in the frames the picture ramps. DIFFER branch: translation (or a card-side binding) of
    2dc364df. Caveat: capsule inputs read by address may still be incomplete; per-pixel sample patterns differ even in
    the dark frame. 2dc364df ISA has no cross-lane ops; 285 v_mul_legacy_f32 (lowered via legacy_mul), exp/log/rsq/sqrt,
    5 image_sample_l + 2 image_sample_lz.
  - Card replay on the laptop (lap.sh replay; rtc11 lane: its old capsule_replay writes nothing; rtccap lane: writes
    zeros to X = same depth-view gap on the replay side, and the replay keeps no output bytes) = no card-side data yet.
- rtcj1 (777c0f73, GI_WATCH + GI_READS/STEPS for FG, STOP_AT f2700): a CLEAN run (1 tooth) -> clean baseline only.
  FG inputs (gi_read): G-buffer RGBA8/R10G10B10A2/R32F/D32S8, 1024x2048 BC (f95), 2048x2048 f80, 1536x1748 f56,
  2048x120 R9G9B9E5 probe atlas (ping-pong), 80x45 R8, 1x1, and ~10 buffers by address (lw 39f0e9ae ActivateRays,
  51b2cf55, 3fe821a8 E buffer).
### HANDOVER (rtc, 9th hand, ~175k) 12-01 06:00
- Culprit moved upstream: CS_FinalGather 2dc364df (and 940c2635), not TemporalResolve. TR is a correct lerp toward a
  too-bright X; its "reset" is a frame where FG's X is near right.
- Branches: local/rtc11 777c0f73 (capsule ports: stencil planes, clamped indirect record, no leaked args);
  local/capture-cg 37719895 (interp depth-view fallback). Scratchpad rtc9/: capread.py, captex.py, interptex.py
  (card vs interp texture means from a writes.idx), cmp3.py, rtcl210.trace, disasm rtc_34fb/rtc_2dc3/rtc_940c.txt.
- Next: (1) card-side values of 2dc364df on capsule rtci1 dispatch 210: fix capsule_replay (capture-cg) the same way
  (a view without state -> same dispatch's state of its resource) and make it keep its output bytes (writes.idx like
  the interp), replay 210 on the laptop 4070 (lap.sh replay rtci1 210, lane rtccap) and on the PC (capsule_check card
  step, CAPSULE_WT=ext/vg6-capcg); if the replay reproduces the bright X, bisect the translation by storing an
  intermediate (lane trace values at 0x24b0 data .376/.345/.284 vs card) - candidates by the trace: the probe SH
  buffer loads (buffer_load_dwordx4 stride 56 at 0x1784/0x1934), image_load x5 at 0x12f0-0x1320, image_sample_l at
  0x1d60, exp/log pow chains; (2) if the replay gives the interp's value, the in-game inputs differ from the
  captured ones (ordering/race of a by-address buffer: who writes it late) - capsule who-wrote on those buffers.
- Queue: nothing of mine queued (rtch parked: superseded by rtci).

## 12-01 06:0x (rtc, 10th hand): card replay of FinalGather + card-side taps
- Branch local/rtc12 (worktree ext/wt-rtc12) = rtc11 777c0f73 + capture-cg's 6 card-replay commits (capture side kept as
  rtc11) + 87c096f9 (replay: a view without state takes the same dispatch's read-back of its resource; planar depth-stencil
  textures upload both planes, SRVs take the title's PlaneSlice/plane format; each judged copy kept as
  `<out>/<seq>.<copy hex>.bin`) + b9513ce4/897e6553 (VICTORY_CAPSULE_PATCH=<pc>:<dword>,... patches the parsed native
  code in test builds = card-side taps). Same translator as the rtci1 game build.
- Laptop lane rtc12: `lap.sh replay rtci1 210` (Wine/vkd3d 4070, spelled-out float forms). Taps: harness/lap/rtc_tap.sh,
  rtc_taps.sh (on the laptop: ~/sandbox/wine/). Scratchpad rtc10/: reptex.py (before/card/interp/replay quarter means +
  pixels), dist.py, atlas.py (R9G9B9E5 mips around a coord), tapx.py, raw.py.
- RESULT replay 210 (bright): X TR quarter card 5.12 / REPLAY 3.20 / interp 0.82; 138 (dark) TR 0.56 / 0.53 / 0.30. The
  replay reproduces the bright X on the same captured inputs => the card program (translation) differs from console
  semantics, not inputs/ordering. Outliers: pixels interp ~0.005, replay 50-80, card 50-80 (e.g. (453,484), BL quarter).
- Pixel (453,484) = group 19786 lane 5 (tile list title copy 3548, entry 2473 = tile (448,480); s6 = 8*entry + sub).
  Interp trace rtc10/l19786.trace: X = specular probe sample, image_sample_l of the 2048x120 R9G9B9E5 probe atlas
  (0x278) at lod 1 and 0, lerped (0x2020-0x24b0). Card taps (X store redirected to the R32_UINT target by patching
  0x1f68 FA000180 -> FA0001E0, v11 <- tapped VGPR): lod-0 sample 26.8 (interp 0.0018), multiplier v3 = 1 (same), sample
  coords card (0.551981, 0.170692) vs interp (0.5510254, 0.19065543): the reflection direction / octahedral coords differ.
- TAP BISECT (pixel (453,484), dispatch 210): every input of the X block at 0x2080 equals the interp (v0/v1 = 453/484,
  v3, v5-7 view vector, v12-15 G-buffer texel, v16 probe word, v28); 0x2134 and 0x2194 all equal; first difference at
  0x2210 `v_fmac_f32 v24, v5, v14 mul:2`: card -1.7735 = 2 x interp -0.8867. The INTERPRETER is wrong: capsules record
  MODE.IEEE=1 (default; containers carry no RSRC1 float mode) and wave_interp then ignores omod (as hardware does with
  IEEE set), but the title's compiler emits omod (2*dot(N,V) of a reflection, 2dc364df @0x2210/@0x2518, 940c2635 x2), so
  its programs run with IEEE clear. Fix: local/capture-cg ed5656cf WAVE_INTERP_IEEE=0|1 overrides the capsule's launch
  (default unchanged; capture-lane call: record ieee=false for this title). => the 11-30/12-01 "card 5.12 vs console 0.82"
  verdict (9th hand) is VOID: the interp's specular reflections were wrong.
- Capsule caveats found: (1) dispatches of two title frames interleave in one recording frame (tables 0x23d16200 vs
  0x23d17200: 138/270/333 one frame, 210/274/309 the other); the capture reads read-only textures once per RECORDING frame,
  so 210's G-buffer/depth/stencil are 138's (previous title frame). (2) 138's CBs 0x1f532fc00/0x21276ed80/0x2139eaa00/
  0x1f435f900 changed between record and submit (labels table-at-submit DIFFERS; AT_SUBMIT copies exist), replay and interp
  use the record-time bytes. Clean dispatches (fresh textures, tables same): 419, 557.
- Replay 419/557 (fresh inputs): card X mean 2.66/4.63, REPLAY 1.23/0.18: the replay is far darker than the game; its R8
  flag output (0x58) has bit 0x80 (= v_cmp_eq v30==0 @0x12e0: no valid probe sample in loop 0x820-0xbb0) on nearly every
  pixel where the game has 0x7f => the replay's by-address probe inputs are not the game's (replay binding gap), so the
  replay alone cannot judge 2dc364df; interp (IEEE=0) of 138/210/419/557 running (laptop out/rtc10/n<seq>).
- VERDICT (2dc364df translation): interp with WAVE_INTERP_IEEE=0 vs card replay, same capsule inputs (rtci1 210): means
  2.364 vs 2.348, quarters within 1 %, 0.000 of texels differ > 10 %, outlier pixel 81 vs 81. FinalGather's translation
  gives console semantics; the 9th hand's DIFF was the interpreter's omod bug. Both differ from the GAME's X (TR 3.2 vs
  5.12) because the capsule's inputs are not the game's: (1) FG's probe buffers are shadow copies (480 0x1fbf10000 SH
  3680x56 B, 484 0x1fbf42500 records 3680x12 B, 489, 655) captured as title bytes only: before-state read-backs cover only
  DECLARED-written pieces by default (capsule_cap buffer_back, VICTORY_CAPSULE_AFTER_DECLARED); the card writes them;
  (2) textures read once per recording frame (stale across title frames). Re-capture queued p2 06:36: rtck (local/rtc12 =
  rtc11 game code, rtci env + VICTORY_CAPSULE_AFTER_DECLARED=0 + VICTORY_CAPSULE_READ_TEXTURE_EVERY=1, ext/caps/rtck1).
  Then replay vs game X on true inputs: equal -> FG right, the brightness comes in through its inputs (who writes 480/484);
  different -> a host-side binding of FG in the game (the replay binds its own views).
- rtck parked (only queued); re-queued as rtgk p2 06:38 (same env, ext/caps/rtgk1) with the screen-probe chain added to
  VICTORY_CAPSULE_ALSO: 6bb493a3 Inject, 17e73620 PrefilterRadianceMips (writes FG's SH 0x1fbf10000/0x1fb0d0000 ping-pong),
  51b2cf55 ResponsivenessSpatialFilter (0x1faefd800/..ace0), 39f0e9ae ActivateRays (records 0x1fbf42500/0x1faef0060),
  b538852f ActivateProbes. FG's per-frame by-address reads (rtcj1 gi_buf): those + E buffer 3fe821a8 + tile list
  bad01f53 + 0x16c0870000 (Inject). Script: scratchpad rtc10/q_rtgk.sh.
- Replay vs fixed interp, rtci1 (same capsule inputs), all four FG0 dispatches: 138 1.077/1.083, 210 2.348/2.364,
  419 1.227/1.238, 557 0.178/0.178 (replay/interp means), 0.000 of texels > 10 % apart each. NVIDIA float forms
  (06bd13e4 VICTORY_CAPSULE_HOST_NVIDIA=1) give the same replay bytes.
- rtgk1 (07:09, local/rtc12 = rtc11 game code, AFTER_DECLARED=0 + READ_TEXTURE_EVERY=1; 30 dispatches f2294-2297, buffer
  befores present, no stale textures; FLICKER run: rtc_sawtooth 46 teeth f1300-2582): FG0 136 on TRUE inputs: game X mean
  1.0555 (q .70/.92/2.35/.25), REPLAY 1.0549 (q .70/.92/2.35/.25), median ratio 1.000 (per-texel noise pattern differs,
  63 % > 10 %; statistics equal). => FinalGather (translation + bindings) is RIGHT; the brightness enters through its
  inputs. Next: the probe chain on true inputs (lap.sh replay rtgk1: every dispatch vs the game's after-states).
- rtgk1 all 30 dispatches replayed alone on captured (true) inputs vs the game's after-states (lap.sh replay rtgk1,
  laptop ~/sandbox/replay/rtc12/rtgk1): BYTE-EXACT where the capture is complete: CacheSSR 161/288 (2800 pieces each),
  Inject 206 (419), FG0 136 (statistics equal, see above), FG1/TR/Prefilter 403/454/ActRays small pieces equal. Differ only
  where the capture ran out of read-back budget (`closed`: skipped=561): Inject 754 had 4 of 18 befores and texture 0x68
  without before-state ("missed" pieces the game changed in ActRays' records 0x1faef0060 = later work in the after read);
  Prefilter 837 reads 754's output. => the screen-probe chain + FinalGather + TemporalResolve translate and bind right;
  the energy gain of the flicker loop is NOT in these programs' translation.
### HANDOVER (rtc, 10th hand, ~190k) 12-01 07:3x
- Tools: local/rtc12 (ext/wt-rtc12) 06bd13e4: card replay with depth-stencil planes, same-dispatch view states, kept
  outputs, VICTORY_CAPSULE_PATCH taps (test builds), VICTORY_CAPSULE_HOST_NVIDIA. local/capture-cg ed5656cf
  WAVE_INTERP_IEEE. Laptop lanes rtc12 (replay exe), rtccap (interp). Capsules rtci1 (old inputs, stale), rtgk1 (true).
- Open for the lead (tooling): (a) wave_interp default MODE.IEEE should be 0 for this title (capture records 1);
  (b) capsule buffer befores only for declared-written pieces by default (AFTER_DECLARED) and read-only textures once per
  recording frame: use AFTER_DECLARED=0 + READ_TEXTURE_EVERY=1 for any replay verdict; (c) replays/interp ignore AT_SUBMIT
  copies (table-at-submit DIFFERS).
- Next (mechanism): the gain enters through inputs from outside the captured set: the screen-probe trace (f22a76fc
  TraceRays / b48d48f8 RayMiss walkers reading by address) and the probe history/reprojection that TR/Inject reject on.
  Capture the walkers + Inject with VICTORY_CAPSULE_ALSO in a ramp frame (budget: VICTORY_CAPSULE_FRAMES=2 so nothing is
  skipped), replay them on true inputs vs the game; a walker that differs is the source. Step 3 (game judge) not started:
  no fix exists yet.

## 12-01 07:2x (rtc, 11th hand): tooling, then the walkers' capsule
- Float mode follows the title: COMPUTE_PGM_RSRC1 is in the containers after all. ACCC/FSPX programs carry it whole
  (all 14 seen: 0x402c034x = FLOAT_MODE 0xc0, DX10_CLAMP 1, IEEE 0); the DXIL part's FSSM compute record holds
  FLOAT_MODE at +0x44 (0xc0 in all 904 records over every capsule; scratchpad rtc11/csrec.py), IEEE/DX10_CLAMP = the
  compiler's compute launch (IEEE 0: its code emits omod). victory_shader::compute_float_mode; capsule launch_of records
  it; wave_interp takes it from the container over the capsule's record (old capsules said IEEE 1), WAVE_INTERP_IEEE
  still overrides. local/rtc12 ef2bcdc0, local/capture-cg 9d78036e (laptop lane rtccap synced). CHECK: rtgk1 FG0 136,
  interp with NO env: X mean 1.0620 (q .70/.93/2.36/.25) vs game 1.0555 (q .70/.92/2.35/.25), median ratio 0.992.
- Narrow capsules (VICTORY_CAPSULE_ALSO only: no BY_ADDRESS, no WINDOW) default to AFTER_DECLARED=0 +
  READ_TEXTURE_EVERY=1 (explicit =0/=1 win); a "settings narrow= after_declared= read_texture_every= frames=" label
  opens every capsule. Blind spot left: replays/interp use record-time CB/table bytes; submit-time copies (labels
  "table-at-submit DIFFERS", AT_SUBMIT copies) are not applied.
- local/rtc13 ee5cfcce = rtc12 + ef2bcdc0 + capture-cg's per-frame (3eba6242), reads befores (e5d6798f), ARENAS
  (3ec68d2c, 20dce45b), structure views + read-back (58bba2ea, c2def829; conflict resolved: structure fns only, a reads
  stub in capsule_off). Cross-check on the laptop (windows-gnu, capsule+diagnostics): OK.
- Queued p2 07:27 rtwk (local/rtc13, rtgk env, frame:2294 FRAMES=2, ALSO = CacheSSR e6d8226a, TraceRays f22a76fc,
  RayMiss b48d48f8, Inject 6bb493a3, Prefilter 17e73620, FG 2dc364df, TR 34fb51b8; no ARENAS: hang risk, cgrt4).
  Script scratchpad rtc11/q_rtwk.sh. Plan: per-stage energy in a ramp frame from the game's own after-states (cache ->
  trace results -> Inject -> atlas -> X): the stage whose output/input jumps is the source; walker results vs the
  cache they sample. Walkers write typed buffers (buffer_store_format_xyzw), not textures.
- rtwk1 (local/rtc13, flicker run: rtc_sawtooth 27 teeth; pop_luma reset at 2293, ramp 2294-2297): the capsule holds only
  FG0 136, TraceRays f22a76fc 142 (indirect, 3483 groups) and CacheSSR 162 (closed "frame 2296 frames done skipped=0";
  the other ALSO programs ran after the close). Settings label present (narrow=1 after_declared=0 read_texture_every=1).
  Card replay of 142 on the laptop (lane rtc13): 2967 pieces equal, 115 differ, replay writes 0 where the game has hits
  (copy 0xde4 R16 out: before 0xff, replay 0, game 0x5b..): the replay walks memory the capsule lacks (no ARENAS) => no
  verdict. Re-capture queued p2 08:04: rtwl (ALSO=f22a76fc only, FRAMES=1, ARENAS=1 ARENAS_MB=3072, STRUCTURE_MB=64;
  scratchpad rtc11/q_rtwl.sh): replay vs game and wave_interp (console semantics) vs replay on the same memory.
- Energy, same-scene capsules: CacheSSR output (the picture the probes sample) clean rtcg1 0.333 vs flicker rtgk1
  0.329/0.326/0.390, while FG's X is ~0.35 clean vs 1.06 flicker (rtgk1 136): at equal cache brightness the probe chain
  gives ~3x => the gain is between the cache and X, and FG/Inject/Prefilter/TR are right on true inputs => the trace.
  RT lane rlu1 (hwrt.md): walks at the cap stand on nodes whose addresses look like 2x/3x arena addresses (base + a
  pointer already holding the base?), in f22a76fc too: if that is the walker's translation, rtwl's interp-vs-replay shows it.
- rtwl1 (08:22, clean run: 0 teeth): capsule has copies + heap slots but NO dispatch event: FRAMES=1 closed at 2295
  before the walker's event was written (the 3 GB arena read-back took ~5.6 s; rtc13 lacks capture-cg e7ab0e97 "FRAMES
  count from the first dispatch event"). Re-queued p2 08:25 rtwm (FRAMES=2 + PER_FRAME=1, else as rtwl).
- f22a76fc ISA: the BVH T# is s[24:27] = (0, 0x80000000, -1, 0x890003ff): base address 0, node pointers absolute
  (v[55:56] = (v51:52 << 5) + v54); instance -> BLAS node address = s[22]:s[3] + ((ptr >> 3) << 6) (0x1b00-0x1b28).
  So a doubled address (RT lane's 2x/3x nodes) cannot come from a T# base; if anything, the host's address mapping.
- rtwm1 (08:4x, 1 tooth = clean; FRAMES=2 PER_FRAME=1 ARENAS=1 3072 MB, 435 MB capsule, f22a76fc seq 109 alone): card
  replay (laptop lane rtc13) 3519 pieces equal, 101 differ, SAME pattern as rtwk1 without arenas: replay writes 0 where
  the game has hits (copy 0xde1 R16 out: before 0xff, replay 0, game 0x5b..). => the card replay does not bind the
  walker's by-address memory / structures (replay-side gap; not read yet whether the arena befores are in the capsule
  under the copies the replay binds). NO VERDICT on f22a76fc's translation.
### HANDOVER (rtc, 11th hand, ~150k) 12-01 08:5x
- Done (tooling): float mode from the container (local/rtc12 ef2bcdc0, local/capture-cg 9d78036e; checked: rtgk1 FG0 136
  interp 1.062 vs game 1.056 with no env); narrow capsules default AFTER_DECLARED=0 + READ_TEXTURE_EVERY=1 + settings
  label. Blind spot: submit-time CB/table copies (DIFFERS) not applied by replay/interp.
- Evidence: at equal CacheSSR brightness (clean 0.333 vs flicker 0.33/0.39) FG's X is ~3x in flicker => gain between
  cache and X; all captured chain programs right => the screen-probe trace (f22a76fc and its hit shading) is the suspect.
  RT lane rlu1: walks at the cap stand on nodes at ~2x/3x arena addresses in f22a76fc too (hwrt.md). f22a76fc's T# base
  is 0 (absolute node pointers), so a doubled address is not the title's T# base.
- Branch local/rtc13 ee5cfcce (worktree ext/wt-rtc12 is on it): rtc12 + ef2bcdc0 + capture-cg READS/ARENAS/STRUCTURE.
  Capsules rtwk1 (flicker ramp 2294: FG0, f22a76fc, CacheSSR; no arenas), rtwm1 (clean, f22a76fc + arenas). Scripts
  scratchpad rtc11/ (q_rtwk/q_rtwl/q_rtwm.sh, captex.py with R16F, csrec.py).
- Next: (1) wave_interp of rtwm1 109 (laptop lane rtccap: `wave_interp run $CAPS/rtwm1 --dispatch 109 --approx`; needs
  sync-cap to that lane) vs the game's after-state: equal -> walker translation right, data is the RT lane's; differ ->
  translation (compare node addresses: WAVE_INTERP_LANE trace of a lane the game marks as hit). (2) fix capsule_replay's
  binding of by-address memory for walkers (arena copies + structures) if the card side must be bisected. (3) a
  flicker-run walker capsule with arenas (40-60 % of runs flicker; rtwm1 was clean). Nothing of mine queued.
