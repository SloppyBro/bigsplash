# lane xlate (11-30): the builder's 0x3xxxxxxxx reads, translation or data?
Base local/builder a8ed6b17. Branch local/xlate (worktree ext/wt-xlate).

## Step 1: 190fbf0e 0x4b24, our DXIL (offline)
- Tools: `victory.exe translate --list` with VICTORY_TRANSLATE_ONLY=<hash> VICTORY_EMIT_DUMP=<dir> (+ VICTORY_FAULT_SITE=1
  needs a diag exe: ext/exe_cache/29b0b858...-diag; ext/VIctory/target/release changes under you), then
  `ext/tools/dxc_1.9.2609/bin/x64/dxc.exe -dumpbin`. Site constant in the note = (offset>>2 & 0x7ff) << 21.
- ISA: v[23:24] = desc dw14/15 (v_cndmask 0x184/0x188, only writes in the whole program); v21 = BLAS hdr dw12 & 0x3fffffff;
  0x4b24 address = v[23:24] + ((v21>>3)<<6).
- DXIL (site 0x4b24 = or 1495269376, the only one): lo = trunc(zext(v21>>3)<<6) + %v23, hi = (shl>>32) + %v24 + carry;
  %v23/%v24 = select(mask, desc load elt 2/3, 0): the SAME SSA values feed the header loads at 0x1ac/0x1b4 (sites present).
  All 24 copies of the pattern use them. 35e51bb2 0x564: zext(rec dw15)<<8 + zext(rec dw14 & 0x3fffffff >>3)<<6: faithful.
- No miscompile. Arithmetic: page hi byte 3 at 0x4b24 => v24 in {1,2,3}; 0x1ac never faults, so v[23:24] is committed
  memory with a copy (BLAS>>3 = 0x38..-0x40.. sits in the uncommitted reservation and would fault at 0x1ac). So base =
  a structure in title memory 0x1-0x3xxxxxxxx + a garbage header offset (<= 8 GiB) into the 0x300000000 reservation.
- Corpus (dataflow.tsv, `>> 3) << 6)` in a by-address read): 19 programs (builder stages + walkers).

## Step 2: bfault_roots + VICTORY_FAULT_PROBE (diag, local/xlate)
- bfault_roots (with bfault_instances): structures by region (gpu heap 0x1c.., cpu heap 0x18.., title below, other) and
  the CPU-side header's root node (zero / committed / in 0x3.. / other).
- VICTORY_FAULT_PROBE=<native code bytes>@<hex offsets> (+FAULT_SITE=1): those loads note every page; bfault_probe lines
  give per site the address's bits 32-39 histogram (GPU view). 190fbf0e = 100800 bytes.

## Step 2 result: xpr1 (46322c20, menu, FAULT_SITE=1 FAULT_PROBE=100800@14c,1ac,4b24, f2600)
- GPU view (bfault_probe, notes per 200 f): 0x14c descs hi 0x1; 0x1ac header loads hi 0x1 13.5k, 0x1c-0x1e 23k, never 0x3;
  0x4b24 node loads hi 0x1 20.8k, 0x3 7.2k (the faults), 0x1c-0x1e 52k. 35e51bb2 0x564/0x6a0: all hi 0x3.
- CPU view (bfault_roots): instances name 1131-1140 GPU-heap structures (996 root committed, 63-67 garbage headers, e.g.
  0x1de688b100 h=0x40ecb439, 0x1c3b58c100 h=0x3faaaaa8) and 1328-1470 title-memory (0x1_xxxx_xxxx) structures, all with
  header dw12 = 0 on the CPU side.
- => the faulting lanes are DYNAMIC structures in title memory whose header root pointer is garbage on the GPU side
  (offset 2-8 GiB into the 0x300000000 reservation). Not a translation fault. Fits trustno1's "dynamic structures overlap"
  (compacted size read before our answer lands -> the compaction copy writes over neighbours).
