# LEAD_BACKLOG (lead). Re-sorted 2026-11-30 09:15 by PLAN.md areas. History: archive/LEAD_BACKLOG_until_11-30.md.

## A. RT correctness
1. DONE 11-30: builder BLAS header garbage fixed by VNV #718 BVH_SIZE_ANSWER (default since play-rt10).
2. Office flicker / warm light comes and goes (pre-existing; base blinks too).
3. Rainbow face source (rebind hides it; NaN meter idea from Whiplash; miranda KEEP_CARD_WRITES needs a design port).
4. TEX_BY_ADDRESS (by-address texel copies): correct data but darker luma in some runs; parked until A1 lands.
5. Dark blocky wall patch, dark faces, blotchy indoor clothes (zero-data class): re-check on play-rt10 (A1 + face fix landed); add a read-before-write meter.

## B. RT speed
1. Re-measure walker cost and the slow mode after A1.
2. dakisback2/VIctory-Nvidia-Linux hardware DXR path (VICTORY_HW_RT): read.
3. Tiled 4 GiB windows over title memory for walkers (per-node descriptor fetch). Walker cache (local/cg-walk) parked, ~1 ms.

## C. Streaming / memory model
2. Guard VirtualProtect batching out of the GUARDS lock (VNV #3760); write-watch refusals (#3779); OS page faults x2 with MAP_FAST.
3. UMA plan: read-only buffers in GPU-visible memory, lazy copy-back; Whiplash GPU-resident buffers (high risk).
4. Texture streaming: smoothing cap tried (no gain); levers left: FG-on A/B, TEXTURE_ROOM_PERCENT 85.

## D. Translator
1. vfx_triangleClip 6b82bc7d LDS 32,772 > 32,768 (dropped VFX?).
2. gate-full on the 26k corpus after each translator change; VICTORY_HOST_FLOAT (foxhound) later.

## E. Upstream
1. DONE (play-rt9) H5: VNV #3780, foxhound 39e33eb, VIctory #3871, foxhound water 85b56b9, VNV #3776.
2. Next pass ~12-02: VIctory #3487/#3484/#3396 (CPU), VNV input replay, VNV XMem placement #3767, foxhound CARD_BATCH/SUBMIT_SPLIT.

## F. Resolution / Series X (next big item, user 11-30)
1. Series S 4K output: render-target heap (title's own choice; spoof X + X swizzle constants, or VICTORY_RT_HEAP_MB).
2. Series X memory fit (17.5 GB seen; Advanced 13.3 GB plan); Whiplash residency idea (UNPROVEN: Whiplash reportedly crashes ~2 min in with memory issues).
3. VNV #3774 (X with explicit 1080p), #3755 (bars, not stretch), native-1440p start crash fix.

## G. Hygiene / tooling
1. Switch cleanup (468 switches): proven -> defaults, SWITCHES.md, retire dead; fix the TEX_BY_ADDRESS/rebind coupling.
2. T-cache: carry the shader cache across builds. T-exelock: a build must not swap the exe under a running job.
3. Input record/replay for real-play repeatable runs (VIctory #3833 / VNV).
4. Stallwatch off since 11-29 (user's call to restart).

## H. Final stage
Jason's beard (boat), the yellow-cap shirt, colour saturation/contrast vs console, hair/glass grain, Series X RT misses.
- C verdict 11-30 10:00 (xmem lane): MAP_ASYNC=2 (local/xmem-async ed31f705, GPU-timeline model) 0 device loss in 12 runs, but the boat gap (0.5-2.9 s) doesn't beat play-rt8's MAP_FAST alone -> NOT in play-rt9. Take into play-rt9: the list trail breadcrumbs (VICTORY_LIST_TRAIL, cheap) if smoke-neutral. Open for the memory-model study: we still change the CPU-side mapping on CopyPageMappings (console changes GPU tables only).
- G 11-30 15:10 (switches lane): cg-defaults' slowdown = dropping VICTORY_TEX_BY_ADDRESS=0. "=0" ARMS texture marking (pass off), which changes how builder structures land (menu packed 1749 vs ~1500) and is 10+ ms faster; unset = marking off. For play-rt10: make "marking on, pass off" the code default on local/cg-defaults, recheck 2 menu + 2 user-save runs, then ship the defaults bundle with the minimal launcher. Inventory: harness/SWITCHES.md (467: PLAY 177, EXPERIMENT 24, DIAG 140, DEAD 126); retire DEAD in a reviewed pass.
- Research 11-30 (xresearch/*/REPORT.md, Copilot, generic): (1) vk_guestmem_win: one imported guest region as a Vulkan BDA buffer + VRAM-resident 64 KiB page table; textures/RTs always VRAM, buffers zero-copy with promotion after N GPU uses; delete per-frame dirty copies; D3D12 fallback = OpenExistingHeapFromAddress1 + placed buffers; risks: import limits, PCIe-heavy titles, stale entries -> TDR. (2) dirty_tracking_win: ranked: software dirty bits on host writes, GPU-owned data with lazy readback, stop per-frame remaps, write-watch only on GPU-referenced ranges, coalesce/lazy re-arm traps, one memory-manager thread at the frame boundary. (3) dxil_limits: D3D12 = reserved-buffer mirror instead of a per-access page directory + SM 6.10 Variable Group Shared Memory (64 KB) when drivers have it; Vulkan = BDA + 48 KB shared on NVIDIA. (4) fg_emulator_pacing: one SL frame per guest flip, dedicated present thread with a 1-deep mailbox, markers on the same token, slReflexSleep with Reflex mode Off + frameLimitUs=0, +4-7 ms over no-FG is near-optimal (= what we have).
- play-rt10 open items (11-30 16:55): menu FG-on +3-5 ms vs play-rt9 (n=2); builder fault pages 46.4/f in p10db1 (play-rt9 8-26); faces' remaining uncovered path (levels-on-demand / sync bake uploads, lanes/faces.md); T3 rgate-9a94ffc3c pending.
- Res verdict 11-30 20:00: local/res10 8ebbe3d7 (res on play-rt10) T1/T4 PASS; Series X 960p->1440p user save sx101 63.2 ms/f gpu 18.9 (vs sxU1 46.1 on play-rt9 env; n=1 each, not read), 0 VRAM-over, faces/shirt clean -> PLAY_GTA6_SX.cmd. X 4K not viable (1652 VRAM-over, rainbow shirt). resF used 0.3333 -> 1279x719: use 0.33334.
- Smear rectangle: PRE-EXISTING (stock S 720p->1080p resE1 has it), fixed frame fraction (x<=0.275, y 0.333-0.5), shows before the hint box; title passes NO reactive/T&C masks, render size constant. Open: one dump run (local/res10-dump a4aaadec, world+280, 4 frames in the scene) splits colour vs motion vectors vs DLSS. Zero-data class candidate.
- play-rt10 faces: p10db1 f5894 black/green Jason face (res lane spotted): faces fix not complete -> faces' uncovered path (levels-on-demand / sync bake uploads).
- Speed verdict 11-30 20:30 (local/walkwhy d8bc105a, wwhy1): post-load long walks (f1278-1333, f22a 15-46x per group) = CORRECTNESS: builder stages read uncommitted pages (GPU-heap range 0x1e8bc10000.., read as zeros; 5062bc7a vertex stage 100-200/f + past cap, TLAS 190fbf0e ~40, refit 5279ae36 ~200 near 0) until the title's rebuild at f1333. Next: who should write those pages (write-fault + mapping history), then card-side backing for them (~50-100 lines memory.rs, switch). Same class as the zero-data lane -> hand to it. Cut spike f2168 = console-equal ray count (38x groups). Texture bursts: mostly real streaming; ~1/3 whole-texture re-sends around new pages.
- Cleanup 11-30 20:30 (user OK): 473 items (play-rt8 gs2 recordings, unreferenced shots/capsules >1 day, stale builds) -> C: 48 -> 162 GB free. List: archive/cleanup_1130_evening.txt.
- Early depth 11-30 21:00 (local/xlate-ez 22255b2a, VICTORY_EARLY_DEPTH=1 default, =uav, =0): translator now honours DB_SHADER_CONTROL bit 12 (DEPTH_BEFORE_SHADER) -> [earlydepthstencil] when the shader exports no depth (3009/12056 PS; 196/253 UAV-writing PS). Smear gone in ezm1 (menu save, n=1; 4/4 earlier runs had it). T1/T4 PASS; T3 CHANGED on all 4 frames = expected for a translator change touching ~3000 PS (lead sign-off 21:00: intended change, debug layer clean, ledger PASS, timing in A/A). Watch: KILL shaders with bit 12 now write depth before discard (console-like): alpha-tested holes -> A/B =uav.
- play-rt11 bundle (lead plan): play-rt10 + h6 (pending HOST_FLOAT office check h6hf0) + xlate-ez + faces fix (fc10a pending) + cpu10 frame-time line. Smokes: menu (smear, FG on), user save x2 to past f6470 (Jason face, counselor, shirt), office luma.
- Faces 11-30 00:30: VICTORY_PRELUDE_UPLOADS=again (in play-rt11) has NO mechanism: heap aliasing ruled out by design reading + counters (fc12a1/b1: 0 overlaps), fills complete with right bytes (fc11a1). Evidence it changes the outcome: 5/5 clean vs 7/16 dark with `all` (~6 % by chance). Marked UNEXPLAINED (not a root-cause fix). Folded into experiment A (memory model): its upload/copy ordering redesign must explain remade-copy upload placement; acceptance test = Jason late boat shot with `all`-equivalent ordering. No 3rd proof run (2-run budget).

## Re-sorted 12-01 00:10 (after the step-back plan; PLAN.md "Plan 12-01 00:00")
In streams now: (1) memory/CPU: refresh sizing done (~21 of 24 ms prep = memory-model work: textures 6.6-7, GPU-written landing ~6 all threads + read-backs 3.5, write tracking ~6-7, flight waits 3-4), texture latency, builder v10; next #3838 copy-back by class, partial texture uploads, #4173 marks. (2) RT/GI: flicker rtc11 (rfa/rfe), cafe black wall (S and X), X has NO RT structures (24 GiB heaps above 2^37, packed 0 all run; fix 4f7a40aa local/xbright). (3) bundle/tools: #4202 profiler port, play-rt12.
Backlog (not in a stream): walker per-step cost (mirror buffer); band-aid removal (PRELUDE_UPLOADS=again, TEX_REBIND, XMEM_RT_LOW reach limit, SIZE_ANSWER semantics); the ~1 % 90-100 ms steady hitch (cause unread); cut spike CPU content burst; translator vfx_triangleClip LDS 4 B over; VNV #4201 folded programs exact form; #4179/#4126 copy fixes; hardware RT after VNV #4323; 4K memory fit (user: maybe not needed); golden re-record (parked); Kelvaroq/Vulkan (later, only if D3D12 walls).
Every stream starts with an upstream check of its area (VNV/VIctory/foxhound/miranda/mandy open+merged PRs) and a prior-art table.
- 12-01 00:05 sxfgb1 closed by the user mid-run (not needed): excluded, not a crash.
- Memory verdicts 12-01 01:00 (lanes/xmem.md): (a) post-load builder fault = BLAS UPDATES passing index buffers other than those the source structure's leaves were built/rehydrated from (709-3793 per 200 f over f1021-1621 vs faults 1222-4054; then ~0); console code never bounds-checks v10 -> not our bound-check translation. Open: how a leaf ends past its table (geometry number indexes element table vs batch upload table?). NEXT FREE SLOT: builder-update semantics (stutter after load). (b) Texture latency: our refresh is NOT the delay (check->card 1-2 frames); the seconds of low detail come from when the title maps pages / picks detail -> new lead: file I/O + decompression throughput (console has hardware decompression) -> measure our HLE I/O/decompress rate and queue depth at cuts. (c) Class gains: title-buffer copies in place up to ~10 ms/f; write tracking 3-6; GPU-written kept on card 5-8 (stream 1 now); aliases ~0.3-1 (correctness).
- Pacing verdict 12-01 04:00 (lanes/xmem.md, 2 per side): console pacing + derived cap + no-drain sweep (local/xpace 905b71b9): calm card-bound windows 44-46 ms/f vs 51, same evenness; flip binds, depth 2, sweep drains gone. Whole-run p99/>100 ms dominated by RT walker blow-ups on BOTH sides (no-copy pages past the 2048 fault cap) -> TOP stutter item now (RT lane). Risk under check: dynamic slots refused 73 tables at the 860 cap (play-rt12 worker). Next memory items: boat-load hitch (submit thread 100-450 ms/f while the title maps 3-5k pages/s), Step A GPU-keep count.
- Tooling gaps 12-01 07:00: (a) the run's pdb gets overwritten by the next lane's build -> profiles can't be symbolized: vg6_run should copy the exe's pdb next to the run log (shared script: atomic edit). (b) 7 pre-existing failing unit tests (2 shader, 5 gpu) on xslot2 base, fail without the change too -> hygiene pass. (c) T3 blind to new user-data words (CBV_RUN): memory lane teaching the replay tool. (d) translator-changing builds need a warm run before a judged run (pipeline rebuild ~5 min).
