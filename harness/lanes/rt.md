# rt lane (11-28 evening, PLAN A1-A3)
- A1 arena room (cg-arenas-rt 4dbe93fd, RT env + VICTORY_ARENAS_MB=2048): GOOD.
- A2 local/play-rt2 94f076c1 (worktree ext/wt-play-rt2) = cgbase bc94e6da + dlss 4ccbeb26 + alias_of fix
  (cherry-pick 4fa2f2fc) + cg-rt f2379f29 (lower.rs: cgbase halves_only line, cg-rt order at run() top) + cg-arenas 07245e1f.
  Smokes queued p1: prt2 x2, prt2us (user save), psmoke (exact launcher env incl. D3D12_BACKGROUND=0).
  PLAY_GTA6_RT.cmd -> PLAY_REF=local/play-rt2 + VICTORY_ARENAS_MB=2048 (19:56). Next: A3 window warm light.
- A3 (11-28 evening). Regions 960x540: L wall x10-150 y120-300 (R/B), window frame x622-640. Console 475 s: 1.85 / 2.72.
  Arena fix: warm in 3/4 runs (prt21/22, arroom2 1.38-1.52), arroom1 1.12, pre-fix rtpfon1 1.08. Same build spans 1.12-1.6.
- Warm/cool is a per-run STEP, not slow decay: cggi51 L wall 1.64 to f2408, then f2416-2470 red falls (blue flat) to
  1.37 and stays; cggi41 (same build/env) stays 1.58 to f3000; wsab_a1 steps at +100 f. No log line marks the step.
- CAVEAT: all our "window" frames are AFTER the letterboxed cutscene (gameplay at the window, HUD hint); console
  464-483 s is the cutscene; console gameplay starts in the bunk room. Window-vs-console compares unlike states.
- Capsules (local/play-rt2cap 87edd596 = play-rt2 + capture-cg): cggi3 f1750 (43 read-backs skipped), cggi4 f2700 WARM
  run (1794 skipped, AFTER_MB 4096), cggi5 f2700 COOLED run (834 skipped, guard at FREE_GB 4). None verdict-valid.
- Card warm(cggi4) vs cool(cggi5): 34fb51b8 1280x720 R11G11B10 mean R .455 -> .404 (B flat); irradiance cache
  2dc364df/940c2635 1280x2560 R16F mean ~4560 -> ~2000. Script: scratchpad gi_stage_means.py.