- Probe notes count as "held" pages (inflate pages/f); use FAULT_PROBE only for diagnosis.
- Corpus: 19 programs read by `(x>>3)<<6` node offsets (dataflow.tsv): builder stages + walkers; same DXIL shape, no fix.

## Step 3: VICTORY_BVH_SIZE_ANSWER port (local/xlate-size a39da0b1 on 46322c20)
- trustno1 801070ae (#718): wraps XboxBvhBuilder prebuild-info + batched-build; puts the max result size in each
  compacted-size slot before/after the call; shadow put_changed keeps the answer against the builder's late store.
- Conflicts resolved (run.rs, hle lib.rs, shadow.rs: answer kept before remapland). dxr tests 7/7 (--features diagnostics;
  the lib tests do not build without it on this base: copystat/take_drops, pre-existing).
- Screening xsb1 (c15b7375, menu, n=1, probes on) vs xpr1: 190fbf0e uncommitted 45.7 -> 1.7 pages/f (0x4b24 hi-0x3 notes
  9136 -> 344), 35e51bb2 11.9 -> 0, walkers f22a 29.4->1.7 6d7f 21.7->0.9 b58e 12.3->1.7 3592 9.1->1.0, refit 5279ae36
  low 382 -> 0, GPU-heap garbage headers 63 -> 23; 5062bc7a unchanged (vertex loads, separate). 5.4k answers by call 4097.
- ce012898 = + note_title_mapping off-Windows fix (laptop build broken since 6f66e263). Gate: T1 PASS, T4 PASS, T3 queued.
- User-save A/B (same exe ce012898, SIZE_ANSWER=0 vs 1): xaboff1/2 (no DRED: GPU_TIMING prints the per-command times only
  with VICTORY_D3D12_DRED=1 -> no walker ms); xton/xtoff x2 with DRED queued. absum.py (scratchpad) for the numbers.
- T3 ce012898: FAIL (timing) gs2_intro 49.73 ms vs A/A 47.68-48.31, pictures same; gs2_cell/window PASS (timing not
  judged); gs2_water CHANGED (#1452/#1453 zero 61.4->63.0%). My DXIL is unchanged by default (probe/site off), and the
  port is host-side (T3 blind to it): this is the play-rt8 stack vs the cgbase baseline, not verified against a base gate.
- User-save A/B (ce012898, SIZE_ANSWER=0 vs 1; xtoff1 EXCLUDED: user's Esc, pause/map menu f2675-2731):
  builder pages/f off 82.6/104.0/127.9 (xaboff1, xaboff2, xtoff2) vs on 29.7/34.9 (xton1/2).
  per program off->on: 5062bc7a 32.9-89.7 -> 0.6-3.8; 5279ae36 5.0-64.9 -> 2.0-2.9; f22a 6.8-145.6 -> 1.6-4.5.
  packed 454-548 both sides (user save runs sit at ~450-560; ~930 is the menu save's level).
  walker ms (timmed, DRED runs): off xtoff2 med 7.7 (mean 22.8); on xton1 23.2, xton2 16.2. More walker work with
  answers on (sound structures are traversed instead of garbage ending early?) - n small, bimodal.
  ms/f (GPU_TIMING runs, no perf verdict): off 107.0/113.2, on 134.7/117.0.
  luma (rtc_matchluma, counselor shots): off xaboff1 0.93, xaboff2 0.80, xtoff2 0.78; on 0.71/0.72; faces alike (sheet).
- xtoffb1 (replacement for xtoff1, frames checked: no menu): builder 109.0 pages/f, packed 546, walkers med 13.3 ms/f,
  luma 0.79. Totals: builder pages/f OFF 82.6/104.0/127.9/109.0 (mean 106) vs ON 29.7/34.9 (mean 32), about -70%;
  walkers med OFF 7.7/13.3 vs ON 23.2/16.2 (ON costs more: real structures traversed); luma OFF 0.78-0.93 vs ON 0.71/0.72.

## State (handover)
- Branches: local/xlate 46322c20 (diag: bfault_roots, FAULT_PROBE), local/xlate-size ce012898 (+ BVH_SIZE_ANSWER port
  a39da0b1, answer-count log c15b7375, off-Windows build fix ce012898). Gate ce012898: T1 PASS, T4 PASS, T3 FAIL (timing
  gs2_intro, see above). Worktrees ext/wt-xlate, ext/wt-xsize.
- Open: 5062bc7a vertex reads unbacked (not size-related on the menu run), 23 GPU-heap structures still with garbage
  headers, walker cost up with answers on (needs per-dispatch timing to tell work from slow mode).

## Early depth (11-30 evening, smear hand-over from zero): local/xlate-ez 22255b2a on play-rt10 9a94ffc3 (ext/wt-ez)
- Mask writers 85ed05c1914e0874 / 5436c45060d74ebe / 8ba01719b71d1d35: DB_SHADER_CONTROL 0x1450 = Z_ORDER early-then-late,
  KILL, EXEC_ON_NOOP, DEPTH_BEFORE_SHADER (bit 12). The console tests depth BEFORE them; we ran them late (no flag emitted).
- Corpus (examples/ps_dbctl.rs, scratchpad ez/psctl_*.tsv): memory-writing PS: shaders_all 919 of 1546 have bit 12, every
  other one is LATE_Z + EXEC_ON_HIER_FAIL (clean split; no z-export with bit 12). Run dumps: 196 of 253. All PS with
  bit 12: shaders_all 3009 of 12056 (incl. 1710 non-writing with KILL: early depth also means depth is written for
  discarded pixels, as on the console).
- Change: ShaderFlags bit 3 (ForceEarlyDepthStencil) when bit 12 set and no Z export. Per shader (stage data), no
  pipeline key needed. VICTORY_EARLY_DEPTH=1 (default) | uav | 0 (old); in the shader cache key. Unit test
  depth_before_shader_declares_early_depth.
- Smear scene = MENU save (resE1 f5686-5894 S, sxB1, zsm1); the user save is on the boat there (no smear scene).
  Run ezm1 (menu save, play-rt10 minimal env, S, world+280) queued p2; T3 rgate-22255b2a6 queued; T1, T4 running.
- Gates 22255b2a: T1 PASS (2717/2720 validate, as play-rt10; regress/dataflow as before). T4 PASS (157 s).
  T3 CHANGED all 4 frames (play-rt10 was CHANGED on water only): no refusals, debug layer clean, LEDGER PASS, contracts as
  base; retranslate differs 419/1419 cell (base 110); first changed textures 480x272 f41 / 640x360 f34 / 1280x720 f16
  (cell: zero 95.7 -> 99.8%: fewer mask-like pixels set, fits the hypothesis); timing intro 45.30 ms (A/A 45.36-45.99),
  water 66.13 (A/A 65.55-66.88). Needs a sign-off as an expected change if the run confirms.
- Run ezm1 (22255b2a, MENU save, S, play-rt10 minimal env, world+280; alive, last f5709, 52.3 ms/f; world at 85 s vs
  ~43 s in p10 runs: translator hash changed -> cold shader cache, so ms/f not comparable; based on play-rt10, no
  frame-time line). SMEAR GONE in the hint-box shot: hair continuous across the x<=0.275 / y 0.333-0.5 rectangle in all
  45 frames f5357-5709 (zoom: scratchpad ez/zoom1.jpg vs resE1 f5726-5894, where the flat banded block is plain).
  Prior menu runs reaching the shot: 4/4 had it (resE1, sxB1, resC1, zsm1). n=1 on the fix side.
  Window/cell shots within the p10m1/p10mb1/p10fm1 spread (w_p10.jpg). Indoor shed effects: past every menu run's end.
- Open: T3 CHANGED needs the lead's sign-off; a 2nd run (or reach a 2nd smear scene) before it goes in a play build;
  VICTORY_EARLY_DEPTH=uav for an A/B if any KILL-shader depth change shows up (foliage/alpha-tested holes).
