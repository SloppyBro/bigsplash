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
- p9usb2 numbers: alive, devlost 0, 46.8 ms/f w90 66.2, gpu 11.0; builder 13.0/f, packed 823; luma .76 / boat 1.00; gap 4.6 s.
- p9usb3: alive, devlost 0, 39.1 ms/f w90 48.3, gpu 5.2; builder 8.1/f, packed 907; luma .70 / boat .99; gap 1.2 s;
  NEW: waitress face YELLOW/olive (shaded) f1356-1372. Counselor clean.
- p9usc1 (replaces p9usb1): alive, devlost 0, 40.4 ms/f w90 51.4, gpu 6.1; builder 18.7/f, packed 913; luma .71 / boat .99;
  gap 0.5 s; faces clean (waitress, counselor, Lucia).
- Face tally 5d4f8167: odd face in 4 of 6 user-save runs (magenta, rainbow, teal, yellow; clean p9us2, p9usc1). Base play-rt8
  1/5 (brlc5 rainbow). Magenta/teal/yellow = one colour channel missing each -> a per-face colour texture with wrong data.
- Face bisect (lead): same exe, user save x2 each, order p9bc UNORDERED_NOW_KB=0, p9bb NEUTRAL_ALL_KINDS=0,
  p9ba BVH_SIZE_ANSWER=0. Tools (scratchpad): facesheet.py (reference shots per run), waitress.py, mapmenu.py (pause check).
- p9bc x2 (UNORDERED_NOW_KB=0): odd faces 0/2 (waitress, counselor, Lucia normal). p9bc1 43.3 ms/f gpu 6.9, office BRIGHTER
  (matched luma median .98 mean 1.06 with weak matches r .56-.93, lit walls by eye); p9bc2 52.1 ms/f gpu 16.4, luma .70.
  devlost 0/2. Repeat p9bd x2 queued, then p9bb (NEUTRAL_ALL_KINDS=0, running), p9ba (SIZE_ANSWER=0).
- Read only, for the follow-up (lead: VNV #3931 "shared bindless buffer refreshes in submission order"): foxhound 39e33eb's
  copies are NOT ordered relative to the readers. descriptor.rs wait_for(): when the title writes a view of a small UAV-only
  texture into a view heap, resource::host_copy() makes the host texture right then, on the title's CPU thread (heap-write
  time), not at a place in any queue's submission order; it is a committed resource (zeroed), filled only by the host's own
  translated writer passes. So a reader recorded/submitted before the writer's list reads zeros, and the slot now points at
  this copy for good; whether a texture the title re-creates/aliases at the same address keeps an older copy is not checked.
  Not proven to be the face mechanism (bisect pending).
- p9bb x2 (NEUTRAL_ALL_KINDS=0): odd faces 2/2: p9bb1 LUCIA's face covered with an unrelated texture-atlas pattern (tiles)
  in every Lucia shot f1462-3222; p9bb2 counselor rainbow noise in all her shots f1609-3225. Stand-ins off does not clear.
- p9bd1 (UNORDERED_NOW_KB=0 repeat): counselor face striped rainbow noise f1672-3224, waitress face orange/purple blotch +
  noisy necklace f1464-1488. => bc 1/3: not the cause.
- Same face sheet over existing runs: ce012898 (play-rt8 + builder diags + SIZE_ANSWER, no H5): answer ON 1/2 (xton1 older
  woman rainbow f1402), OFF 3/4 (xtoffb1 rainbow waitress+older woman f1326; xaboff1 counselor grey atlas tiles; xaboff2
  counselor blue grid chin/neck; xtoff2 clean) => not SIZE_ANSWER. play-rt8 re-looked: brlc3 waitress + older woman faces
  grey tile pattern f1511, brlc5 counselor rainbow => play-rt8 2/5 (not 1/5). h5us1/2 (H5 alone) 0/2.
- So the faces are ONE pre-existing class (a face material reads a wrong texture: noise, atlas tiles, one-channel tints);
  play-rt8 2/5, ce012898 4/6, play-rt9 4/6, bb 2/2, bc 1/3. Tints are new looks of it. rtc_rainbow.py misses most of these
  (small faces, tiles, tints): judge faces with facesheet.py (scratchpad; reference shots from p9usb2) by eye.