- Interp vs card (wave_interp b8d3af52 on play-rt2cap: all-zero T# = zeros, v_cube*, SDWA f16 DWORD; tests ok):
  cggi3 now 0 FAIL except ab619d0b (T# f3afd300.. not captured; card writes sun colour 1.0/.86/.73).
  cggi5: 26 ok, 43 DIFF, 11 FAIL, 16 no after-state. DIFFs mostly interp misses where card hits (t -1/10000)
  and interp 0 where card has light (a53a7977); 2dc364df/940c2635 interp ~35% darker; 06bb6e72 card warmer.
  => interp/capsule gaps dominate; no stage shown where the CARD drops the warm light.
- 7a: our timeline matches console to ~476 s, then ours HOLDS the back view (console cuts to profile, then bunk room).
  Same view (console 474-476.5 s vs our held frames): L wall R 44-72 vs 109, R/B 1.14-1.58 vs 1.84: even warm runs ~35% darker.
- 7b probe (play-rt2cap 65eaeee5: VICTORY_PROG_LOG + _CARD card read-back of indirect args). proglog1 warm all run;
  plog1 cool from start 1.28, plog3 steps in first 100 f (1.44), plog2 steps at f2215-2225 (1.64 -> 1.46).
  Shade a53a7977 card args ~265-310 groups (title memory 0x1x1: never landed). At plog2's step Shade bursts 314 -> 423
  (f2215-2222) then decays. Irr. cache work f2300+: warm proglog1 classify 375 / ShadeCopy 368 / Schedule 7;
  stepped plog1-3 classify 417-428 / ShadeCopy 409-420 / Schedule 9-10: cool runs hold ~11% more cache entries.
- rt2 (11-28 22:40) capsules rt2cc_r1-3 (play-rt2cap 65eaeee5, frame:2700 x2, cache chain, skipped=0): all 3 "cool"
  (classify 441/430/449, R/B 1.43-1.44). Chain: e07a678d (8x8x40 over a 163840-slot table 0x2737e0000) counts live
  entries into counter block 0x1dfe9ff70 w11 (r1 0x3728=14120); 7f29f243 writes classify args = ceil(w11/32) at
  0x1dfd5ff40+0x60; 00e6aef2 Schedule args = ceil(classify w12/32). Entry count is a PER-RUN CONSTANT set at cache fill
  (f1400-1700) and flat to f3100 (no growth = no leak): proglog1 377, plog1 418, plog2 428 (429 -> 433 across its R/B
  step at f2215, while Shade card args 269 -> 322). So entry count != warmth; the step is in Shade's args, not the cache.
  Counter block title bytes = 0 (GPU-only), no cpu_write touches any cache-written range in 2 frames; all small blocks
  are <= the 1 MiB SKIP_WC keep; only ShadeCopy's 0x1c0000 output exceeds it. Scripts: scratchpad ctr.py/hist.py/ovl.py.
- rt2 span (play-rt2cap dde39691: VICTORY_PROG_LOG_CARD_SPAN=480:856 reads the card's arg block 0x1dfe9fc70 at each
  Shade dispatch; the counter block is a separate card copy, so not in the span). Shade's args = block entry 15
  (+0x1e0), written by e127e346 from counter w18 (= Schedule budget e13 0x200 + extra). Runs: sp1 COLD all run (R/B 1.08,
  live entries e14 21464, Shade 331), sp2 WARM all run (1.55, 12592, 267), sp3 STEPS 1.6-1.75 -> 1.28 over f2270-2400.
  Across sp3's step the arg block does not move: entries 10466 -> 10476, Shade median 228 -> 218, e13 428 -> 406. The
  ~60-frame dips (e13 -> 0x110-0x180, Shade -> 160) happen both before and after. => the step is NOT in the cache's
  scheduling/args/entry count; it is in the values Shade writes (cf. cggi4/5 cache texture mean 4560 -> 2000).
  Scripts: rtq/rt2/span.py (+ ctr/hist/ovl).
- rt2 trace (rt2tr_r1-3, CAPSULE_TRACE f1900-3100 of Shade's inputs, addresses from cggi5's Shade before-state minus
  0x800000000): r1 WARM 1.62-1.67, r2 cool 1.2-1.38, r3 cold 1.08-1.10; no step caught. Identical in all 3, frame for
  frame: sun/sky block 0x212738370 (1004,684,840 / 1280,817,780 / 5.34e4), 96-entry light table 0x1df702a30
  (rgb .162/.169/.148, I 424), CB 0x21361e600 (two alternating records, same bytes). Shade output 0x1f8b80000/0x1f5320000
  byte mean: warm 6.4/9.7, cool 4.1/4.2, cold 4.0. ONE input differs: 16 B at 0x1dd66ffe0 = (x, 1/x, 8, 1/8), x 125 ->
  131 over the run, nonzero every frame in warm r1, ZERO every frame in r2/r3. Counter-hint: cggi5 (cooled, older
  build) held 126.1 there. Ray results (hit share/distance/albedo) not logged: Shade traces inline, no buffer to read.
  Script rtq/rt2/trace_an.py.
- rt2 #1041 check: every run (warm tr1/sp2, cool, cold) places the same title memory above 128 GiB: a 16 GiB
  reservation (prot 0x801, flags 0x3) at 0x1d00000000-0x2100000000 (top 4 GiB above 2^37) + the 3977 MB page pool
  (flags 0x23) at 0x2100000000. Deterministic, not per-run. Page 0x1fffff0000 touched in warm and cool runs (f1077-1100
  load; cold tr3 also f1157/f1664). #1041 ported as is = local/play-rt2cap-x37 ffe25aaa: 3/3 DEAD at start (title fatal
  0x80000003): "XMemVirtualAlloc refused size=17179869184 flags=0x3 (os error 8)" - no 16 GiB hole left below 2^37.
  Needs a different placement (or a wider directory) before an A/B. Upstream #1062 (arena writes -> write journal) noted for RT perf.
- LATER (rt2): by-address directory reach: shaders read the capped page 0x1fffff0000 (title memory above 2^37 = 2^21 x 64 KiB) at world load in every run; widen the directory or place title memory lower (#1041 as is fails: no 16 GiB hole).
- rt2 0x1dd66ffe0 lead DEAD (address artifact): it is a 16 B buffer with an SRV+UAV pair in the title's resource table
  (cggi5: table entry 619/620, index 206/207; neighbours 0x..ffd0 SRV+UAV, UAVs of 20-32 B at 0x..ff10-0x..ffb0).
  Its address MOVES per run: capsule rt2w (warm, R/B 1.58) has it at 0x1dd63ffe0 (table 0x8640000 entry 619/620), so
  the zeros at 0x1dd66ffe0 in cool rt2tr2/3 only mean the object lay elsewhere. No compute dispatch of f2700 (rt2w, all
  compute, inputs only) declares writes to or copies it, and no CPU write was recorded. To follow it: trace via the table slot.
- A4 (11-29 04:05) local/play-rt3 89627396 (worktree ext/wt-playrt3) = cgbase a0d4895d + dlss 4ccbeb26 + alias_of fix
  (cherry-pick 4fa2f2fc) + cg-rt f2379f29 (same lower.rs fix as rt2) + cg-arenas 07245e1f. diff play-rt2..play-rt3 ==
  diff bc94e6da..a0d4895d exactly. Old experimental local/play-rt3 76f245a6 renamed local/play-rt3-b1 (play-rt3-h1 on it).
  T1 lap gate PASS (2717/2720, 0 lost), lap unit tests 273 ok / 0 fail, T4 prod+ship PASS.
  Smokes (exact PLAY_GTA6_RT.cmd env, p1, world+150), all alive, dropped 0, devlost 0:
    psmoke_8962739 PASS 72.9 ms/f w90 78.2 (rt2 psmoke_94f076c 75.6 / 85.2); prt3 71.7 / 74.3 (prt21 153.9, prt22 92.1);
    prt3us (save_user_1128) 102.5 / w90 208.6 worst 220.7 (prt2us 98.9 / 176.4 / 387.0; prt2us lacked D3D12_BACKGROUND=0).
  Feature lines all 3: arena room 2048 MB reserved (19-20 arenas, top 0x1534.., 0 misses), builder-store lines 7-8,
  0 "without BVH", 0 builder rests; DLSS first upscaling Quality 1280x720->1920x1080; FG switched on, eOk.
  FG caveat (pre-existing): shown/rendered 1.00 in every 128-frame window of all 3 (prt2us/prt22 the same; only rt2 psmoke 1.99).
  Verdict: ready for the lead to point PLAY_GTA6_RT.cmd at local/play-rt3 (not edited by the lane).
- A5 (11-29 07:20) rtw3 x3 on local/play-rt3 89627396, exact PLAY_GTA6_RT env, f3100. Wall R/B median f1900-3100
  (rtq/rt2/rbrun.py, trace_an region): rtw31 1.20 cool, rtw32 1.12 COLD, rtw33 1.44 cool (bins to 1.59); + prt31 1.15,
  psmoke_8962739 1.49 (to f2593). play-rt2 same measure: tr1 1.63, w1 1.58, sp2 1.55, sp3 1.31, tr2 1.28, tr3 1.10,
  sp1 1.09. Console 1.84. GAP NOT CLOSED by cgbase a0d4895d (0/5 rt3 runs >= 1.5 median vs 3/7 on rt2). By-address
  "pages that had no copy" per frame does not track warmth (warm 33-359, cold 51-400).
  Step 2: local/play-rt3cap e5ee78fe (play-rt3 + the play-rt2cap patch, diff-of-diffs empty), rtw3c x3: capsule f2700
  of Shade a53a7977 only, before-state READS=all; diff tool rtq/rt2/shadein.py (per-input zero share/mean/hash).
- A5 result (11-29 08:00) rtw3c x3 (play-rt3cap e5ee78fe, same env + capsule): wall R/B median rtw3c1 2.23 WARM (bins
  1.68-2.25, above console 1.84; wall visibly orange, dark blotch on L wall), rtw3c2 1.32 cool->cold (ended f2987,
  worst 1851 ms), rtw3c3 1.11 cool->COLD. play-rt3 total 8 runs: 1 warm / 7 cool-cold (rt2: 3 warm / 4 of 7).
  Capsules NOT usable: VICTORY_CAPSULE_AFTER=0 also turns off before-states (capsule_cap.rs ~1406 returns when
  afters are off): 2 Shade dispatches, 0 before/texture events. Redo needs AFTER on (or a before-only switch).
  PARKED 11-29 08:00 (lead: focus moved to RT speed). Next if resumed: rtw3c rerun without AFTER=0, then
  rtq/rt2/shadein.py r_warm vs r_cold (tool tested on cggi4/5: cache textures 1280x2560 R16F zero share .17 vs .27).
