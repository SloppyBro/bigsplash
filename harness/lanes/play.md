# lane play (11-30 night): build local/play-rt7 and gate it for the user
Worktree ext/wt-playrt7, branch local/play-rt7 = play-rt6 345f0625
+ 10b61640 merge xmem-fast e1b6c90f (VICTORY_MAP_FAST; sits on a3b9e3e9 = play-rt6 + cg-owned cf11eb9c, #1062 MEMORY_OWNED)
+ 49d0c5a1 merge rtc-probe 68c5ae42 (TEX_BY_ADDRESS tile-out pass + fixes + TEX_REBIND=1, includes cg-live). Not taken:
  b05cc1bd (MAP_ASYNC), 355ea06b (rtc_bound diag). No textual conflicts. Checked by reading: memory.rs auto-merge keeps every
  write to owned memory (arenas, directory) told by owner_wrote; the rtc side writes no arena bytes on the CPU (its pass
  writes on the card), so cg-owned's watch::own does not hide a write.
Test env = PLAY_GTA6_RT(.cmd) env + VICTORY_TEX_BY_ADDRESS=1 VICTORY_MAP_FAST=2 (probe unset).

## Gates
- T1 PASS (lap gate 299 s, LAP_LANE=playrt7), T4 PASS (prod+ship, 242 s).

## Tool: harness/tools/rtc_matchluma.py (office luma on MATCHING shots)
- Each console still v_996..v_1056 (ext/shots/refvid/save1129) is matched to a run frame f900-4500 by structure (pixel-rank
  gray 96x40, correlated), with the picks kept in time order; luma of the picture rows (letterbox off) run vs console.
  Matches with r >= 0.6 count; `--sheet` for a look. Overbright runs match worse (bright background changes the
  structure): fewer matches is itself a sign; look at the sheet.
- Controls (ratio run/console, matched n/11): play-rt6 FG off stma1 .93, stmb1 .87, stmc1 .93, stmd1 .84; FG on prt6us1 .83,
  prt6us2 .86. 68c5ae42: rcw1 .95, rcw2 1.06, rcw3 .72, rcw4 1.61 (6/11), rcb1 .91, rcb2 3.22 (5/11).
  => rcw4 IS overbright (the fixed f1650-3100 window was not the reason; looked: office wall and faces lit up).

## Base rainbow (looked by eye)
- play-rt6 345f0625 (no texaddr in it) shows the rainbow counselor face: stmb1 f1654-2806, stmd1 f2673-3025, prt6us2 f2555
  (face white with rainbow bands) => 3/6 base user-save runs. stma1, stmc1, prt6us1 clean. rcw1's 23 hits = outdoor/pool (false).

## Runs
- Gates 4a9b8643 (= 49d0c5a1 + merge xmem-fast b05cc1bd, VICTORY_MAP_ASYNC, lead 03:3x): T1 PASS, T4 PASS (141 s).
- psmoke_49d0c5a1 (menu, FG off, launcher env + TEX=1 + MAP_FAST=2): SMOKE PASS, world f997, 41.3 ms/f w90 44.1, devlost 0
  (menu FG off base: rtpfill 41.4-42.5). Log: texaddr armed line, 34 "xmem mapping (VICTORY_MAP_FAST=2" lines.
- Metric change: rtc_matchluma.py also prints the median of the pair ratios (the first counselor still can land on the
  white fade frame, e.g. p7us1 f1441 173 vs 27). play-rt6 medians: stma1 .90 stmb1 .84 stmc1 .93->.88 stmd1 .75 prt6us1 .81
  prt6us2 .87; 68c5ae42: rcw1 .97 rcw2 .92 rcw3 .70 rcw4 1.59 rcb1 .90 rcb2 3.05.
- tools/boat_gap.py: white screen start -> first non-white frame (file times). Not the xmem lane's end point (they used the
  underwater boat shot), so compare only within this tool: play-rt6 stma1 3.4 stmb1 2.8 stmc1 5.6 stmd1 5.7; rcw 4.7/3.0/4.2/3.2;
  xma (FAST=0) 3.8/1.7; xmb (FAST=2) 1.1/2.3.
- p7us x2 (49d0c5a1, user save world+280 FG off, TEX=1 MAP_FAST=2): alive, devlost 0. p7us1 56.9 ms/f w90 111.7 worst 284.5,
  RAINBOW face f1881-2217 (looked; first rainbow with the rebind: 1/13), luma median .73, blink 3.6, gap 2.5 s.
  p7us2 44.5 ms/f w90 53.5 worst 57.5, rainbow 0 (hits = none), luma .70, blink 1.9, gap 1.4 s.
