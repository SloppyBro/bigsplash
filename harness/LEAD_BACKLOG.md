# LEAD_BACKLOG (lead). Re-sorted 2026-11-30 09:15 by PLAN.md areas. History: archive/LEAD_BACKLOG_until_11-30.md.

## A. RT correctness
1. Builder BLAS header garbage (offset field) -> compaction/size read-back? -> VNV #718 BVH_SIZE_ANSWER (+#1413), Whiplash VICTORY_PRIORITY_READBACK idea. (xlate lane, running)
2. Office flicker / warm light comes and goes (pre-existing; base blinks too).
3. Rainbow face source (rebind hides it; NaN meter idea from Whiplash; miranda KEEP_CARD_WRITES needs a design port).
4. TEX_BY_ADDRESS (by-address texel copies): correct data but darker luma in some runs; parked until A1 lands.
5. Dark blocky wall patch, dark faces: re-check after A1.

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
1. H5 (running): VNV #3780, foxhound 39e33eb, VIctory #3871, foxhound water 85b56b9, VNV #3776.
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