## FINAL play-rt9 (11-30 ~14:10, lane stopped)
- SHIP (lead's call): local/play-rt9 5d4f8167 as built (H5 switches at defaults). T1 PASS, T4 PASS; T3 rgate-5d4f81679
  still queued at stop (p2; not judged here). Menu FG on smoke PASS 45.9 ms/f (2.00 shown). User save (6 valid runs,
  p9us1/2, p9usb2/3, p9usc1 + bisect arms): devlost 0/9 on 5d4f8167, ms/f 37.3-46.8 (play-rt8 brlc 46.4-56.1), builder
  fault pages/f 8-26 (brlc 40-296), packed 823-963 (281 in the cold p9us1), boat gap 0.5-4.6 s (brlc 0.8-2.9), boat luma
  .98-1.00 (brlc .98-1.02), counselor luma median .70-.88 (brlc .77-.87, a bit darker; both below the console's 1.0).
- Face tally (facesheet.py by eye): play-rt8 2/5, ce012898 4/6, play-rt9 4/6, arms bc 1/3, bb 2/2. One pre-existing class
  (a face material reads a wrong texture); next top correctness item (lead).
- p9ba (SIZE_ANSWER=0 arm) cancelled by the lead (queued only); ce012898's existing runs already answered it.
- Launcher env for play-rt9 = play-rt8's PLAY_GTA6_RT(.cmd) lines + VICTORY_BVH_SIZE_ANSWER=1 (the default, explicit) and
  PLAY_REF=local/play-rt9; FG launcher: VICTORY_FRAMEGEN=1. Not taken: cg-defaults, MAP_ASYNC.

# lane play (11-30 afternoon): build local/play-rt10 and gate it for the user
Worktree ext/wt-playrt10, branch local/play-rt10 = play-rt9 5d4f8167
+ d70c3a09 merge local/faces 784d2d5a (VICTORY_CARD_WRITES_KEPT on unless 0; f28160d7 face trace comes along: diag only,
  every hook returns unless VICTORY_FACE_TRACE=1, needed because 784d2d5a edits facetrace.rs)
+ ef3ed52f merge local/cg-defaults 76412e1b (play switches as code defaults; no conflicts, same read sites)
+ ef986f31 texture marking (TEX_BY_ADDRESS armed) on when unset; =1 pass; NEW =off disarms (old unset)
+ 9787a724, 56db1bec, 9a94ffc3: CARD_WRITES_KEPT skip rule (see Shirt). SHIP CANDIDATE 9a94ffc3.
Smokes: harness/switches_smoke.sh (no cgbase_env.txt) with GAMELOCK_PRIO=0 DLSS=quality BVH_BUILDER=1 STREAMLINE_DIR
CACHE_DIR FRAMEGEN + Series S profile only. Tools (scratchpad): p10m.py (builder pages/f, packed, counter lines),
shirt.py (boat shot of Jason's shirt matched to p10ub1 f4622, crops), facesheet.py/wcrop.py (faces).

## Gates
- ef986f31: T1 PASS (0 lost, 2717/2720), T4 PASS. 9787a724: T1, T4 PASS. 56db1bec: T1, T4 PASS.
- 9a94ffc3: T1 PASS (0 lost), T4 PASS (prod+ship). T3 rgate-9a94ffc3c queued (p2, for the record).

## Shirt (user report 15:29: black blocks on Jason's grey shirt, boat scene = p10ub1 f4622)
- Same shot matched in 41 runs by eye: wrong only with the 784d2d5a skip rule: p10ub1 (black blotches, shirt grey),
  p10wa1 (9787a724: white with a dark dot grid); clean p10ua1, p10wb1, fxb1/2; clean in 37 runs without the fix
  (play-rt6/7/9, brlc, p9 arms, h5us, ftr1-3) and p10ka1 (CARD_WRITES_KEPT=0; its faces broken: rainbow counselor).
- Mechanism (read; supported by the A/B below): 784d2d5a left out a prelude upload when ANY copy into the texture
  was RECORDED in another list (writer noted at record time, lists translated out of run order), also partial copies
  and copies that run later. Textures the title fills are cut from a block ("every subresource uploaded before
  anything reads it"); the parts no copy wrote kept the piece's previous bytes, and the staging buffer counts as
  uploaded at submission, so for good.
- 9787a724 (writer at the copy list's prelude, run order): not enough (p10wa1 dot grid).
- Lead's rule -> 56db1bec: leave an upload out only if copies SUBMITTED before it wrote every subresource it uploads
  WHOLE (corner 0,0,0, box/source >= subresource); keep otherwise. Counter line every 600 frames "uploads into
  textures the card copies into, since the start" left_out_covered / kept_before_copy / kept_over_part.
  p10ca1/cb1: left_out_covered 0 (kept_over_part 14/26): faces broken 2/2 (baby, older woman green), shirt clean 2/2.
  Cause (from its log): the bakes copy R32G32B32A32_UINT (f3) texels into BC3/BC7 (f78/f99), one per 4x4 block.
- 9a94ffc3: sizes in destination texels (element() block sizes). Log "a copy into a title texture: what of its
  subresource it writes" (first 24): bake copies whole=true at 0,0,0, every mip (1024..1, 128..1).

## Runs on 9a94ffc3 (minimal env)
- p10da1 user save FG off: alive, devlost 0, 51.0 ms/f (gpu 14.8), builder 16.9/f, packed 945, gap 0.7 s;
  left_out_covered 25 / kept_before 0 / kept_over_part 0; faces clean, shirt clean.
- p10db1 user save FG off: devlost 0, 38.2 ms/f (gpu 3.2), builder 46.4/f, packed 940, gap 1.7 s; covered 35 /
  before 4 / over 0; faces clean, shirt clean.
- p10fm1 menu FG on: SMOKE alive, reach, devlost 0, 49.2 ms/f w90 60.2, shown 2.00, packed 1633 first (armed),
  builder 80.1/f; covered 47 / before 2 / over 0. Every defaulted feature's log line = psmoke_5d4f8161 (play-rt9).
- Earlier ef986f31 (old skip rule): p10m1 menu FG on 50.7 ms/f shown 2.00 packed 1670; p10mb1 42.6 shown 1.00
  (display off: not an FG number); p10ua1 39.9, p10ub1 43.1 user save; builder 12.6/18.3/f.
- Speed: user save 38.2-51.0 (play-rt9 37.3-46.8); menu FG on 49.2/50.7 vs play-rt9 45.9 (gpu 12-14 vs 8.5),
  n=2, cause not looked at (RT runs vary 40-60%).

## FINAL play-rt10 (11-30 ~16:50, lane stopped)
- SHIPPED (lead): local/play-rt10 9a94ffc3; both launchers run it with the minimal env (CONFIG/KEYS/CAPTURE,
  GAMELOCK_PRIO, DLSS, FRAMEGEN, BVH_BUILDER, STREAMLINE_DIR, PLAY_REF); PLAY_GTA6_RT9.cmd is the fallback.
- T3 rgate-9a94ffc3c left queued (p2) for the record; not judged here.
- OPEN: menu FG on +3-5 ms/f vs play-rt9 (p10fm1 49.2, p10m1 50.7 with gpu 12.4-14.5 vs psmoke_5d4f8161 45.9 gpu 8.5;
  n=2, shown 2.00). Not looked at: candidates are the faces fix's prelude uploads or run-to-run RT variance;
  swmt1 (cg-defaults + arming) was 43.9, so the defaults alone are not suspected.
- OPEN: the skip-rule fix 9787a724..9a94ffc3 lives only on local/play-rt10 (not on local/faces).

# lane play (11-30 night): build local/play-rt11 (lead plan; faces fix local/faces2 goes on top last)
Worktree ext/wt-playrt11, branch local/play-rt11 = play-rt10 9a94ffc3
+ 776c9ee6 merge local/h6 643abb3f (light atlas, loops, dword low bits, pinned flips, ocean read-back, HOST_FLOAT)
+ 308e8a2c merge local/xlate-ez 22255b2a (VICTORY_EARLY_DEPTH=1 default)
+ c40298f4 cherry-pick cpu10 63b355de (frame-time line; PASSES_HOT 2e7addba NOT taken)
+ 927c921d merge local/res10 8ebbe3d7 (VICTORY_OUTPUT / RENDER_SCALE / RT_HEAP_MB, S budgets; one build for S and X)
No textual conflicts in any of the four.
## Gates 927c921d
- T1 PASS (lap 298 s, 2717/2720 validated, 0 lost = play-rt10). T4 PASS (prod+ship, 161 s). T3 rgate-927c921d7 queued p2.
## Runs
- p11w queued p1 (cache warm-up: menu save, FG on, S, minimal launcher env, world+280, VG6_STALL_MIN=900 ANCHOR_SLACK=6).
- NO user-save smokes until local/faces2 is merged on top (lead).
- Lead 22:0x: faces last piece. + c78fc1a4 merge local/faces2 bf935690 (fill check diag, off; PRELUDE_UPLOADS switch)
  + 200690d2 VICTORY_PRELUDE_UPLOADS default `again` (=all old default still selectable). No conflicts. Host-side only:
  translator hash unchanged, so p11w's warm-up carries. Gates 200690d2: T1 PASS (0 lost), T4 PASS (294 s); T3 = 927c921d's.
- Smokes planned on 200690d2 (play-rt10 minimal env): menu FG on (smear, shown); user save x2 past f6470 (Jason late
  shot ~f5400-6500, waitress, counselor, Lucia, shirt, office luma); Series X 960p->1440p user save x1.
- p11w1 (927c921d warm-up, menu FG on, S): alive, devlost 0, tdr 0, last f5283 (rc=124 = 360 s cap, as ezm1's cold run);
  world f1083@86.5 s (warm ~42 s); builds 112 s, judge "NO SPEED VERDICT (BUILDING 81% of the speed window)": cold,
  59.2 ms/f, frames line p50 51.6 p99 145.7 worst 358.9, 1% low 5.63 fps: compile-bound, not a speed number.
- Queued p1: p11m (menu FG on, world+280), p11ua (user save FG off, VG6_STOP_AT=f6600, SECS=480).
- p11m1 (200690d2, menu FG on, S, warm: builds 0 s, world 45.8 s): alive, reach, devlost 0, tdr 0, last f5514 (world+280).
  63.3 ms/f w90 105.2 worst 245.6, gpu 25.7; frames 3121: avg 16.03 fps, p50 47.6, p99 229.6, worst 606.5 ms, 1% low
  3.57 fps. shown_per_rendered 1.00 the whole run (display off / not in front): FG NOT judged. vs p10fm1 49.2 (gpu
  12.4, shown 2.00, world+150 only): 30-s windows after world p10fm1 72/51/69/57/46, p11m1 155/52/71/68/104/69/45/47/
  110/75 ms/f: same pace to +120 s, then two GPU-heavy stretches (gpu 65.5 ms/f at +120 s and +240 s). Cause NOT read
  (no per-pass card times without DRED/GPU_TIMING; n=1; RT runs vary 40-60%).
  SMEAR GONE: shotfind (ref resE1 f5726) puts the scene at f5210-5514; hair continuous across x<=0.275/y .333-.5 in
  crops f5250/5330/5410/5474/5514 (scratchpad p11/smear_crops.jpg; resE1 f5726/5822 show the flat block). n=2 with ezm1.
- p11ua1 (200690d2, user save FG off, S, stop f6600): alive, devlost 0, tdr 0, last f6664, world 1016@41.6 s.
  42.9 ms/f w90 46.5 worst 55.9 (57-s judge window, same as p10da1 51.0 / p10db1 38.2 / h6ut2 39.0 / fc11h1 51.3),
  gpu 4.9; frames 1460: avg 23.57 fps, p50 35.9, p99 113.9, worst 173.0 ms, 1% low 7.87 fps.
  Jason late shot CLEAN f6376-6400 (shotfind ref fc11h1 f5688; fc11a1 camo for contrast). Waitress/counselor/Lucia
  clean (facesheet vs p10da1). Shirt clean by eye (f4552). Office luma median 1.00 (11/11, max pair 1.15; ratio of
  means .95): not overbright despite gpu 4.9. Sheets: scratchpad p11/{jason,faces,shirt,luma}_ua.jpg.
- Queued p1: p11sx (Series X, VICTORY_OUTPUT=2560x1440, user save, world+280, STALL_MIN 900). p11ub running.
- p11ub1 (same as p11ua1): alive, devlost 0, tdr 0, last f6618, world 1018@42.2 s. 43.6 ms/f w90 48.2 worst 51.3
  (56 s), gpu 7.2; frames 1436: avg 23.37 fps, p50 35.8, p99 116.3, worst 137.4 ms, 1% low 8.12 fps.
  Jason late shot CLEAN f6282-6306; waitress/counselor/Lucia clean; shirt clean (dark .062); office luma median .97
  (11/11, max pair 1.12, means .98).
- p11sx1 (200690d2, Series X 1706x960->2560x1440 "FidelityFX path, served by DLSS", user save FG off, world+280):
  alive, devlost 0, tdr 0, last f6571, world 1011@42.5 s, 0 "Exceeded" lines (sx101 0, sx4k1 1652), vram 13878 MB.
  48.5 ms/f w90 63.4 worst 64.0 (57 s), gpu 9.3 (sx101 63.2 gpu 18.9); frames 1282: avg 20.72 fps, p50 38.7, p99
  153.8, worst 196.1 ms, 1% low 5.86 fps. Jason late shot clean f5851-5875 (= sx101); shirt clean (dark .085);
  counselor f2235 + Lucia f2323 clean; waitress close-up not among the shots (wide f1179-1187 normal).
  Office luma 1.97 (6/11 weak matches): X profile reads bright in every X run (sx101 1.78 7/11, sxU1 1.81 7/11),
  so not new with play-rt11; looked: rooms lit up on X as before.
- T3 rgate-927c921d7: CHANGED on all 4 frames, refused 0, ledger PASS (1219/1419/1273/1274 = baseline), debug layer
  clean, C4 PASS, C10 as baseline, C9 cell KNOWN. vs xlate-ez 22255b2a's gate: intro (45) and cell (42) the SAME changed
  sets (same first cut + first ids); water 43 vs 42 (same first cut/ids; h6's water drift was judged noise); window 54 vs
  47, first change earlier (cut 204:131 #47392 1280x720 f26 mean[1] .0039->.0038), and #47392 reads .0038 in the
  baseline's own A/A (b086a69fc.aa3) and in 9a94ffc3c/ce012898c: a flapper. Timing intro 44.25 ms (A/A 44.91-45.55),
  water 62.20 (A/A 62.93-64.25). Retranslate differs ~1100-1300/frame (ez alone ~370-420): h6's DXIL change, expected.
- Lead 22:4x: p11mc queued p1 (menu FG on, world+280; user keeps the window in front) to decide p11m1's 63.3 ms/f.
- p11mc1 (200690d2, menu FG on, world+280): alive, devlost 0, tdr 0, last f6557, world 45.8 s. 45.5 ms/f w90 52.7 worst
  57.6 (196 s), gpu 8.5; frames 4437: avg 22.04 fps, p50 39.9, p99 113.8, worst 169.5 ms, 1% low 8.36 fps.
  FG NOT judged again: log 'display="off" in_front=false visible=0' every line (p11m1 same; p10fm1 display on, 2.00).
  30-s windows after world: p11mc1 137/90/82/43/43/45/45/46/51/50 (gpu 6-22) vs p11m1 155/52/71/60/104/69/45/47/110/75
  (gpu 66 at +120/+240) vs p10fm1 91/51/70/49/53/45: p11m1's GPU-heavy stretches absent in p11mc1 = run variance (1/2).
- Cache note: launchers translate into ext/victory_vg6/cache (victory_vg6.toml cache_dir); harness runs use
  VICTORY_CACHE_DIR=ext/cgbj_cache. Driver cache is warm now; the user's first play-rt11 start re-translates once
  (~40 s more load, from cold world 85 s vs warm 43 s).
## FINAL play-rt11 (11-30 ~23:00, lane stopped): SHIP CANDIDATE local/play-rt11 200690d2
- 9a94ffc3 + h6 643abb3f + xlate-ez 22255b2a + cpu10 63b355de (frame-time line only) + res10 8ebbe3d7 + faces2 bf935690
  + 200690d2 PRELUDE_UPLOADS=again default. No conflicts. T1 PASS, T4 PASS (927c921d and 200690d2); T3 927c921d CHANGED
  = xlate-ez's change set (intro/cell same, water +1 h6 drift, window +7 starting at an A/A flapper), refused 0.
- Ship table (judge window; frame-time line): menu FG on p11mc1 45.5 ms/f p50 39.9 p99 113.8 1%low 8.36 (p11m1 63.3,
  p50 47.6 p99 229.6 1%low 3.57); user save S p11ua1 42.9 (p50 35.9 p99 113.9 1%low 7.87), p11ub1 43.6 (35.8/116.3/8.12);
  X 1440p p11sx1 48.5 (38.7/153.8/5.86; sx101 63.2). Pictures: smear gone, Jason late shot / waitress / counselor / Lucia
  / shirt clean 3/3 user-save runs; office luma S .97/1.00; X bright 1.97 as every X run (1.78/1.81).

# lane play (12-01 ~03:50): play-rt12 = play-rt11x 4e80e589 + local/xpace 905b71b9 (+ slot fix) + console pacing default
Worktree ext/wt-playrt12, branch local/play-rt12: d4b72691 merge local/xslot 068e8ccb (xslot = xpace 905b71b9 + 068e8ccb;
xpace = prof 0e12d532, settle split 633ae162, async capture e99b83db, cap split, frame-wait diag, CAPTURE_SETTLE A/B,
pacing dc03751a, derived bound ed3ca04d, no-drain sweep 905b71b9) + 4ddde909 VICTORY_FRAME_PACE=console default
(=clock: old). No conflicts (linear on 4e80e589).
## Step 1: the dynamic-slot refusals (xpf1 73/f, xpa1 3/f)
- Cost (code + logs): a refused table drained the WHOLE line (settle_for_fence), looked once more, and on a second refusal
  its draw was DROPPED (draw.rs "a draw whose descriptor table found no free slots is dropped"). xpf1 02:37:01 window
  (frame ~3400, 51 frames): 110 indirect executions/f "prepare failed: a descriptor table found no free slots" (kind 10)
  + 2.8-7.9 ms/f "a blocking fence wait" settles; xpa1 01:54:44: 3.7/f dropped. => NOT harmless: missing geometry ~5 s.
- Pool: 262144 = 2^18 fixed (NVIDIA host heap 1,000,000 views - title's 737,855 slots); NOT derived from the need,
  and cannot grow on this card. Slots are held from recording until the flight lands (release_tables at landing).
- Not the 860 bound: depth stayed 2 (flip binds; "waits at 860 lists ... 0.00 ms" all windows), and both refusing
  runs refused in the same scene at the title's per-frame table peak: xpf1 19,389 tables/f, xpa1 16,155 (256 bound);
  the 4 runs without refusals peaked 14,0-14,5k. Most refusals came with the air already EMPTY (WHY_FENCE settles
  0.2-0.3/f vs 73 refusals/f): the holders are lists being recorded/queued, not flights.
- 068e8ccb (local/xslot): refusal waits for landings ONE BY ONE (wait_for_a_landing) and looks after each, until room
  or nothing in the air (never longer than the old drain); 5-s line in all builds "dynamic descriptor slots per frame:
  tables, slots, slots in tables of more than 64, the largest; refused at the first look, made after waiting for
  landings (ms), given up with nothing in the air (the draw is dropped); pool, the most held at once, at a give-up".
  The counter decides the next step: if "given up" > 0 the need of the frames being recorded exceeds the pool
  (per-list copies of big tables suspected; slots per table now counted). Tests descriptor::host 51 pass.
## Gates 4ddde909: T1 PASS (2717/2720, 0 lost), T4 PASS (prod+ship 215 s), T3 rgate-4ddde909d queued p2.
## Smokes (switches_smoke.sh, launcher env, no cgbase_env; S/X user save save_user_1128, menu FG on)
- r12x1 (X 1706x960->1440p, user save, world+280): alive, devlost 0, tdr 0, last f5880, world 1008@41.3 s.
  Log: "frame pacing ... (VICTORY_FRAME_PACE=console) on=true" with NO switch set; flip waits 1.00/f, depth 2 (most 2),
  guard 0, never presented 0; "sweeps ... settles=false lists_most=808-900".
  SLOTS: 0 refused, 0 waits, 0 given up in all 300 lines; peak 16,692 tables/f = 106,230 slots/f (~7 slots a table,
  ~20 % in tables > 64, largest 258); most held at once 211,866 of 262,144 (81 %) => held ~2 frames of the peak.
  A 19.4k-table frame (xpf1) needs ~123k/f -> ~245k held: the 2^18 pool has ~1.2x headroom at this scene's peak.
  Speed (n=1, RT noise): 73.9 ms/f w90 204 (58 s judge window), p50 55.4 p99 242.7 1%low 3.34 >100ms 141; windows
  w+0-95 48.6 / 95-215 61.4 / 215-280 66.5 ms/f (card 96 % busy) vs xbxc1 50.3/64.1/54.1, xpf1 46.6/52.1/55.6,
  xpe1 42.8/99.5/74.1: inside the X spread; no profile in this env so walkers not attributed.
  Pictures: faces (waitress, counselor x4, Lucia f2072 brown eyes) clean, r 0.98-0.99 matches; boat/Jason/shirt
  f4472-5872 clean. Office luma (rtc_matchluma) .77 (median .74, 11/11, r .94-.98) vs xbxc1 1.17/1.05 (r .60-.75,
  weak matches): now at S's range (.77-1.00), darker than the console in matched shots.
- r12s1 (S, user save, f6600): alive, devlost 0, tdr 0, last f6639, world 1023@42.4 s. Pacing on by default (same lines).
  SLOTS: 0 refused/given up; peak 21,704 tables/f = 131,961 slots/f; MOST HELD 240,003 of 262,144 (92 %): S's peak
  is tighter than X's. Refusals there would now wait for landings (not drop) while flights hold slots.
  Judge 41.8 ms/f w90 56.9 (p11ua1 42.9, p11ub1 43.6, xbsc1 45.7); frames line p50 35.0 p99 215.3 1%low 3.85 >100ms 76
  (p11ua1 35.9/113.9/7.87/65). Windows w+0-95 42.3 / 95-215 59.3 / 215-280 48.6 vs p11ua1 44.6/45.7/43.3,
  p11ub1 44.7/47.0/43.4, xbsc1 44.4/47.2/48.2: w95-215 +12 ms with card 87 % busy (75-76 % in the 3 bases); n=1.
  Faces (waitress/counselor/Lucia) clean, shirt clean, office luma .88 (median .83; p11ua1 .95/1.00).
  JASON LATE SHOT DARK: grey camo face f6535-6559 (scratchpad r12/j6543.jpg vs xbsc1 f6944 clean). = the faces
  lane's open intermittent (base 7/16 dark; PRELUDE_UPLOADS=again 5/5 clean before this). Two sweeps let go 2.8k +
  2.7k title-filled copies at 03:12:11/16, onset 03:12:23 (as the faces lane saw: a sweep before the onset).
  Suspect (not proven): 905b71b9 sweep without a drain (default under console pacing). Queued: r12t (repeat, f6700),
  r12d (same + VICTORY_SWEEP_SETTLE=1).
- r12m1 (S menu FG on, world+280): alive, devlost 0, tdr 0, pacing on; FG NOT judged (display="off" in_front=false,
  shown 1.00, as p11m1/p11mc1). Slots 0 refused, most held 203,646. Judge 55.1 ms/f w90 64.5 (192 s), frames p50 50.2
  p99 150.8 1%low 3.17 >100ms 85 vs p11mc1 45.5 (39.9/113.8/8.36), p11m1 63.3. 30-s windows r12m1 34/93/113/68/47/47/
  50/53/54/80/60 vs p11mc1 34/119/79/52/44/43/44/45/44/51/51: steady stretch +5-8 ms/f; flip waits 34-84 ms/f. n=1.
- r12t1 (= r12s1 repeat, stop f6700): alive, devlost 0; judge 37.5 ms/f w90 40.5, frames p50 33.7 p99 73.7 1%low 12.55
  >100ms 0 (best S judge window so far); windows 43.8/41.2/38.1 (bases 44.6-44.7/45.7-47.2/43.3-48.2) => r12s1's
  w95-215 59.3 was run variance. The run is faster, so f6700 = the boat dialogue: the Jason late shot (r12s1 f6535,
  ~world+276 s) NOT reached; faces/boat frames clean. Stop by world time (world+290) from now: r12u queued.
- r12d1 (r12s1 env + VICTORY_SWEEP_SETTLE=1, line shows settles=true): alive, devlost 0; judge 39.6 ms/f p50 33.6 p99
  173.6 1%low 4.04 >100ms 60; windows 43.6/67.4/54.5 (slow w95-215 like r12s1 -> variance, not the sweep mode).
  JASON LATE SHOT DARK again (f6071 silhouette, scratchpad r12/j_d1.jpg vs xbsc1 f6944 lit) WITH the sweep drain:
  905b71b9 is not the (sole) cause. play-rt12 2/2 dark at the shot (r12s1 camo, r12d1 dark) vs play-rt11/11x smokes
  4/4 clean (p11ua1, p11ub1, xbsc1, p11sx1). Next suspect: e99b83db async capture (the harness's drain every 8th
  frame gone; user launchers never capture, so play-rt11 users may see it too) or console pacing.
- CORRECTION (shot identity): the checklist's "Jason late shot" is the close-up with the radio (p11ua1 f6392): CLEAN in
  r12s1 f5647 and r12d1 f5247 (r12t1 not reached). The dark/camo face is a LATER shot (the plane, Jason at the wheel):
  pre-existing: xbxc1 (play-rt11x, sync capture, no pacing) f5991 camo face, xpb1 dark face, xpa1 dark strip;
  clean in xbk1, xpc1, xpd1, sxshow1, ssfg1, xbsc1 (sheet scratchpad r12/plane.jpg). NOT a play-rt12 regression;
  for the faces lane (same intermittent class, one shot later). r12c (CAPTURE_SETTLE=1) parked as moot.
- r12u1 (S user save, world+290): alive, devlost 0; judge 36.0 ms/f w90 43.0, frames p50 33.4 p99 83.3 1%low 10.45
  >100ms 3; windows 45.4/43.7/38.0. Close-up Jason clean (f6515); plane shot f7459 dim, the pre-existing class.
  SLOTS: 0 refused, but peak 21,480 tables/f = 132,390 slots/f and MOST HELD 257,313 of 262,144 (98 %).
## VERDICT play-rt12 4ddde909 (12-01 ~04:45)
- Gates: T1 PASS, T4 PASS, T3 rgate-4ddde909d queued (p2). Smokes 6/6 alive, devlost 0, tdr 0; pacing on by default
  in all ("VICTORY_FRAME_PACE=console) on=true", flip waits 1.00/f, depth 2, guard 0), "settles=false lists_most=808-900".
- S user save (3 runs reaching world+~280): r12s1 41.8 / r12t1 37.5 / r12u1 36.0 ms/f judge, p99 215/74/83, 1%low
  3.9/12.6/10.5, >100ms 76/0/3 (p11ua1 42.9 p99 114 1%low 7.9). X r12x1 73.9 (w+215-280 66.5, card 96 %; X spread
  52-74). Menu FG r12m1 55.1 (p11mc1 45.5; FG not judged, display off). Pictures: faces/shirt/close-up Jason clean.
- Slot risk OPEN at the root: the pool (2^18, fixed by the 1M-view heap) holds ~2 frames of the title's peak; S peaks
  reach 98 % held. A refusal now waits for landings (no drop) while flights hold slots; a drop needs the frames being
  recorded alone to exceed the pool. Root follow-up: slots per frame (~6 a table, per-list copies of the same tables).