- Lead 03:3x: A/B on the user save, both with the rebind: A = TEX_BY_ADDRESS=0 (armed: State::bind's rebind runs under
  texaddr::armed(), which is true for any value; flush() returns before the pass when !on(), so no tile-out pass; textures
  still marked as bookkeeping), B = TEX=1. 3 a side (B = p7us1, p7us2, p7usB1). Queued p7usA x3, p7usB x1.
- p7usA x3 (49d0c5a1, TEX_BY_ADDRESS=0 = armed: rebind on, no pass; log has the armed line): all alive, devlost 0.
  A1 56.3 ms/f w90 104.9 worst 127.4; A2 61.0 w90 105.8 worst 124.1; A3 47.6 w90 51.5 worst 253.5.
  Rainbow 0/3: all hits outdoor/title/cutscene (looked); office span (from the matches) max score .053/.052/.052.
  Luma median .87/.89/.77 (base .75-.90). Blink 5.1/1.6/1.2. Gap: A1 1.2 s; A2 one white frame (~0.7 s); A3 no white at all
  (splash -> water -> title card). Faces/cuts: sheet looked, nothing new.
- Arm B so far: p7us1 rainbow (f1881-2217), p7us2 clean => B fails the ship rule already; p7usB1 running.
- Final candidate 4a9b8643 with TEX_BY_ADDRESS=0 (must be SET to 0, not unset: unset = not armed = no rebind),
  MAP_FAST=2, MAP_ASYNC=1: queued psmoke user save FG off (play_smoke caps at 240 s = ~world+198), then menu FG on;
  plus p7fin (user save world+280 FG off x1) for a like-for-like ms/f.
- p7usB1 (TEX=1): 55.4 ms/f w90 62.5 worst 119.5, devlost 0; rainbow 0 (hits = outdoor/plane/title, looked; office max .048);
  luma .79; blink 2.4; gap 0.9 s.
- A/B VERDICT (49d0c5a1, user save, FG off, rebind on in both): A (TEX=0) rainbow 0/3, luma .87/.89/.77 -> passes.
  B (TEX=1) rainbow 1/3 (p7us1), luma .73/.70/.79 -> fails. Ship rule: play-rt7 with VICTORY_TEX_BY_ADDRESS=0.
  Caveat: n=3; base play-rt6 had the rainbow in 3/6, so A's 0/3 is weak evidence (~1 in 8 by chance at that rate).
  Overbright (median ratio > 1.1) 0/6 here; it was seen in rcw4/rcb2 (TEX=1, 68c5ae42) only.
- Final smokes 4a9b8643 (TEX=0, FAST=2, ASYNC=1): psmoke_4a9b8641 user save FG off PASS (240 s cap, 46.4 ms/f w90 55.9,
  luma .80, office rainbow 0 (max .074, looked), gap 0.7 s); psmoke_4a9b864_04221 menu FG on PASS 47.9 ms/f w90 50.1
  (night: display likely off, so FG shown/rendered not judged).
- p7fin1 (4a9b8643, same + world+280): DEVICE HUNG (tdr=1, "0x887A0006 ... invalid command", no breadcrumbs) at ~world+142 s,
  last frame f3703 = the splash right before the boat load (the transition ASYNC targets). Cause not proven. Only tdr=1 in
  the last 400 harness runs; 49d0c5a1 (no ASYNC) 0 hangs in 9 runs. Before that: luma .77, office rainbow 0, blink 4.2.
