# lane builder (11-30): the RT builder's faulted reads by address
Base local/play-rt8 a0c60baa. Branch local/builder (worktree ext/wt-builder). Runs: play-rt8 launcher env + XMEM_RT_LOW=1.

## Diag (local/builder)
- cda6b392 / 4b0adbd6 / e8769db4: VICTORY_BUILDER_FAULTS=1 (diagnostics): each program that comes to title memory by
  address gets its own section of the faults' buffer (64; 48 programs in the menu), every faulted page is classed when
  the faults are read: null (<1 MiB), low (<4 GiB), top (>=2^37, the clamped last entry), held, uncommitted (not
  readable; with e8769db4 split into unmapped = the title unmapped it last / mapped_unreadable / never mapped),
  buffer, capped (committed title memory past the 2048 fault cap: never brought), title (brought now).
  Lines: `bfault frame= section= prog= reads= uses= pages= [class=per_frame/distinct ...] low=[..] uncommitted=[..]`
  every 200 frames per program; `bfault_prog` (first dispatch: builder flag, root addresses, constants);
  `bfault_upload` (e8769db4: address words in upload blocks by class when the list is recorded).
  Scripts (scratchpad): bfsum.py <log> [--progs] (B=builder W=other storer S=shared R=reader), memline.sh, series.py.

## Step 1: re-measure on play-rt8
- The memory line's split ("N pages that had no copy (M by programs that only read)") is on in the play env
  (TEX_BY_ADDRESS=0 arms the halves). Builder pages/f (mean of last 12 lines): play-rt8 brlc1-5 296/111/112/117/40,
  brlo1 93, bfw1/2 73/134, bfm1/2 407/162; play-rt7 p7us*/p7asy* 55-314, rcwm1/2 136/159. Run to run 3-10x; the RT-heap
  fix did NOT change the builder's faults (heap-class runs: brhi 11-25, p7asy3 139: the builder had nothing to build).
