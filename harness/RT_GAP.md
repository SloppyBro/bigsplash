# RT_GAP: from "translates" to "lights the prologue" (vrt lane, 2026-11-25, worktree ext/vg6-rt, branch local/rt)
Sources: fork docs/fork-ray-tracing.md, code (bvh.rs, emit/intersect.rs, victory-gpu pipeline.rs), fork issues #16 #17 #173,
fork PRs #36 #46 #33 #156, upstream VIctory PR #1198, our Leonida RDNA2 measurements (wt-xlate docs/design.md "Ray tracing").
Measured here: `VICTORY_HOST_WAVE=32 victory translate --list --validate --pipelines` on our 4080 (rtout/*.txt in the worktree).

## How it works (no DXR)
- Trace = title compute code: per-thread LDS stack, raw 40-bit address loads, `image_bvh[64]_intersect_ray` per node
  (716 sites in 64 programs: 638 32-bit form, 78 64-bit). Only that instruction is emulated (DXIL, emit/intersect.rs).
- Structures: console node format (64 B box16, 128 B box32, triangle nodes, instance nodes). Static BLASes ship serialized
  and are rehydrated; dynamic BLAS + TLAS are built every frame by 52 XboxBvhBuilder.dll compute programs.
- Nodes are read through the title-memory directory (one entry per 64 KiB page -> host copy); one lookup per node, two
  for box32. A page with no host copy reads 0 (store dropped); counted, never seen so far (#16 reports 0).

## Translation status on this PC (RTX 4080 SUPER, 32-lane)
- Trace/lighting programs: all translate + create pipelines EXCEPT 5: shadowmask:CS_TraceShadowRays_{Full,Half,Quarter,
  Eighth,FullAdaptive} -> "a descriptor read only as data" (~0x1e00: the TLAS address is read out of a heap descriptor
  chosen by a per-wave index). Fix exists: fork PR #156 part 1 (SLOT_ADDRESSES: 2 more dwords per heap slot with the
  view's title address; table 8 -> 24 MB per view heap). Gives 4 of 5; FullAdaptive then stops on a lane mask read as data.
  Everything else RT (RTShadowTrace*, DeferredGather_*, ScreenProbes_TraceRays_*, IrradianceCache_*, PPR_Raytrace,
  LaserLightShadowRaytracing, CollisionRaytraced, GatherAlphaVBuffer*) validates and creates pipelines.
- Builder: at 32 lanes 49/52. The 3 failures are the 512-thread block-scan passes @0x99160 #dc78c5de69c7c155,
  @0x9a830 #322ed4ad832bdea6, @0x9be80 #d441b097704ab616: "a first-lane read where not every lane runs" (v_readfirstlane of
  a wave-uniform LDS sum inside a per-console-wave loop). Fixes: PR #36 (lane_uniform tracks uniform ds_read, fixes the
  operand-range bug) or PR #156 part 2 (also tid>>6 and loop phis, greatest fixed point). Either gives 52/52.
  Without VICTORY_HOST_WAVE=32 (default 64) all 52 emit but 9 pipelines are refused (WaveSize 64 on NVIDIA).
- The host runs builder dispatches all-or-none and only with VICTORY_BVH_BUILDER=1 (pipeline.rs Builder).

## What still stands between "translates" and "lit prologue" (ordered)
1. DONE on local/rt 7900e19 (PR #156 ported, apps/victory/tests/ray_tracing_programs.rs): TraceShadowRays_{Full,Half,
   Quarter,Eighth} and the 3 builder scans translate + create pipelines at 32 lanes (builder 52/52; rpf compute +4, none
   lost). FullAdaptive fixed in 671ce52 (numeric "mask" read as its number): all 5 trace programs now translate.
2. Builder still OFF by default (VICTORY_BVH_BUILDER=1); #156 saw static-world RT shadows with it off (one 3090, by eye).
3. Builder runtime crash: code-level cause found + fixed (cbb0ead, see RT_EXP16.md); needs one in-game run. Was (#16, 4 machines incl. 64-lane RDNA4 without any approximation): 7-14 s after the builder
   starts the title's CPU code reads builder output whose bounds are still the empty fill (f32 +inf/-inf, f16 0x7c00/0xfc00)
   and follows a pointer of that fill -> 0xc0000005. Write-back traced: stores land where pointed, no stray stores, no
   missing pages. Leading hypothesis: builder stages read STALE inputs (memory.rs: a copy another list renumbers is only
   refreshed at that list's submission; title CPU writes between builder stages not re-uploaded). Needs an offline replay:
   capture one builder batch's inputs and run the 52 stages in our harness, compare to a CPU BVH of the same triangles.
4. Box test semantics: FIXED here (efb9dc4). Fork followed Mesa (near=min(lo,hi)) so the title's empty boxes for absent
   children were hits at -inf sorted first; a walk that stops at the first none leaked light. Now as RDNA2 hardware:
   plane by inverse sign, NaN-skipping entry/exit, sort key max(t,0), network (0,2)(1,3)(0,1)(2,3)(1,2).
   Fork PR #464 (ordered min<=max per axis) also makes empty boxes miss, but kills any box with a NaN bound (RDNA2:
   that plane stays open, measured) and keeps Mesa's sort key/network and inverse clamp. Kept ours (efb9dc4).
5. Triangle words differ from hardware (Leonida measured RDNA2, 564 rows): hardware returns (k*T, k*det, k*bi, k*bj), k =
   |d[kz]|^3, ignores the supplied inverse, a miss is (copysign(inf,k*det), k*det, ...), one hit per shared edge (fork:
   both). Leonida census of all 716 sites: words are divided by w1 (ratio-invariant) and sext(w1[31:16]) is only used
   as a SIGN (v_mul_i32_i24 by +-1, then < -1 / > 0), which agrees. So no consumer sees the scale: low priority.
6. Return mode 0 (triangle id + hit status) refused by name; census: title always sets bit 120 (mode 1). OK.
7. Static structures: rehydrate is a builder entry point; with the builder off it is unclear what the trace programs walk
   (stale/zero TLAS?). Verify offline which builder programs rehydrate and whether the TLAS is built by the builder.
8. Unknowns kept: console (gfx1013-class) rounding (RDNA2 rounds slab math toward zero, we round to nearest; ties only),
   instance/procedural node kinds 6/7 (returned as triangle miss; programs do not test them).

## BVH format assumptions (all in bvh.rs, checked against Leonida + five-star docs)
pointer = (byte>>3)|kind; node = base(desc w0 + w1[7:0], 256 B units) + ((ptr & ~7) << 3); box children at 0..15,
box16 halves from byte 16 (12 B per box), box32 floats from 16 (24 B per box, bytes 112-127 unused); triangle node: 5
vertices + id dword at 60 (bits1:0 = I vertex, 3:2 = J), tri k uses vertices {012,132,234,240}. Descriptor: w1 bit31 sort,
w3 0x8900_03ff (type 8, barycentrics). 64-bit form: base 0, address folded into the pointer.

## Performance risks (none of this measured in-game)
- Node test alone: 48-50 G box / 91-95 G triangle tests/s on an RTX 5070 (PR #46, cache-hot). Real cost is elsewhere:
  directory lookup + dependent raw loads per node, LDS stack, 32-lane split of 64-lane traversal (divergence), the
  4096-pass loop cap. Upstream's map search was 16 dependent loads/access (ours: one directory lookup).
- Builder every frame (52 dispatches incl. 512-thread scans) plus write-back of its output into title memory: #156 saw
  frame time 0.3 s -> 4 s with the builder on (one card); #16 saw 3,500-4,000 merges (170-200 MB) per run segment.
- Today's frame is 2-8 fps without RT; 30 fps with RT is the least certain M5 item (PLAN.md). Fallback: half-rate traces.
- Alternative (#17): intercept BuildRaytracingAccelerationStructureBatched2X -> host DXR BLAS/TLAS + rewrite traces to
  RayQuery. Big, but removes the builder and uses RT cores. Keep as plan B after 1-3.
  Reuse candidate for plan B: VIctory's native DXR 1.1 backend, ext/VIctory/crates/victory-gpu/src/raytracing.rs
  (744 lines, 0237ecadb, PR #702): host BLAS/TLAS buffers tracked by title VA, BuildRaytracingAccelerationStructure with
  geometry/instance translation, AS SRVs. Our title builds in compute, so this is the host half only. Nothing to port now.

## Offline evidence in this lane
- emit/scene_tests.rs: CPU-built console-format BVH (box32/box16, empty-box absent children), hand-encoded trace loop,
  256 shadow rays -> card equals CPU walk word for word, CPU walk equals brute force. Fails with the old box test.
- 311-case node test comparison passes on the 4080 + WARP with the hardware box semantics.
- Not yet: running the title's own builder programs offline (needs a captured batch; see item 3).

## State 2026-11-25 (parked by run budget)
- #16 builder crash: unsolved. Mapped (RT_EXP16.md): builder writes box nodes over live C++ objects at their GPU alias
  (+0x6_0000_0000), mainly XboxBvhBuilder.dll@0x2b5b0 within 1 MiB of the output base the title gives it.
- Ruled out: our merge path (only GPU-changed bytes), card merge (CARD_BUFFERS=0 crashes), view guard (8dd30ab, crashes),
  remap-in-flight (rt16s MAP_SETTLE=1: 830k pointer words clobbered; rt16n RELAY=0, no flights: still crashes, 33k).
- Next (offline): what @0x2b5b0 reads to size/place its output (views[2] = host-heap upload block via loose window,
  constants), replay one dispatch from logged args; fxceless #601 docs. vmem's b796af6 (duplicate window copies) may add
  damage. MAP_SETTLE stays opt-in (no evidence), not handed to vmem.

## Must-solve: card memory pressure from builder copies (light lane, 2026-11-25)
allq_1 (full builder + VICTORY_BVH_QUARANTINE=1, local/light 4c63b8e) survived but ran 8.9 s/frame: GPU memory 13.3 GB
dedicated + 11.4 GB shared (rtnob0_1: 5.7 GB shared); textures re-uploaded 400-600 MB/frame (4.4-5.5 s prep). The builder's host
copies take the card's room. The real fix (copy-back on) keeps the same copies, so it needs a cap/eviction for builder
buffers or a smaller texture budget. Cheap tries: the texture-room switch (lower budget %), a builder-copy cap.
