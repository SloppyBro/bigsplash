# rtperf lane (11-29): RT play build to >=25-30 fps
Tools: scratchpad tim.py (VICTORY_GPU_TIMING blocks -> ms/f by program), frm.py (frame line + card clock -> card busy),
rbstep.py (per-frame wall R/B + frame ms), pgdiff.py (PROG_LOG before/after a frame). R/B: rtq/rt2/rbrun.py f1900-2500.
All numbers FG off (FG generates only with the window in front: confounds), menu save, diag build.

## Phase 1 (play-rt3 89627396)
- RT off 32.6/33.5 ms/f (title 30 fps cap), card busy ~26. RT on BIMODAL per run: 100.2 / 47.8 (card busy 116 / 43).
- FG really generating (rtpoff1, RT off): 74.7 ms/f, reflex_sleep 69 ms: FG ~+40 ms/f (FG lane's).
- GPU_TIMING fast mode: RT walkers ~10-17 ms (6d7fe774, f22a76fc, b58eb3ca, 3592426e, 36f04a4e, a1b20bc4); builder
  (52 spilled programs) < 1.5 ms; hit allocator 8dd8d739 not in the top 40. Traversal = title compute, inline-emulated
  image_bvh*_intersect_ray, every load through the 64 KiB directory. No DXR.
- Slow mode = same rays (walker card group counts flat), same builds (52 builder programs flat), longer per ray.
  Gone in every run that cuts how far the CPU runs ahead: LATE_WAIT=0/1/2, CARD_STEPS=0, GPU_TIMING, PLACED_ORDER=1.
- CPU chain (ours, submitting thread): RT adds +4 ms write watch, +10 ms "waiting for flights" in prep
  (7.5 ms in 0.78 waits/f for a 0x2e0 table-constant fill out of the heap ring, refused as BEHIND_PLACED).

## Phase 2
- #328 MEMORY_NEAR (cg-rtfast 03e855cb): fast-mode floor 41-43 vs 44-49 ms/f. T1+T4 PASS, 13 walkers changed.
- FG-off means (ms/f): play-rt3 LW3 64 (n=8); #328 LW3 69 (n=5, median 55); #328 LW2 59 (n=3); #328 + PLACED_ORDER=1
  49.7 (n=3: 51.9/48.7/48.5, no blow-up). -> launcher: + VICTORY_PLACED_ORDER=1 (lead approved 11:55).
- local/play-rt4 46ec6b19 = play-rt3 + cgbase b086a69f + #328 (diff-of-diffs vs rt3 empty). T1 PASS, T4 PASS.
- local/cg-rtfill 24d30c9b (on play-rt4): VICTORY_PLACED_FILLS=1, the refused fill copied on the card at its place.
- Dead ends: RT_SETTLE (cg-rtsettle 2ffad076: settle around builder/walker submissions) fixes neither blow-up nor light.
- Light (wall R/B): warm 3/3 only with LATE_WAIT=0 (1.68/1.64/1.49); everything else mixed 1.1-1.9. Parked (lead).
- rt4 smokes (FG on, 2.00 shown/rendered): psmoke_46ec6b11 79.4, prt41 (+PLACED_ORDER) 76.3, prt4us1 116.4 ms/f; 3/3 alive.
- cg-rtfill + PLACED_ORDER=1 + PLACED_FILLS=1 (FG off, judge): 41.4/42.5/41.6 vs rtppo 43.9/44.2/44.8; prep waiting for
  flights 3.1-3.6 (was 5.3-10). Picture metrics within spread. Base play-rt3 FG off judge: mean 62.8, median 53 (44-100).
- Next: write watch +4 ms/f with RT (asking 6.5 vs 2.6 ms); FG's own ~+35 ms (FG lane).
- local/play-rt5 = 24d30c9b (play-rt4 + cg-rtfill). Smokes FG on 2.00: prt51 70.9 ms/f (w90 75.3), prt5us1 108.2
  (w90 172.8, worst 301.6); devlost 0. Launcher proposal: PLAY_REF=local/play-rt5 + PLACED_ORDER=1 + PLACED_FILLS=1.
- rtpt5 (GPU_TIMING on rt5, FG off): timed card ~40-42 ms/f; walkers 17.3-17.4 (f22a76fc 6.0-8.6, max one dispatch
  347 ms; 6d7fe774 2.7-3.4; 3592426e 2.1-3.3; b58eb3ca 2.3-3.2; 36f04a4e 0.9-1.1); builder 0.7-0.9 (not 6).
  Next GPU item: f22a76fc/6d7fe774 translation cost (per-dispatch capture) and the f22a spikes.

## rtwalk (11-29 afternoon): walker time = missing-page fault notes
- rtpt51/52: f22a76fc card ms/f follows "pages that had no copy" a frame (group counts: rtw1 pending): 5 ms at ~190/f, 2 ms at ~55/f,
  355 ms/f (max 725) at 1000-2574/f (world load); all 4 walkers rise together at rtpt52 f2930+ (f22 2.9->124).
  Each by-address load from a page without a copy stores a note to the faults buffer in PC memory (PCIe), per lane per step.
- FAULTS_ALL=2048 (memory.rs; runaway guard from run light-4, pre-builder) is used up by f~1100 in both runs: later faulted
  title pages never get a copy, RT reads zeros there all run (correctness).
- Branches: local/cg-rtwalk 8c3508f9 (VICTORY_FAULTS_ALL, default 2048), local/cg-rtnotes 23c920d2 (one note per page
  per host wave, VICTORY_FAULT_NOTES_WAVE=0 off). Probe: local/play-rt5-plog 41be8388 (prog_time + PROG_LOG_CARD).
- Fix 2 (raise cap) A/B menu: rtwfr (16384) 45.2/42.2 ms/f, faults 6863, room BLACK (rtwfr1) / RED (rtwfr2): stale copies.
  Base rtwfb 49.2/42.8, R/B 1.16/1.50; rtwfb2 late "warm" (2.44) is a red glow artifact at f2900: R/B alone is fooled.
- rtwfc classes (79k distinct faulted pages/run): uncommitted 51k + below 4 GiB 8.6k (pointers chased from zeros),
  CPU-written 9.5k, placed tex 5.5k, card-written tex 3.1k, buffers 0.8k. rtwfc2: card textures are tiled RTs/UAVs
  (4096^2 R8 SW_64KB_R_X, 1280x2560 R11G11B10 SW_256B_D, 2048^2 RGBA8, 1024^2 RGBA16F, 2304x576 R32_UINT), faulted over
  whole spans by lists holding f22a/6d7f/3592/32ed: memory aliased with RT data the builder writes by address.
- rtwsafe (past cap only buffer + CPU-written): look right both runs, R/B 1.49/1.38, no-copy 96/38 per f (base 159/116).
- Fix 1 T1: 23c920d2 lost 18 programs (wave-ops flag); 66e9e99f PASS. rtwn 43.5/47.3 ms/f (judge noise; timing rtwnt queued).
- local/cg-rtstore e68d5e14 (T1 PASS): VICTORY_FAULT_STORES=1 = store notes bit 31, store-faulted pages brought past cap.
- rtwst (FAULT_STORES=1) x2: store-faulted pages only +150/+530; nocopy/f 576/239; rtwst1 dark wall blotch. Not the fix.
  rtwsto (timed): stores fault almost only "outside" (1/f); builder does not store into the aliased RT pages.
- Fix 1 timing rtwnt x2 vs rtpt51/52 (steady medians ms/f): f22a 5.9/3.0 vs 5.1/2.8 (no gain, max cmd 353/577 ms:
  spikes stay); 3592426e 1.0/0.6 vs 2.8/1.8; b58eb3ca 2.0/0.8 vs 3.1/2.1; 36f04a4e 0.6/0.4 vs 1.0. -> f22a spikes are
  long walks from zeros (pointer chase), not note stores; needs the missing data (correctness), not cheaper notes.
- Open: who writes the aliased RT-span data walkers read (no builder store, not buffers). Per-dispatch attribution
  needed (lists bundle 50-460 programs). Candidates: rtwsafe (cleanest picture), cg-rtnotes (-2..3 ms on 3 walkers).
- rtwsto order result (timed, FAULT_STORES=1 + classes, 145 logged frames): by-address stores found pages without a copy only in
  ~8 world-load frames (card_texture 26 pages in all, mostly uncommitted/placed); steady state only 1 "outside" page/frame.
  Store-vs-read order per page was NOT measured (ORDER resets at the next frame's first list, before take_faults reads it).
- local/cg-rtsafenotes 45b2a49f (play-rt5 + safe faults past cap, production form + Fix 1; T1 PASS). Menu x4 149.5/66.9/
  58.0/91.8 ms/f (300-f windows steady 57-73 vs base 43-50; blow-ups mid-run f1900-2800, not at load); R/B 1.51/1.31/
  1.44/1.36; r_window .847/.853/.827/.896. User save rtwsnu 108.2/73.9 vs base rtwbu 81.1/58.0; rtwsnu1 11.3 s stall
  f3353; rtwsnu2 GREEN blotch on the counselor's face f1792 (base clean in that shot). Not ready for play-rt6.
- Walker efficiency idea (not started): replace the per-load directory lookup + per-page heap handle with reserved (tiled)
  4 GiB raw-buffer windows whose 64 KiB tiles map onto the arena pages; unmapped tiles read 0, and the load status
  (CheckAccessFullyMapped) gives the fault for free. Removes ~21 directory loads + ~27 nonuniform handles per traversal step.

## HANDOVER (rtwalk lane, 11-29 evening) -> RT correctness lane
Branches: cg-rtnotes 66e9e99f (Fix 1, one fault note per page per wave; T1 PASS; play-rt6 candidate pending rtwnu);
cg-rtsafenotes 45b2a49f (safe pages past the cap + Fix 1; waits); diag: play-rt5-fcls 605b2230 (VICTORY_FAULT_CLASSES:
page classes, faulted textures, readers per timed list), cg-rtstore e68d5e14 (VICTORY_FAULT_STORES store bit),
play-rt5-plog 41be8388 (prog_time per dispatch + PROG_LOG_CARD). Tools: scratchpad-free: rtq/rt2/rbrun.py; judge r_window.
Open questions:
1. Unknown card writer: walkers read by address over tiled render-target spans (aliased title memory). Not the builder's
   by-address stores (rtwsto), not title buffers. Per-list attribution is too coarse (50-460 programs a list): needs
   per-dispatch attribution (e.g. a fault ring per program slot, or split timed lists).
2. Green blotch on the counselor's face/hands with safe-cap (rtwsnu2 f1792); base clean. Which brought page feeds it?
3. Mid-run blow-ups with real data (rtwsn1 167-190 ms/f f1900-2800; rtwsnm2 to ~100): walkers doing real traversals,
   or something else (not at world load). Needs per-dispatch timing (play-rt5-plog prog_time) on cg-rtsafenotes.
4. Walker cost: ~3x the console's ops per traversal step (f22a loop: 21 directory looks, 27 nonuniform handles,
   75 raw loads, 175 blocks vs 20 loads + 1 intersect). Idea: tiled 4 GiB raw-buffer windows over the arena pages
   (no directory, load status = fault). With correct data this cost is what the +15-25 ms/f is.
5. Store-vs-read order per page never recorded (ORDER map reset before take_faults reads it).
- rtwnu (cg-rtnotes 66e9e99f alone, user-save copy x2): 50.1/58.5 ms/f (worst 85/287) vs base rtwbu 81.1/58.0 (worst
  203/273); devlost 0; no green/black in a 12-frame look; office brightness varies per run (as in base). -> RT piece of play-rt6.
