# drops lane (25 Nov, from vg6_t51.log = train/5 59cf0a7, cell scene)
1. Dropped per frame 312-343, of which 100% "a stage of the ray-tracing structure builder, which is off". 0 other reasons in t5.
2. Fixed earlier (in main): 6 wave64 CS refused (paired form), f133e35e, mesh f5e50eb2+ce3f0432 integer blend, 2da4beb3/6b82bc7d descriptors.
3. Left outside the cell (play1/w64 logs): PS_PuddleDetect 6b6db9f1/7d0f14ce and ShallowWaterSim ceb5eb68 ("descriptor read as data"), ~8/f where water shows.
4. Unknown: play1 "indirect prepare failed" 48-96/f outdoors (pre-census build); needs an outdoor run with the census.
5. Reaching 0 = running the builder (VICTORY_BVH_BUILDER=1): lab's 28918b71/caa78b8c work. Drops lane can't move the number further in the cell.
6. Next for drops: translator fix for "descriptor read as data" (water/puddles), then outdoor census.

## Precise writes offline check (26 Nov, local/resident)
1. shaders_v1 on vs off (probe_precise_writes, 2,665 programs): 13 declare less, all ray tracers reading title memory by address only (f22a76fc, 6d7fe774, 0873f80d, f607780a, b58eb3ca, 3592426e, 36f04a4e, 32ed072b, 559d9f01, a1b20bc4, e8c96235, afeea48b, 17829ac7). Builder stages (stores/atomics by address) still declare. No program has a title root UAV, so the root-UAV half changes nothing.
2. Safety: a by-address store can only lower through memory_flat, which sets writes_guest_memory (flat() refuses other global writes); a write through a handle of unknown origin (select/phi) now declares every root UAV (c808e64).
3. cap3: no dispatch records declared_writes (all []), builder off, so a per-range coverage check is not possible from it; its 13 tracer dispatches (5-9 each) store only through tables/textures, unaffected.
4. Verdict: nothing uncovered found; res-precise1 may run. Remaining risk: a tracer writing title memory through a descriptor that points into a by-address copy (not by address) - unchanged path, still declared by its table.
5. cap3d follow-up (26 Nov): its declared_writes are also all [] (only after-readbacks per dispatch). It showed a real gap: by-index (heap-picked) buffer views are refreshed but never declared written (draw.rs heap_buffers), so a by-address reader writing such buffers relied on memory.rs declaring all copies. Fixed (edb3bb9/b7cb7df): any buffer store/atomic through a non-root handle keeps the declaration. Now 4 of 2,665 programs declare less (RTDistantShadowTrace variants a1b20bc4/17829ac7/afeea48b/e8c96235, texture-only outputs); in cap3d their only after-diffs on the next dispatch are the captured indirect args (copy u64::MAX-3). res-precise1 repointed to b7cb7df.
