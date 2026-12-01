# lane xbright (11-30/12-01): Series X indoor scenes too bright (office luma 1.8-2.0x the console)
Branch local/xbright (worktree ext/wt-xbright) off local/play-rt11 200690d2.

## Reference console
- GTAVI-Prologue.mp4: YouTube re-encode (1920x1080 60 fps, "produced by Google"), no note anywhere says S or X.
  Not needed for this defect: S and X share art and tonemap; a 2x indoor luma gap on one profile is a missing effect.

## Mechanism (from existing logs, no runs)
- The title's two big reservations are 24 GiB on X, 16 GiB on S ("title memory asked for as protection 0x801, kind
  0x42000, flags 0x3: 1 times, 24576 MB" p11sx1; 16384 MB p11ua1; same for the CPU heap 0x4 flags 0x21).
- VICTORY_XMEM_RT_LOW (bright lane, default 1) holds two 16 GiB places below 2^37 and hands them over only to a
  16 GiB request (take_rt_room: size != RT_HEAP -> None). On X both places stay held unused (32 GiB at
  0x1800000000-0x2000000000 wasted) and the 24 GiB heaps go above the directory's reach: CPU 0x2500000000, GPU 0x2b00000000.
- Result = the bright lane's overbright class: "packed structures (0 there)" in every memory report on X.
  Census of every X log with a 24 GiB heap: play-rt8+ (hold on) 0x2b00000000 -> packed 0 in 11/11 (p11sx1, sx101, sxU1,
  sxB1, sx4k1, sxdump1/b1, sxfg1, zsm1; memXL 0x24/0x25..); before the hold sx11/sxA1 0x1f00000000 (4 GiB below reach)
  -> 324/519 (partial). S p11ua1/ub1: heap 0x1c00000000, packed 935/1254/1150/891 (normal).
- So X has had (almost) no ray-traced shadows/occlusion in every run: rooms "lit up", walkers cheap.

## Prior art (address reach 2^37 vs the title's heaps)
| where | approach | X 24 GiB heap |
| bright lane a0c60baa (ours) | hold 2 x 16 GiB top-down below 2^37 at start, hand to the matching request | misses (size) |
| VIctory-NVIDIA 45aa1b7 #1041 | every reservation capped at 2^37 | no 16/24 GiB hole left after the host device |
| VIctory-NVIDIA f72cec77 | 8 GiB spare reserved top-down, given back on refusal | not the heap |
| VIctory #2263 (open) | hold room below 2^37 before DLSS starts (TileHeap) | S-sized |
| miranda 30b979e | 50 x 64 MiB low pieces at start for arenas | X runs RT off there (no RT = never saw it) |
| long term (bright lane) | directory reaching 2^40 (2^24 entries, 128 MB; shader emit + fault encoding) | would cover all |