- Lead: ship 4a9b8643 with TEX=0, FAST=2, ASYNC unset once p7noa passes; p7asy x3 (ASYNC=1) repeat for the xmem follow-up.
- a7e60e9c (on 4a9b8643): one info line at the first walker rebind ("texels by address: a walker's bindings are set again
  at its bind", pass=false|true) - lead asked for a log line proving the rebind runs with TEX=0. Log only; T1/T4 running.
- T1 a7e60e9c PASS (the gate's shell was reaped for low PC memory at 04:3x, the laptop gate finished anyway). T4 a7e60e9c NOT
  run (killed with it; not restarted: memory pressure). Log-only diff over 4a9b8643 (T4 PASS).
- p7asy x3 (4a9b8643, ASYNC=1, TEX=0): hang NOT repeated (0/3, tdr=0, devlost 0). 54.3/54.0/38.7 ms/f, w90 111/127/48.7,
  worst 403/156/50.5. Office rainbow 0/3 (max .052-.059). Gap 0.9/0.8/1.1 s. Blink 2.3/2.8/1.1.
  p7asy3 OVERBRIGHT: luma median 1.67 (8/11 matched; looked: office wall and faces lit up as rcw4) with TEX=0.
- OVERBRIGHT = the low-GPU state, not TEX: over 42 user-save runs (judge gpu ms vs luma median), every run with gpu <= 5.5
  is overbright: rbq3 4.7 (1.51), rcb2 4.8 (3.05), rcw4 4.8 (1.59), p7asy3 4.9 (1.67), xmc2 5.5 (1.68, xmem-fast: no
  texaddr code at all); plus rbr1 8.0 (1.63), rbr3 13.4 (1.59). All other 35 runs .70-.97. Base had it too: rtwnu1
  (66e9e99f, in play-rt6) gpu 7.7, office 121, 1/11 matched; rtcu1 gpu 5.1. So the "fast mode" (38-42 ms/f, gpu ~5) is
  missing lighting work, not a speed-up. Pre-existing; not introduced by play-rt7.
- p7noa1 (4a9b8643, TEX=0, FAST=2, ASYNC unset, world+280 FG off): PASS: alive, devlost 0, 50.7 ms/f w90 69.8 worst 151.3;
  office rainbow 0 (max .055), luma .78, blink 1.9, gap 0.5 s (one white frame); 60 MAP_FAST=2 mapping lines; armed line.
- Ship SHA a7e60e9c (= 4a9b8643 + rebind log line): smokes queued (user save FG off, then menu FG on), TEX=0, FAST=2, no ASYNC.
- Ship-SHA smokes a7e60e9c (TEX=0, FAST=2, no ASYNC): user save FG off psmoke_a7e60e91 PASS (240 s cap) 37.8 ms/f w90 42.1
  gpu 4.1 = LOW-GPU state -> OVERBRIGHT (median 1.32, 7/11 matched, looked: wall/faces lit 44-49 vs console 33-35); rainbow 0;
  gap 0.4 s; blink 5.5. Log: "texels by address: a walker's bindings are set again at its bind (VICTORY_TEX_REBIND; first one)
  pass=false program=[compute 6d7fe7745ab9c6d8]" = rebind confirmed with TEX=0. Menu FG on psmoke_a7e60e9_05321 PASS 46.2
  ms/f w90 49.2, shown_per_rendered=2.00, display on, in front.
- Overbright tally (median > 1.1): play-rt7 TEX=0 user-save runs 2/10 (p7asy3, psmoke_a7e60e91), TEX=1 0/3; runs with a
  rebind on the rtc branch 5/12 (rbq3 rbr1 rbr3 rcw4 rcb2); no rebind: play-rt6 family 1/14 (rtwnu1), xmem-fast 1/6 (xmc2).
  Rebind-on 7/25 vs off 2/20: suggests the rebind (or texaddr armed) makes the low-GPU/overbright state more frequent. Not proven
  (small n); every overbright run is a low-GPU run, the cause of that state is open.
- VERDICT: by the lead's rule (rainbow 0 AND luma <= 1.1 in all runs) no config passes: TEX=0 fails luma 2/10, TEX=1 fails
  rainbow 1/3; play-rt6 itself fails rainbow 3/6. a7e60e9c TEX=0 vs play-rt6: rainbow 0/10 vs 3/6, gap 0.4-1.2 s vs 2.8-5.7 s,
  ms/f equal or better, devlost 0/12 without ASYNC; overbright 2/10 vs ~1/14. Lead's call.
- T4 a7e60e9c PASS (prod+ship, 132 s, Idle) - all gates green on the ship SHA.

## FINAL (11-30 05:5x, lane stopped)
- SHIPPED (lead): local/play-rt7 a7e60e9c, launchers switched to TEX_BY_ADDRESS=0 (rebind on, no tile-out pass; must be
  SET to 0), MAP_FAST=2, MAP_ASYNC unset. PLAY_GTA6_RT6.cmd kept as fallback.
- vs play-rt6: rainbow face 0/10 vs 3/6; boat gap 0.4-1.2 s vs 2.8-5.7 s; user save 37.8-61.0 vs 52-67 ms/f; menu FG on 46.2
  vs 70.9 ms/f; devlost 0 without ASYNC.
- OPEN 1 overbright 2/10 (vs ~1/14 base): every overbright run is a low-GPU run (judge gpu <= 5.5 ms -> always overbright, 7 of
  9 overbright runs; 38-42 ms/f "fast mode" = lighting work missing, not a speed-up). Seen without any texaddr code (xmc2) and
  in base (rtwnu1). Possibly more frequent with the rebind on (7/25 vs 2/20, not proven). Next: find what the low-GPU state
  skips (GPU timing per pass in a fast vs normal run) and test rebind on/off at n >= 6 a side with rtc_matchluma.py.
- OPEN 2 MAP_ASYNC hang 1/5 (p7fin1, boat load), not repeated in 3; notes in lanes/xmem.md.
- OPEN 3 rainbow source unknown (base 3/6); the rebind masks it (TEX=0 0/10, TEX=1 1/3).
- Tools: tools/rtc_matchluma.py (luma on shots matched to console stills, median of pairs), tools/boat_gap.py (GAP_MIN=0
  for short gaps). Worktree ext/wt-playrt7.

# lane play (11-30 midday): build local/play-rt9 and gate it for the user
Worktree ext/wt-playrt9, branch local/play-rt9 = play-rt8 a0c60baa
+ dd67a3aa merge cg-h5 bfa9082e (H5: grey stand-ins for 1D/3D/cube waiting slots, small UAV host copies, mesh grids whole,
  foxhound water, alias layouts)
+ caa4394b merge xlate-size ce012898 (VICTORY_BVH_SIZE_ANSWER, on unless 0 with BVH_BUILDER=1; brings the builder lane's
  diag switches, all off unless set). Conflict: shader_cache.rs key list, both sides kept.
+ 5d4f8167 list trail only (trail.rs + its host.rs/lib.rs hooks from xmem-async 00f80711; tickets/THIN/xmem NOT taken).
Not taken: cg-defaults (switches reruns slower than play-rt8: swm/swmb 58.5/55.3 vs 45.2 menu; lead agreed).
Run env = play-rt8 launcher env + VICTORY_BVH_SIZE_ANSWER=1 (explicit; it is the default).
Tools (scratchpad copies, harness/tools/rtc_matchluma.py got MATCH_LO/MATCH_HI for the boat stills v_1092..v_1224 at
f3800-9000): builder pages/f = memory line "pages that had no copy" minus "by programs that only read", mean of the last 12
lines (= builder lane's number: brlc1 296); packed = first "(N there)".

## Gates 5d4f8167
- T1 PASS (lap gate 267 s, LAP_LANE=playrt9; 0 lost, 2717/2720). T4 PASS (prod+ship, 335 s). T3 queued (rgate-5d4f81679).

## Runs (user save world+280 FG off unless said)
- psmoke_5d4f8161 menu FG on: SMOKE PASS, 45.9 ms/f w90 50.1, shown 2.00, display on, in front (psbr_menu_fg1 45.2/47.5).
  Builder 188/f (psbr 356), packed 1128 (1739). Log: "list trail on", SIZE_ANSWER lines, grey stand-ins made.
- p9us1 (COLD): alive, devlost 0, 37.3 ms/f w90 41.4, judge gpu 3.6 (low); builder 9.1/f, packed 281. Luma counselor .78,
  boat .99 (brlc .98-1.02). Gap 2.0 s. NEW: counselor face MAGENTA in every one of her shots (f1373-2981): shaded (face box
  luma p5/p50/p95 58/114/210, R/G 1.2-3.0, blotches), i.e. wrong colour data, not a flat fill. 0 of 86 earlier user-save
  runs had it (magenta scan, Chapter-card hits checked by eye).
- p9us2: alive, devlost 0, 40.2 ms/f w90 59.4, gpu 6.5; builder 25.7/f, packed 963. Luma .88 / boat .99, gap 0.8 s,
  blink 8.0/100 (brlc5 7.5: base range). Faces clean; cut montage as brlc2.
- p9usb1: EXCLUDED (user paused: map menu f4882-4970, 12:58:39). Before the pause: counselor RAINBOW noise (f1626-3138,
  known class; brlc5 1/5 base).
- p9usb2: NEW: GREEN (teal, shaded) face on the woman holding the baby f1316-1388 (seen live by the user ~13:02); same shot
  normal in brlc2, xton2, p9us2, p9usb1. Counselor clean.
