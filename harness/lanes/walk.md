# walk lane (11-30): RT walker cost per traversal step
Base local/play-rt7 4a9b8643. Branch local/cg-walk (worktree ext/wt-walk). Menu save, FG off, launcher env + rt7 extras
(MAP_FAST=2, TEX_REBIND=1, TEX_BY_ADDRESS=0), GPU_TIMING=1, DRED=1, stop f3100 (as rtwnt).

## Findings (offline, f22a76fc/6d7fe774/3592426e/b58eb3ca, translated by the rt7 exe, dxc -dumpbin)
2. LDS ring: all four walkers are wave32 (exec_lo), ring = lane*4 + 128*k masked 0x7fc (16 x 32 lanes, 2 KiB).
   Ours: NumThreads(32,1,1), WaveSize=32, @lds [512 x i32], index = countbits((1<<WaveGetLaneIndex)-1) = host lane.
   One wave per group, lanes distinct: no aliasing, no bug.
3. "21 directory looks per step" is the STATIC count in loop 735 of f22a. Dynamically a box step makes ONE look
   (the node test's; the metadata dwordx4 of leaf/instance shares it via MEMORY_NEAR; the 6 looks before the test are
   the stackless-restart path, the rest leaf/instance handling). Chain per step: pointer -> directory -> heap
   descriptor -> node: 3 dependent loads vs the console's 1.

## Change: VICTORY_WALK_CACHE (default on, =0 off), 96369816
Per-thread LDS cache (page, heap slot, start; 3 rows x threads past the title's LDS) of the last node page with a
copy, carried across steps; same page = 1 LDS load + compare instead of the directory load and fault test. Pages
without a copy are never cached (looked up and noted every step, as before). Exact: the directory is constant within
a dispatch. Walkers only (wave32, nodes by address, not builder). f22a: LDS 512 -> 608 dwords; 4/4 validate.

## Results
- Gates 96369816: T1 PASS (0 lost), T4 PASS. T3 run 1: intro/cell/water PASS, gs2_window CHANGED (#1795/#1796
  1280x720 mean[1] 0.0007->0.0008, cut 227:798, "written by ?"): the same pair flipped in 34b8afc8 and 72d51d8c gates
  (non-walker writers 34fb51b8...); base 4a9b8643 gs2_window PASS; rerun of 96369816 gs2_window PASS -> flake, T3 PASS.
- Timing (GPU_TIMING, last 6 big blocks, ms/f), same exe, judge gpu 59.7/61.9 (not the <=5.5 overbright state):
  wkoff1 (cache off): f22a 3.08, 6d7f 1.76, b58e 1.45, 3592 1.04, 36f0 0.52, a1b2 0.43 = 8.3; timed card 36.5
  wkoff2 (cache off): f22a 4.81, 6d7f 4.22, b58e 2.26, 3592 1.91, 36f0 0.59, a1b2 0.44 = 14.2; timed card 42.2
- All 8 runs: packed structures 971-1006 there, devlost 0, nocopy 60-61 (valid). Steady medians (big blocks after the
  first 10, timmed.py), walkers sum ms/f; every side is BIMODAL (slow = walker-only state, non-walker card time flat):
  off fast: wkoff1 7.79, wkoff2 10.19, wkoffb2 7.69 (mean 8.6) | off slow: wkoffb1 37.1
  on  fast: wkon2 6.40, wkonb1 8.42 (mean 7.4)                | on  slow: wkon1 22.3, wkonb2 19.5
  fast f22a off 2.20/3.24/2.60 vs on 2.04/2.46; 6d7f off 2.18/3.07/1.78 vs on 1.48/1.80; b58e 1.39/1.71/1.53 vs
  1.13/2.00; 3592 0.75/0.98/0.86 vs 0.85/1.23.
- Verdict: cache ON is -1.2 ms/f (~14%) in fast mode, within the run-to-run spread at n=2-3 a side: no proven gain.
  Exactness: T1/T3/T4 PASS (same pictures). The slow mode (3/8 runs, both sides) dominates walker time, not the
  directory look. Next: the slow mode's cause (per-dispatch timing), then the heap descriptor per step (tiled windows).
  New bases: play-rt8 a0c60baa (rt7 + XMEM_RT_LOW=1).