## Fix (local/xbright, uncommitted until cargo check passes)
- xmem.rs: the held places are sized per console = the title's own request on that profile (title_heap: S 16 GiB,
  X 24 GiB, measured from the census lines); run.rs passes the console to hold_rt_room (it runs before console::set).
  A heap-sized request (>= 4 GiB, same key) of another size gives the held place back and warns ("a big heap asked
  for another size than the place held for it": the counter for a profile/title the table does not know), instead of
  keeping it held unused as before (X wasted 32 GiB below 2^37). S: same size, same order = same placement as before.
- Log lines renamed "a big heap's place held from the start (VICTORY_XMEM_RT_LOW) ... mb=.. console=.." and
  "a big heap is given the place held for it". No harness tool greps the old text.
- Approximate (named): the directory still ends at 2^37 (last 64 KiB page refused); a heap that does not fit below
  2^37 still lands past it. Root long-term: a directory reaching 2^40.
- Judge: mechanism = "packed structures (N there)" (S ~700-1250; X now 0) + the 0x801 census "last" base < 0x2000000000
  and the "given the place" lines; luma = rtc_matchluma.py (baseline p11sx1 1.97 6/11, p11ua1 1.00 11/11); faces by eye.

## Lead's pair sxshow1 (X) vs ssfg1 (S), play-rt11 200690d2, same save, display on (12-01 00:0x)
- sxshow1: heaps 24576 MB at 0x2500000000 (CPU) / 0x2b00000000 (GPU), packed 0,0,0,0,0,0 = the X class above.
  ssfg1: 16384 MB at 0x1800000000/0x1c00000000, packed 850/1099/1118/756/627/596 (normal).
- User: office "weirdly oversaturated" on X: consistent with no ray-traced occlusion (unoccluded coloured bounce light);
  to be judged by eye on the fixed runs, not claimed yet.
- Cafe black wall: on S too (ssfg1, packed normal) -> NOT this mechanism; rtc/flicker worker owns it.

## xbxa1 (4f7a40aa, X, user save, FG off): heaps fixed, pools pushed out -> violet haze
- Heaps given their places (CPU 0x1400000000, GPU 0x1a00000000, below reach); packed 1045/1251/1181/884/800... = S pattern
  (ssfg1 850/1099/1118/756/627, p11ua1 935/1254/1150/891/714) from the first report on.
- BUT the 0x2004 pool (6236 MB) went to 0x2500000000 and the 0x2404 pool (2413 MB, render targets) right after it, above 2^37
  (p11sx1 had them at 0x1400000000/0x1585c00000). Picture (sheet f2150-3500): rooms behind Lucia hidden by a flat violet haze,
  Lucia's eyes glow white/violet (f2194-2434, 3234-3394), counselor's glasses glow (f3314); matchluma median 1.47 (7/11, weak
  matches) vs ssfg1 1.07. Pre-hold X runs sxA1/sx11 (res lane "violet eyes") had the same pool placement (0x2500000000/0x2685c00000).
  p11sx1 (pools low, heaps high): no haze, flat bright. S: 0x2404 pool low in every run (0x249b20000); 0x2004 above reach in
  p7asy1 without harm -> the 0x2404 pool above reach is the likely haze/eye cause (not proven separately).
- xbxb parked (same build).

## Fix v2 4e80e589: one room for all big placeholders
- One placeholder room top-down below 2^37 at start, per console (S 40 GiB, X 60 GiB = heaps + pools + spare); every placeholder
  request >= 1 GiB takes its size off the top (split placeholder) in the title's order; a misfit warns once and goes to the host.
- Queued p1: xbxc1 (X 1440p, user save, FG off), xbsc1 (S, user save, FG off; baseline p11ua1). Judge: census lines (all four
  below 0x2000000000), packed vs S, the haze/eyes sheet f2150-3500, matchluma.

## xbxc1 (4e80e589, X 1706x960->2560x1440, user save, FG off): FIXED on the mechanism + picture
- Room 61440 MB at 0x1100000000..0x2000000000; CPU heap 0x1a00000000, GPU heap 0x1400000000, 0x2004 pool 0x127a400000,
  0x2404 pool 0x11e3610000: all four below 2^37; 0 "does not fit"/"could not be split" warnings.
- packed 1061/1458/1383/949/774/761/761/759/755/1194/824/1288/1239/715/622/575/480... = S pattern (p11ua1 935/1254/1150/891/714...).
- matchluma median 1.05 (10/11; ratio of means 1.17 from one bad match v_996->f1271 75 vs 27) vs p11sx1 1.97, xbxa1 1.47; S p11ua1 1.00.
- Sheet f2150-3500: wall/hooks/cabinet visible, warm light as S, no violet haze; Lucia's eyes brown (f2511, f2831) = S ssfg1 f2871;
  xbxa1 f3274 violet. Counselor's glasses normal. n=1 (mechanism is by construction; luma within S's range).

## xbsc1 (4e80e589, S, user save, FG off): S still right
- Room 40960 MB at 0x1600000000; CPU heap 0x1c00000000, GPU heap 0x1800000000, 0x2004 pool 0x1707700000, 0x2404 pool 0x1697850000
  (was 0x249b20000): all below 2^37. packed 941/1330/1126/884/716/708/702... (p11ua1 935/1254/1150/891/714).
- matchluma median .82 (11/11, means .85; p11ua1 1.00, p11ub1 .97, brlc S runs .77-.91). 45.7 ms/f (p11ua1 42.9, p11ub1 43.6),
  gpu 10.4, vram 13609 MB, Exceeded 0. n=1 a side: within S's run-to-run spread.
- X cost: xbxc1 52.4 ms/f, gpu 9.8, vram 14225 MB, Exceeded 0 (p11sx1 48.5 with no RT structures at all); texture "card has no room"
  lines 90 vs 44: RT data now competes for the card on X. Not a regression of the fix, the price of RT actually tracing.

## Verdict / handover
- Ship candidate: local/xbright 4e80e589 (2 commits on play-rt11 200690d2). Cherry-pick both; no launcher change (default =1).
- Gates not run: T1 (laptop is Linux: xmem.rs is Windows-only, so it gates nothing here), T4 (victory-gpu only, untouched).
  cargo check -p victory --features diagnostics clean (only the old victory-gpu warnings).
- Open: the directory still ends at 2^37 (long-term: reach 2^40). Office flicker / cafe black wall: rtc lane (S has them too).
