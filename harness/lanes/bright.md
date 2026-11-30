# lane bright (11-30): overbright runs (office luma > 1.1x console, low judge gpu)
Branch local/bright (worktree ext/wt-bright) = play-rt7 a7e60e9c + 4cb1a2a3 (VICTORY_XMEM_RT_LOW).

## Step 1: what goes missing
- Not draws or dispatches: title/host counts per frame are the same in normal and overbright runs ("frame presented"
  totals at f2048/f4096; refused/dropped 0 in both). The card works less (office gpu wait 0-1 ms vs 10-17 in p7asy1).
- What differs is the RT structures. Memory line "title memory by address: ... packed structures (N there)": normal runs
  830-950 at the first report; overbright p7asy3, rcw4, xmc2, rbq3: 0 for the whole run; rbr1 51; rcb2 472, rtwnu1 446,
  rtcu1 471, rtcz1 412. Pages held at world start 3.1k vs 5.5k, arenas 6 vs 12-20, "faults in all" 866 vs 2048 (cap).
  Set at boot, lasts the whole run. With no unpacked bottom levels, rays find nothing: ray-traced shadows/occlusion
  (shadow rays, irradiance-cache shadow trace, probes) give "lit", so the picture is flat and bright and the walkers are cheap.

## Step 2: why
- The title's 16 GiB GPU-only reservation (xmem "protection 0x801, kind 0x42000, flags 0x3") is placed by VirtualAlloc2
  at the first 16 GiB hole from 4 GiB (flags 0x3 = 40-bit range), after the host device took its address space.
  Normal runs: 0x1d00000000 (12 GiB below 2^37). Overbright: 0x2000000000 / 0x2100000000 (0 below), 0x1f00000000 (4 GiB),
  0x1f61c00000 (2.5), 0x1febf00000 (0.3). The by-address directory (MEMORY_PAGES = 2^21 x 64 KiB) ends at 2^37:
  memory.rs possible() refuses page >= MEMORY_PAGES - 1, so the builder's packed structures there are never landed.
- Dose-response over all logs (heap GiB below 2^37 -> mean packed at the 4th report): 0 -> 9 (15 runs, max 87),
  4 -> 435 (11 runs), 8 -> 1210 (10), 12 -> 1273 (292).
- Not the rebind or texaddr: the placement depends on host address-space use before the title's call (driver, DLSS).
- Exceptions: psmoke_a7e60e91 (heap 0x1e00000000, 912 packed): best match v_1026->f2597 r.94 is 38/35 (1.08); its 1.32
  median comes from poor matches (7/11, a white frame) and its judge gpu window (240 s cap) is another scene: likely a
  metric artifact, not this state. rbr3 (rtc-probe bfd043f7 "reset" variant, heap 0xc00000000, 949 packed, gpu 13.4):
  f2078 normal (1.13), f2462 shots 63 vs 33 (Lucia's face/shirt lit): a mid-run brightening, other build. Not explained.
- Long term: a directory that reaches past 2^37 (the 3977 MB page pool lands at 0x2100000000 in normal runs too).
  Upstream: VIctory-NVIDIA 45aa1b7 (#1041, every reservation capped at 2^37: dead here, no 16 GiB hole left) and
  f72cec77 (an 8 GiB spare reserved top-down at start, given back on refusal).

## Fix (4cb1a2a3, VICTORY_XMEM_RT_LOW)
- =1: at process start (run(), before Streamline/the host device) a 16 GiB placeholder is reserved TOP-DOWN in
  [4 GiB, 2^37) and handed to the title's matching request (same kind MEM_RESERVE|MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS,
  size 16 GiB; any other size gives it back). Top-down so the arena room (VICTORY_ARENAS_MB, bottom-up at device
  creation, 2 GiB at 0x100000000) and the other title pools keep their usual low places.
- =high: the placeholder in [2^37, 2^40): forces the bad placement (test). Unset/0: off (= a7e60e9c).
- Log lines: "the GPU-only heap's place held from the start (VICTORY_XMEM_RT_LOW) at=.. below_reach=..", then "..given the
  place held for it"; the xmem census line "protection 0x801 ... last <base>" gives the base in every run.

## Runs
- Gates 4cb1a2a3: T1 PASS (lap gate, LAP_LANE=bright), T4 PASS (prod+ship, 22 s).
- brhi1 (=high, user save world+280, play-rt7 ship env: TEX=0 FAST=2): heap 0x2000000000 (held, below_reach=false, given),
  packed 0,0,0,0 the whole run, office luma median 1.55 (6/11 matched), office gpu wait 0.0-1.7 ms = the overbright state
  reproduced on demand.
- brhi2 (=high): heap 0x2000000000, packed 0 all run, luma median 1.42 (6/11). Judge gpu 6.0 / 8.1 (not <= 5.5): the gpu
  number is a weak marker; "packed structures (0 there)" in the memory line is the exact one. =high: 2/2 overbright.
- brlo1 (4cb1a2a3, =1): RT heap held at 0x1c00000000 (below_reach=true, given), packed 926/1165/1137/897 (normal), luma
  median 0.91 (11/11). BUT the CPU 16 GiB heap (0x4, flags 0x21, asked just before; 0x1900000000/0x800000000 in every
  earlier run) found no 16 GiB hole below 2^37 and went to 0x2000000000. No harm seen in this run, but unknown ground:
  ba7bfd4d holds both heaps' places (same kind/protection as the title's calls). Rest of brlo stopped (runq_stop).