- The builder's 17 core stages (3cea4534 f6e47efa 3b90165a 6f6a359d 4b5aedc0 198f6dfd cb9647e7 bb55c842 14394a32
  e9585883 f6eb6498 e63d22c4 3df629ff f28a33a8 5552dac6 162216b9 ffd93c8a) fault ~0. The faults are a few programs:
  - 5062bc7a (geometry stage: per record of view4, a geometry descriptor in an upload-memory table (view5), reads
    vertices by address: ptr+idx*12 dwordx3): uncommitted 34-52/f, 2900-3000 distinct pages per 200 f, examples in
    "free" address space (0x2cdf50000, 0x2ec500000) and the RT heap's unmapped placeholders; capped 3-16/f.
  - 5279ae36 (refit: per 128-byte record of view0, base = hi dword << 8, nodes at base + ptr>>3<<6): low 19-27/f
    (1700 distinct pages <4 GiB = base 0 + node offsets), null 1-2.5/f; bfw2 also uncommitted 34/f.
  - 190fbf0e, 35e51bb2 (top-level stages, instance count 0x2b9/0x8d6 in constants): uncommitted 2-10/f in the
    0x3xxxxxxxx region (a reservation that is not the title's).
  - menu bfm1 (32 sections, the late stages shared section 0): 338/f = null 11 + low 22 (the SAME ~22 pages every
    frame: 0x10000-0x180000) + uncommitted 300 (4275 distinct/200 f) + capped 45.
  - readers (walkers): uncommitted 3-15/f each (0x3xxxxxxxx, free), capped 1-15/f (texture pages: rtc lane's domain).
  - held ~0 (no late landing), buffer ~1/f, top ~1/f.
- Walker slow mode vs builder faults: within a run the switch tracks the builder's level (wkoffb1: walk 28-52 ms/f
  with builder 192-202 pages/f, then 11-15 ms/f with 97-147; wkon1 22-31 with 102-176 -> 7 with 64; wkoffb2 7 with 57-63
  -> 18 with 187). bfw1 walkers med 5.5 ms/f, builder 73/f (5279ae36 uncommitted 0.7/f); bfw2 16.9 ms/f, 134/f
  (5279ae36 uncommitted 34/f, 5062bc7a 52/f). Not all: wkonb1 builder 130-140 with walk 7-9.

## Step 2: classes -> causes (in progress)
- Upload tables (bfault_upload, bfx1): 120-255 address words/f, all held at record time, none uncommitted.
- Instance descs of the top level 190fbf0e (bfault_instances, bfz1, title memory as the CPU has it): 2249-3308 descs,
  masked 0-800, readable BLAS 1666-2518, NONE in 0x3xxxxxxxx, but 41-47 name RT-heap addresses that are NOT readable
  (e.g. 0x1db4120100, 0x1d53780100): structures with no memory behind them on our side.
- Mapping history (XMemMapPhysicalPages[Scatter] hook): the faulted RT-heap pages were never mapped or unmapped through
  XMemMap* (unmapped class ~0); a8ed6b17 adds XMemVirtualAlloc commits and VirtualFree to the history (not run yet).
- Walkers + 190fbf0e/35e51bb2 read unbacked pages almost only in [0x380000000,0x400000000) = RT heap >> 3 (bucketed
  examples: 45-105 of ~100-150 per program). Walker addressing (dataflow): base (descriptor, or instance+60 << 8) +
  (ptr >> 3) << 6 = the documented format; the raw-use site is not found by reading. 29b0b858 VICTORY_FAULT_SITE=1
  (translator) puts the console instruction offset in each fault note -> bfault_site lines (run bfs).
- Candidate cost arm: 6f66e263/cade1e2c VICTORY_MEMORY_ZERO (live): unbacked/low pages read a zero page without notes.
  Lead: diagnostic arm only, not to ship (hides garbage reads).
- bfs1 (29b0b858, VICTORY_FAULT_SITE=1, menu): fault sites (console byte offset mod 8 KiB, pages/f):
  190fbf0e 0xb24 uncommitted 41.6 = 0x4b24 `global_load_dwordx4 v[63:66], v[25:26]` (node at v[23:24] + ((v21>>3)<<6),
  v[23:24] = the instance's BLAS VA from the desc (v_cndmask at 0x184/0x188; no later write to v23/v24 in the ISA
  before 0x4b24 in program order; loops/labels after it not checked). Its faulting addresses are 0x30fa80000-0x3e1580000:
  v[23:24] must then be ~VA>>3 (root offset <= 8 GiB): the BLAS address register holds the wrong value HERE on our side,
  while the CPU-side descs hold full VAs (bfz1). Next: check the translated DXIL for v23/v24 around 0x4b24 (spill/LDS
  register file? 190fbf0e is a spilled builder program: spill::is_spilled), or capture one lane's v[23:24].
  f22a76fc 0x19ec 18.4 / 0x1994 6.7 / 0x185c capped 2.0; 6d7fe774 0x137c 10.4 / 0x1324 3.5; 35e51bb2 0x564 7.5;
  5062bc7a 0x598 99.5 / 0x204 58.5 (vertex loads), 0xe8 capped 18; 5279ae36 0x908 104 / 0x8dc 56 / 0x854 52 low (base 0).
  ISA listings: `victory.exe shader-info --disasm ext/shader_dumps/<hash>.compute.cdxil` (scratchpad 190fbf0e*.isa).
- alignbit translation (lower.rs 11710) read: correct.

## HANDOVER (builder, ~250k): state
- Branch local/builder head a8ed6b17 (wt-builder). Not gated (no T1/T4): all diag behind switches; VICTORY_MEMORY_ZERO
  (6f66e263, cade1e2c live) and VICTORY_FAULT_SITE (29b0b858, translator) are the only non-diag changes, both off.
- Step 3 (fix + A/B) NOT started: the cause of the RT-heap>>3 reads is not found yet (see bfs1 above). Do not ship ZERO.
- Run switches: scratchpad sw.txt = play-rt8 launcher env + XMEM_RT_LOW=1 + GPU_TIMING=1 + D3D12_DRED=1 + BUILDER_FAULTS=1
  (timing runs are 117-128 ms/f: no perf verdicts from them).