- ba7bfd4d brlb1: the CPU room was refused ("parameter is incorrect": a placeholder must be PAGE_NOACCESS; the title's
  0x4 request is of 64 KiB pages, reserved NOACCESS by XMemVirtualAlloc). Stopped. a0c60baa holds it NOACCESS.
- a0c60baa brlc1 start: CPU heap 0x1800000000, RT heap 0x1c00000000 (both held, below reach, given), arena room 0x100000000,
  and the 3977 MB page pool now 0x1400000000 (was 0x2100000000 = above reach in normal runs): a side change, watch it.
- brlc1/2/3 (a0c60baa, =1): heaps held below reach every time; packed 859/935/928 (normal). Luma median .77 / .77 / 1.21.
  brlc3 is NOT the heap class: f1623-2511 match the console (1.0-1.2), then from ~f2540 the light FLICKERS frame to frame
  (f2543 93, f2559 42, f2575 61, f2591 76 on one shot; 55 jumps >20 luma in f2300-3300 vs 0-7 in brlc1/2, brlo1).
  rbr3 is the same (45 jumps; heap 0xc00000000, packed normal). Base has it too: psmoke_4a9b8641 (53 jumps, matchluma .80).
  = class 2: the open "warm window light comes and goes" flicker (SCORECARD), separate from the placement. Not chased here.
- Gates a0c60baa: T1 PASS (lap gate), T4 PASS (20 s).
- brlc4/5: heaps held below reach, packed 930/842, luma .78/.87, gpu 12.6/10.3, 46.8/46.4 ms/f.

## Verdict (a0c60baa, VICTORY_XMEM_RT_LOW=1, user save world+280, play-rt7 ship env)
- =1: heap below 2^37 in 6/6 runs (brlo1 + brlc1-5), packed structures normal in 6/6, never the low-GPU state
  (judge gpu 10.3-21.9, 46-56 ms/f, devlost 0, alive 6/6). Heap-class overbright 0/6 (luma .77/.77/.78/.87/.91 and
  brlc3 1.21 = the class-2 flicker, not this). =high: 2/2 overbright, packed 0. Base play-rt7: heap-class 1/10 (p7asy3).
- The base rate is ~2-10% of runs (heap >= 0x1f00000000: 28 of 500 logged runs incl. brhi1/2), so 6 runs cannot show the rate drop
  by themselves; the evidence is the mechanism: the heap's base is logged every run and it is now below reach in 6/6
  by construction, and placing it above reproduces the state 2/2.
- Side effect to watch: with both heaps held top-down (0x1800000000-0x2000000000), the 3977 MB page pool lands below
  2^37 too (0x1400000000; above in normal runs). No harm seen in 5 runs.
- Ship: add VICTORY_XMEM_RT_LOW=1 to the launcher env (lead's call). Long term: a directory reaching past 2^37.
- Class 2 (light flicker frame to frame in the office, brlc3, rbr3, psmoke_4a9b8641): open, separate.
