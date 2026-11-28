# RENDER_MODEL: how this title renders a frame, and what our layer must guarantee at each stage

Owner: arch3 (Fable), 2026-11-26. Base: CGBJ = local/cgbase (ext/vg6-cg, 2822e34 on codec-d/cool_fox f4b48ad).
Written from our evidence only. Nothing was built or run for this document. The plan derived from it is TECH_PLAN.md.

## 0. How to read this

Every claim carries a tag:
- **[K: source]** KNOWN: measured or read in code/logs. The source is named.
- **[I]** INFERRED: follows from names, structure or one observation. Not checked.
- **[U]** UNKNOWN: we need it and do not have it.

Sources (short names):

| Short | File |
|---|---|
| ATLAS | harness/FRAME_ATLAS.md, ext/atlas/shotp-1375/summary.txt |
| CGA | cgbase atlases from the recorder (dataflow, step 7): ext/atlas/golden-window, golden-intro (Series S, 01e44d3), recp (Series X window, 2822e34): summary.txt, ledger.txt |
| COV | harness/test_out/full_corpus_cgbase_w32.txt, cgbase_wave32_refusals.tsv |
| CG, CGP | harness/CGBASE.md, CGBASE_PLAN.md |
| FRT, FND, BJ, RPL, ARC | ext/cgbj/docs: fork-ray-tracing.md, findings.md, bug-journal.md, replay.md, architecture.md |
| RTG, AV2, RA | harness/RT_GAP.md, ARCH_V2.md, REVIEW_ARCH.md |
| L/x | harness/lanes/x.md (dataflow, lab, light, port, resident, look, drops, vrt, laptop) |
| NL | harness/notes_lab.md, notes_light.md |
| SC, WG, FACTS | harness/SHADER_COST.md, WORLD_GAPS.md, FACTS.md |
| code | ext/vg6-cg/crates (file named) |

**Caveat that applies to every pass table below.** Section 1 now comes from cgbase recordings [K: CGA]: the golden
window and intro frames (Series S) and recp (Series X window), with command order from the recorder and bindings from
`replay --flow`. The pass tables of sections 3-10 still come from the old-base atlas (shotp-1375: Series X, about 7 fps,
the window view). Pass structure, program names and hashes are the title's and carry over; resource ids, timings and
"our form" columns do not. Notes on the cgbase atlases:
- Bindings come from `--flow --flow-slots 261 --flow-wanted lanes/dataflow_table_slots.tsv`: every table descriptor
  the index says a program uses. An indirect command's writer is followed back through our argument clamp. That step
  is coarse: the clamp batches several sources, so the named writer is the last title pass that wrote any of them.
- No pictures yet. Per-command card times exist for recp only (card2/cmd_ms.tsv).
**[K: CGA, L/dataflow 28]**

## 1. The frame at a glance

| Fact | Value | Tag |
|---|---|---|
| Golden set gs_* (cgbase 4be5a3d, Series S): commands / lists / indirect (writer found) | window f1786: 23,930 / 303 / 4,231 (4,231); intro f1900: 9,666 / 285 / 1,153 (1,152); cell f4968: 15,287 / 338 / 4,972 (4,971). These recordings also carry the capsule bridge's tags: 2,210-3,798 "capsule tag" immediate writes, which are ours and not the title's | [K: CGA gs_window, gs_intro, gs_cell] |
| Commands / passes / resources, Series S window (golden) | 13,228 / 1,989 / 42,329 (296 lists); our layer's own passes: 1,228 commands (card compares 706, changed-word uploads 362, argument clamps 160) | [K: CGA golden-window] |
| Same, Series S intro (golden) | 9,318 / 1,616 / 40,317 (298 lists) | [K: CGA golden-intro] |
| Same, Series X window (recp) | 11,200 / 1,543 / 41,295 (302 lists, 40 submissions, 1,066 pipelines) | [K: CGA recp, recp notes.txt] |
| Old base, Series X window (shotp) | 9,867 / 5,050 / 9,922 (finer passes: the frame-shot layer split commands differently) | [K: ATLAS] |
| Views per frame | ONE view: one G-buffer pass, one shadow pass (same in all three cgbase frames) | [K: ATLAS "Settled", CGA] |
| Render / tonemap / present size, Series S | 1280x720 G-buffer and depth; 1920x1080 tonemap and final composite; 3840x2160 UI and present | [K: CGA golden-window, golden-intro] |
| Render / present size, Series X | 2560x1440 render; 3840x2160 UI and present | [K: CGA recp, ATLAS] |
| Shadow atlas | 2048x1824 (Series S), 4096x3640 (Series X) | [K: CGA] |
| Indirect commands | 4,213 (S window), 2,548 (S intro), 4,692 (X window). Writers found in the frame for 4,206 / 2,548 / 4,691. The misses: CS_RelocateVfxStartIndexLocation (its args come from DefragHeap_ComputeRelocations, refused on cgbase) and two culling inits that read last frame's args (history). Main writers: BatchCullMeshlets (main view 1,829, paraboloid shadows 1,785), then MaterialTile, weathering, ray-bin and irradiance-cache arg passes | [K: CGA ledger.txt C3] |
| Indirect mesh draws | about 5,130 a frame, 5.5 groups each on average | [K: SC] |
| List calls recorded by the title | about 37,000 a frame over several title threads | [K: L/resident cgbase] |
| Title frame interval | 30 Hz (SetFrameIntervalX 33,333 us); the title's own work is about 33 ms | [K: FACTS 06:45, FND] |
| Programs in the whole title | 25,889 containers: 14,247 vertex+pixel, 8,765 mesh, 2,682 compute, 195 geometry | [K: COV] |
| Amplification (task) shaders | none | [K: WG, VIctory world log] |

Commands by RENDER_MODEL stage (atlas group mapped to a stage; pass_ledger.py) **[K: CGA ledger.txt]**. The gs_* golden
set is first; the older 01e44d3 Series S and the recp Series X frames are kept for comparison:

| Stage | gs window | gs intro | gs cell | S window (01e44d3) | X window (recp) | Largest groups |
|---|---|---|---|---|---|---|
| 2 geometry / visibility | 4,764 | 2,485 | 6,481 | 4,882 | 5,481 | skinning/facial, G-buffer, depth prepass, culling |
| 4 shadows | 1,971 | 78 | 1,793 | 2,063 | 2,171 | cascade shadow draws; the intro has almost none |
| 1 copies / clears | 11,173 | 2,771 | 436 | 3,413 | 440 | texture uploads from staging: gs window streamed 10,942 at f1786 |
| 6 hair / skin / SSS | 458 | 192 | 259 | 724 | 829 | hair strands, SSS |
| 7 transparency / forward | 273 | 135 | 263 | 179 | 199 | particles; water in the intro |
| 5 lighting / GI / RT | 317 | 260 | 562 | 305 | 312 | tiled lighting, screen probes / denoise, irradiance cache (RT resolves left out). The cell frame has the most |
| 8 post / present | 200 | 225 | 249 | 293 | 298 | post, UI |
| our layer | 1,095 + 3,473 tags | 1,146 + 2,210 tags | 1,194 + 3,798 tags | 1,228 | 1,346 | card compares about 630, changed-word uploads 264-369, argument clamps 119-212, plus the capture's capsule tags |

Ledger flags: 22 programs in the window and cell frames, 17 in the intro (no PPPC shadows, no lightAtlas_Trail). Which ScanMip levels run varies by frame **[K: CGA ledger.txt FLAGGED]**:
- 20 APPROXIMATE: ShadowRenderTiled*PPPC x4, ClusterLightsWorldSpace, ProjDecalResolve Scalarized/Vectorized (they write the G-buffer), IrradianceCache Shade/IntegrateSH, GatherDiffusion, GenerateShadowMasks_HairOnly, GenerateShaderBinOffsets, DeferredFallbacksAlpha_SkyProbe, TemporalResolve2 FrameStatistics, GatherDensityAreaForReadBack, ScanMip0-3, ptfx lightAtlas Sprite/Trail.
- 2 wave-wide: CS_Visibility, CS_Tiling_Generate_Opaque.

Order on the card: one burst structure in all three frames **[K: CGA ledger.tsv in pass order]**.
1. early compute: culling setup, skinning and facial animation (about 1,500-2,700 commands; one early post/UI pass of about 120 sits between hair and the G-buffer);
2. hair strands;
3. G-buffer with depth prepass (1,200-1,600);
4. shadows (S window and X: about 2,000, in four runs);
5. light (tiled lighting, probes, irradiance cache, SSS);
6. transparency and particles (water in the intro);
7. post, tonemap, UI, present.
Old-base shotp had the same order, in four bursts separated by 7-fps submission gaps **[K: ATLAS]**.

## 2. Cross-cutting console semantics (apply to every stage)

| # | Semantics on the console | What the layer must guarantee | CGBJ today | Tag |
|---|---|---|---|---|
| X1 | Unified memory. CPU and GPU see the same bytes at once, at no cost | Every byte one side writes is what the other side reads, in queue order | Host copies of title buffers; CPU writes found by write watch + guards and refreshed; shader writes found by hashes on the card and landed back; "noticing, moving, waiting" is the whole cost | [K: FND "The one idea"] |
| X2 | Shaders reach title memory by raw 40-bit address (RT builder, traversal) | The same page gives the same bytes through every path | Directory per 64 KiB page into arenas or buffer copies; a page that is not there is a LOST access (read 0, store dropped) | [K: code memory.rs comment, FRT] |
| X3 | The title maps one physical page at more than one address (aliases 0x6_0000_0000 apart) and remaps pages while streaming | A write through one view is visible through the other; remaps apply in queue order | Not measured on cgbase. On the old base 30k of 33k view pages were aliased and 13-40 pairs diverged per check | [K old base: FACTS 04:03, RA appendix] [U on cgbase] |
| X4 | Descriptors are 32-byte records in ordinary title memory; the CPU copies and edits them freely | A descriptor read by a shader is the one the title last wrote at that slot | View records in title tables, mirrored to host heaps; 400,000 slots looked at, 40,000 mirrored a frame | [K: FACTS 21:05 heap 1,245,184 x 32 B; FND] |
| X5 | 64-lane waves (wave64) in compute; cross-lane ops (ballot, bcnt, readlane, DPP, permlanex16) see all 64 lanes | Same per-wave results on a 32-lane host | Ladder: exact per-wave idiom, exact forms with group barriers ("without skips"), wave-wide for 2 pinned kernels, then "local waves APPROXIMATE", else refused | [K: code emit/mod.rs 455-665] |
| X6 | Dispatch flag 0x20: counts are threads, not groups | Tail threads beyond the count do not run | VICTORY_THREAD_DIMENSIONS, on by default; the tail-thread stop is not checked by us | [K: CG] [U: the check] |
| X7 | Indirect arguments are written by GPU passes a few commands earlier; console signature type 105 (stride 12), DISPATCH_MESH (type 10) | The consumer reads what the generator wrote; garbage records must not hang the card | Clamp pass per record, per-list budget, VICTORY_INDIRECT_REST=0, INDIRECT_BATCH=2 | [K: WG, FND, CG] |
| X8 | Atomic appends give run-dependent order (also on the console) | No pass may depend on an order the console does not guarantee; our replay must not flag it as a fault | Recorder merges around it (`merge.rs`); `--diverge` names such passes | [K: L/dataflow 4, RPL "Runs that differ"] |
| X9 | The title's CPU reads GPU results 1-2 frames later WITHOUT checking they arrived (BVH compacted sizes; ocean height maps) | Results land in title memory no later than the console would deliver them | Submissions land up to two frames late; ocean read-back on (TEXTURE_BACK) | [K: FRT "Known gaps", FND "Boats sank"] |
| X10 | Cross-queue sync through memory values: a list waits until an address holds a value another queue writes | Lists run in the title's intended order across queues | queue.rs cuts submissions at waits and holds lists until values arrive | [K: code queue.rs 98-280] |
| X11 | How many title queues exist and what runs on a compute queue | - | not measured | [U] |
| X12 | Pixel quads: wave reads of a neighbour's value; on AMD helper lanes take no part | Same neighbour set | Fixed in lineage ("square holes and dashed edges in shadows") | [K: FND] |
| X13 | Float rules: `v_mul_legacy_f32` (0 x inf = 0), reciprocal 1 ULP, DXIL Log is base 2, normalized codes to nearest | Bit-compatible where a consumer branches on it (culling, ray/box) | Legacy multiply emulated (fmul + 2 fcmp + select); LEGACY_MUL=0 lost the cell's walls on the old base | [K: SC 3.1, FACTS 07:03, FND] |
| X14 | Mesh shader output above 32 KiB, mixed interpolation modes in one packed row, POPS (primitive-ordered pixel shading) | Same raster result | 71 + 48 programs fail the DXIL validator but NVIDIA takes them; POPS programs translate, mapping not audited | [K: COV] [U: POPS mapping] |
| X15 | Precompiled pipeline blobs: device slot 0x218 (compute FSPX) and 0x1c8 (graphics FSPX) | Either build them or the title must fall back | Both return E_NOTIMPL; over 2,048 calls of 0x218 in cg21; fallback on cgbase NOT proven (probe `followed_by_plain` built) | [K: CGP A19, NL 0x1c8/0x218] |
| X16 | Title hang watchdog: 30 s without a main-loop heartbeat ends the process | Captures and slow frames must not trip it | VICTORY_TITLE_WATCHDOG=0 ported (5387c74) | [K: CG] |

## 3. Stage 1: streaming, residency, memory

**What the title does**
- Streams through DirectStorage into physical pages; textures arrive BCPack-compressed in console tiled layouts and
  the title asks the XG texture computer for layouts. **[K: FACTS (BCPack 14:25, XG 11:50), ARC crates]**
- Keeps per-frame constants inside big title buffers and inside the descriptor ring (480-byte constant buffers at
  regular steps inside a 174 MB heap buffer). **[K: L/resident BET 3; FACTS "constants inline in the ring"]**
- Defragments a GPU heap on the GPU: `CS_DefragHeap_ComputeRelocations` (02384a60, wave64) runs once a frame.
  **[K: COV, ATLAS coverage]** What it relocates and who consumes the relocation list: **[U]**.
- Texture streaming feedback passes exist (10 passes a frame, 6 programs). **[K: ATLAS summary]** Their consumer (CPU
  read-back of wanted mips) is **[I]**.
- "Bakes": one-shot ped/decoration material bakes that must be uploaded before the draw that uses them. **[K: BJ 19:15]**

**Resources**: title buffers (vertex, index, constants, structures), the descriptor heap, texture pages, GPU-written
buffers the CPU reads (culling outputs via atomics, ocean height/displacement maps, BVH sizes). **[K: FND, RPL]**

**CGBJ today**
- Host copies with a write-watch journal; refreshes per flush set (about 21,470 ranges a frame, 344 kernel askings
  over 9.3 GB of which 9.27 GB is unchanged). **[K: L/resident "refresh lever"]**
- Copies of small title buffers in card memory (CARD_BUFFERS_MIN_KB=64); the rest in 4 MiB windows in PC memory
  that draws read over the bus (5.5 GB on Series X). **[K: L/resident "VRAM spill"]**
- Texture residency budget, staging pools, UPLOAD_AHEAD, LEVELS_ON_DEMAND, TEXTURE_NO_WAIT, SHOW_AFTER (a slot shows
  a texture only after its upload ran; fixed a device loss every ~16 min on AMD). **[K: CG, FND]**
- Shader writes land back on a thread of their own (16 MB a frame as dwords on AMD). **[K: FND]**

**Known gaps**

| Gap | Evidence | Tag |
|---|---|---|
| DefragHeap 02384a60 refused at wave 32 and dropped 1.0/frame: what the title moves is never relocated | COV, cg3 log via ATLAS; fixed offline by local/cg-paired 3a00925 (not merged) | [K] |
| Card memory over budget on Series X: 16,123 MB used of 14,924; 11,480 MB in shared PC memory; 721 texture passes made none for lack of room | L/resident "VRAM spill" | [K] |
| min-LOD clamp (#1210: blurry textures) and COPY_SOURCE state after the water read-back (#1170) missing in cgbase | CGP A6 | [K] |
| Textures rewritten through DirectStorage are not sent again (PAGE_SETTLE / TABLED_REREAD absent); CGBJ's README: "textures appear late" | CGP A15 | [K] |
| Table stores do not mark their descriptor slots (PORT_DESCRIPTORS absent) | CGP A16 | [K] |
| Dynamic descriptor slots ran out (NVIDIA pool 262k) and a draw was dropped; mitigated by `release_tables` | BJ 16:00 and 21:30 | [K] |
| Results that differ run to run (atomics) make A/B pictures noisy: 5.1 % of K16 tiles differ between two identical runs | vg6_history cgaa1~cgaa2 | [K] |

**Unknowns**: alias and remap behaviour on cgbase (X3); whether upcopies ever overwrite card-written words in live
frames (`VICTORY_UPCOPY_CHECK=1` exists, never run by us); what DefragHeap's consumers do when it is missing; the
Series S profile's memory and resolution differences.

**Coherence under test (T4, lanes/t4.md, local/cg-resident)**: descriptors written after a dispatch is recorded and
before it is submitted are used correctly ONLY with `VICTORY_RELAY=2` + `VICTORY_THIN=1` (both in the shipping set,
ref/cgbase_env.txt); with either missing the dispatch reads zeros (neither the old nor the new view). The shipping set
is the verdict, so play is safe. Both are production defaults since d5d1efd (THIN) and earlier (relay stage 2; only
the crate's own tests run without them): scenario 6 passes with no variables at all (T4, 78cc214).
**[K: T4 scenario 6, harness/tools/t4_bisect.sh]**

## 4. Stage 2: scene, visibility, geometry

**Passes**

| Pass group | Programs (hash where known) | Console wave | Tag |
|---|---|---|---|
| Skinning, blendshapes, facial (1,749 commands) | PedStandardSkinning, blendshape and StickyLips programs, small matrix ops | mostly 32 | [K: ATLAS] |
| Simulation | cloth, wind (166 commands); water sim (244), ShallowWaterSim ceb5eb68 | - | [K: ATLAS, L/drops] |
| Instance and meshlet culling | InstanceCulling_CS_* (Prop/Slod/Tree BatchCull, BatchNoCull, ImposterOnly); culler 369cbe90 (wave64, no barriers, relies on one wave); CS_CullMaskPass, CS_LodBlend | 64 | [K: FACTS 12:00, 01:13; NL] |
| Tiling and bins | CS_Tiling_Generate_Opaque, CS_ResetTiles 9ef9a9d8, CS_GenerateShaderBinOffsets 8dd8d739, CS_MaterialTiles | 64 | [K: ATLAS cost table, L/dataflow 24] |
| Depth prepass (501-693 commands) | LinearDepth*, PositionOnly, AlphaPrepass; depth pyramid | - | [K: ATLAS] |
| G-buffer (about 2,100 commands) | mesh shaders MS_VS_* with pixel shaders PS_Deferred*; peds: PS_DeferredPedTexturedNC 6695d7f5 with MS_VS_PedTransformPreSkinD f841ad74 | - | [K: ATLAS, L/dataflow 22] |
| Tessellated geometry | MST_DS_TerrainTransform (terrain), MST_DS_CascadeShadows_PNTriTexture | - | [K names: ATLAS coverage] [I: role] |
| Visibility-buffer side paths | PS_VfxVBuffer*, CS_RaytraceVBuffer, GatherAlphaVBuffer*, PS_VoxelizeVisiblity; 64-bit image atomic umax (1,695 sites in the title) | - | [K: ATLAS coverage, RTG, FACTS 06:55] |
| Dynamic geometry collection | CS_CollectTriangles[_Meshlets], CS_Emit_Dynamic_Model* (6), CS_EmitCounts_Dynamic_Edge | 64 | [K: COV refusals] [I: they feed the dynamic BVH or decals] |

**Resources** **[K: ATLAS "Key resources", shot1 ids]**: main depth+stencil (9 writers, 2,768 readers); six G-buffer
targets (albedo f27, four f28, one f34 "body mask"); the depth test is reversed-Z **[I: SkyMain adds sky "where depth == 0"]**.

**Console semantics to reproduce**: X5 (the culler is a single-wave algorithm), X6, X7, X8, X12, X13 (culling breaks
with a plain multiply), X14; rectangle lists (4th corner = v1+v3-v2); vertex data fetched through buffer tables whose
records carry the format. **[K: FACTS 05:45 and 05:10 (title-side facts measured on the Leonida line)]**

**CGBJ today**: all 8,765 mesh and 14,247 vertex/pixel programs translate; 2,651 of 2,682 compute. Draws about
4,340-4,830 a frame on Series S. Drops 250-434 a frame, nearly all "a stage of the RT builder, which is off".
**[K: COV, CG cg1, vg6_history cgcap11/recp1]**

**Known gaps**

| Gap | Evidence | Risk | Tag |
|---|---|---|---|
| 71 mesh programs emit more than 32 KiB of output (ped Fire/Decals/Transmission, skin spatter, MS_VS_Transform*); NVIDIA accepts them today | COV; 2 were bound in old-base runs | fails on a strict driver or a driver update | [K] |
| 48 programs pack elements with different interpolation modes into one row (foliage Fire, VfxVBuffer AlphaClip, TransformUnlit, Imposter, Octa SLOD) | COV | a flat value interpolates or the reverse; distant LOD, VFX | [K] |
| 3 programs: out-of-bound coordinate (PS_DeferredTextured_AlphaClip and variants) | COV | low | [K] |
| CS_Tiling_Generate_Opaque falls back to the wave-wide form on cgbase (paired form absent) | L/dataflow 24 | tile lists feed all tiled lighting | [K form] [U: correct?] |
| 8dd8d739 CS_GenerateShaderBinOffsets was "local waves, APPROXIMATE (any mask)" on the old base | ATLAS | feeds RaytracingResolve args | [K old base] [U cgbase] |
| CollectTriangles x2, Emit_Dynamic_Model x6, EmitCounts refused at wave 32 | COV | not seen in a scene yet | [K] |
| 195 geometry-shader containers do not translate ("an address in an SGPR that is no root parameter") | COV | never seen in a run | [K] [I: unused] |
| Outdoor flicker suspected: one bad indirect record uses up its list's budget | FND "What is next" 4 | outdoor only | [I] |

**Unknowns**: whether the tail threads really stop under THREAD_DIMENSIONS; whether any cgbase culling output
differs from the console's for the same input (no interp-vs-card verdict on cgbase yet); outdoor "indirect prepare
failed" (48-96/frame on the old base, never re-measured).

## 5. Stage 3: materials and descriptors

**What the title does**
- Bindless: shaders load descriptors from tables by a pointer in user registers, often by a computed index;
  non-uniform picks use a "waterfall" loop over the first lane. **[K: ARC "Shaders"]**
- Some programs choose a descriptor by control flow (terrain, puddles, mirrors, PS_TexturedLit_8). **[K: ATLAS coverage]**
- Constant buffers may be zero bytes long, and views may be 16-bit typed (faces, mouths). **[K: CGP A4, BJ 16:50]**
- Render-target formats outside PC habits: R9G9B9E5 as a target, B5G5R5A1 target+UAV, B4G4R4A4 target. **[K: CGP A2, WG]**

**CGBJ today**
- `resource.rs` traces every descriptor to its root parameter; 2,596,542 loads tracked across the title.
  187 of 437,642 used-resource entries are "not traced" (115 SRV via table, 33 CBV via table, 22 immediate
  samplers, 17 CBV via constants). **[K: COV summary lines]**
- All 40 "descriptor chosen by control flow" programs of the old base translate on cgbase. **[K: ATLAS cgbase note]**
- R9G9B9E5 targets stand in as 16-bit float RGBA; zero-byte CBVs stay zero; typed 16-bit integer loads restricted to
  `d16` views after a regression. **[K: CGP A2, A4; BJ 16:50]**
- Table view-kind lookup by a stride table (SLOT_TABLE_STRIDES = 252); view-heap cap for NVIDIA. **[K: BJ, CG lineage]**

**Known gaps**

| Gap | Evidence | Tag |
|---|---|---|
| "Purple notes": paper on the cell wall is saturated violet. The colour depends on the left-out RT resolve/activate passes: purple when skipped, near black when they run without a BVH | L/port 4 (pixel 820,330 across 4 runs) | [K observation] [I cause: a buffer those passes write is read stale] |
| 5 programs "descriptor read only as data" (CS_TraceShadowRays_*): the TLAS address comes out of a heap descriptor picked by index | COV; fork PR #156 has the fix (SLOT_ADDRESSES) | [K] |
| The 187 untraced used-resource entries: which programs, and do they bind something wrong or nothing | COV | [U] |
| PORT_DESCRIPTORS and DirectStorage re-send (stage 1) are descriptor/texture freshness gaps | CGP A15, A16 | [K] |
| FSPX pipelines (X15): if the title does NOT fall back, whole passes are missing with no trace in the drop census | CGP A19 | [U] |

**Unknowns**: whether any pass writes descriptors on the GPU; the bake pipeline's exact inputs; whether the
R9G9B9E5 stand-in changes any consumer that reads the target as R32_UINT (the old engine saw such aliases:
`alias_of R32_UINT->R9G9B9E5 light copies`, FACTS 21:27).

## 6. Stage 4: shadows

**Passes** **[K: ATLAS]**

| Pass | Programs | Notes |
|---|---|---|
| Cascade shadow maps (about 2,050-2,100 commands, the largest group) | CascadeShadows mesh draws | 14.6 ms of 62.5 in the old-base shot |
| Tiled cascade resolve | CS_ShadowRenderTiledCascades* (922e1d0e, be6ce5d8, ab5455fc; PPPC variants 20b78ee1, ce79e9eb, fa0bd10a; AlphaCBPPPC) | wave64; TiledLighting reads their shadow textures |
| Shadow masks | CS_GenerateShadowMasks_Checkerboard 5cf00dc3 (wave32, full screen); _HairOnly 0a5ecfee (wave64); *_SampleHairScreenSpace (2) | feeds TraceShadowRays, then TiledLighting |
| Ray-traced shadows | CS_TraceShadowRays_{Full,Half,Quarter,Eighth,FullAdaptive}, RTShadowTrace*, RTDistantShadowTrace (a1b20bc4 and 3 more), LaserLightShadowRaytracing | sun and lamp shadows are ray traced [K: FRT] |
| Hair shadows | ShadowRenderTiledMiscHair* | - |

**Console semantics**: X5 (tile-wide wave results), X12 (quad neighbour reads), X2 (traces walk structures by address).

**CGBJ today**: tiled cascades run in the exact "without skips, scalars followed" form with group barriers
**[K old base: ATLAS; I for cgbase]**; CS_ShadowRenderTiledCascadesAlphaCBPPPC is APPROXIMATE on cgbase
**[K: L/dataflow 24]**; 23 compute programs of shaders_v1 are approximate on cgbase (2 with the paired-first
port) **[K: L/lab 12, 15]**.

**Known gaps**
- An APPROXIMATE form gives each host half-wave its own result where the console gave one per 64-lane wave: "a
  tile-wide result becomes two half-tile ones". **[K: code emit/mod.rs comment]** Which shadow tiles this changes on
  screen: **[U]**.
- `_SampleHairScreenSpace` shadow-mask variants (888af37a, 2889c213) are refused; not seen in a scene. **[K: COV]**
- With the builder off every shadow ray misses, so ray-traced shadow terms are absent. **[K: FRT]** How the title
  blends cascade and ray-traced terms, and what "all rays miss" leaves in the mask: **[U]**.

## 7. Stage 5: lighting, GI, ray tracing, volumetrics

**Lighting buffer and its writers** (2560x1440 f10; shot1 id 0x25455e1b920, 76 writing passes, 9 readers)
**[K: ATLAS]**: TiledLighting with TL_PS_PBR_MATERIAL_* (#4715, #4717; indirect args from CS_MaterialTiles #4569),
box/spot/point light volumes, emissives, ApplyCombinedDeferred, SkyMain 348e1e8c, SSS (stage 6), forward draws.

**Chains**

| Chain | Members in order | Tag |
|---|---|---|
| Light clustering | CS_ClusterLightsWorldSpace d3e5b737 -> RaytracingResolve, screen probes, TiledLighting | [K: ATLAS approx table] |
| Screen probes | ActivateRays 39f0e9ae (16-px tile records) -> ray binning cb6adcc6 (57,600 groups) -> TraceRays f22a76fc -> Inject 6bb493a3 -> RadianceSpatialFilter 8cb27ccf -> TemporalResolve 34fb51b8 -> FinalGather -> TiledLighting | [K: L/dataflow 26, NL, ATLAS] |
| "Primary" probe allocation | CS_Primary_RegisterAllocationRequests 14264103 (wave64, 8x8x40) -> schedule -> CS_Primary_ShadeCopy -> probe atlas | [K: ATLAS findings] |
| Irradiance cache | e07a678d RegisterAllocationRequests (wave-aggregated atomic append, 26 requests) -> a sort NOT in any capture (candidate 4fb41636) -> 5ff1c28e (classify by staleness counters, +3 a frame, threshold 64) -> 00e6aef2 (args) -> Schedule 29cb081b -> 3ead96ab (args) -> ShadowTrace f607780a, ShadeCopy 655606bd, e127e346 (args) -> Shade a53a7977, IntegrateSH 0a5d4f90; atlas 1280x2560 R16F | [K: ATLAS "Known chains", L/dataflow, L/light] |
| Light mixer | CS_LightMixer_SampleIrradianceCache b957ea3d -> LightMixOutputCS ab619d0b -> TiledLighting STANDARD | [K: L/dataflow 26] |
| RT resolve | CS_RaytracingResolve* (about 1,000 variants; 7 passes, 645 commands a frame), DeferredGather_*, PPR_Raytrace | [K: code make.rs comment, L/dataflow 26, RTG] |
| AO | CS_DepthProcessingHBO 2f03a2df (160x90 groups), bent cones, denoise (55 passes) | [K: ATLAS] |
| Volumetrics | CS_TransmissionVolumetrics{_Tiled, _Tiled_LocalLights, Submerged, _VolumePortalsOnly}, Transmittance, phase function; CS_AlphTransmissionPrefilterMip 2da4beb3 | [K: COV, ATLAS, BJ 21:30] |

**Ray tracing as the title does it** **[K: FRT, RTG]**
- No ray-tracing API. Traversal is compute code: per-thread stack, raw 40-bit loads, and one hardware instruction,
  `image_bvh[64]_intersect_ray` (716 sites in 64 programs).
- Static structures ship packed ("dehydrated") and are unpacked in place once streamed (about 3,000 in the opening).
- 52 builder programs (XboxBvhBuilder.dll) build and refit dynamic structures and the top level every frame.
- The title's CPU reads builder output (compacted sizes) and acts on it (X9).
- Node format, header layout and instance layout are in FRT "The structures" and RTG "BVH format assumptions".

**What the consumers expect without rays**: indirect light, bounce, reflections and lamp/sun shadows are ray
traced; "anything the sun does not hit directly is black" without them. **[K: FRT]** TemporalResolve then leaves
sky light outdoors, nothing indoors, and stale probe memory in tile blocks. **[K: FRT "Without rays"]**

**CGBJ today**
- Builder off by default; with it on, rooms get indirect light on AMD for about +40 ms of card time. **[K: FRT]**
- `left_out` (pipeline/make.rs:59): CS_RaytracingResolve* and CS_ScreenProbes_ActivateRays* are not run while the
  builder is off (591-631 indirect executions dropped a frame). **[K: code, L/port 2-3]**
- VICTORY_AMBIENT is a brightness stand-in after TemporalResolve; our runs keep it off. **[K: CG]**
- By-address memory stays on the card; only small buffers named as UAVs come back. **[K: code memory.rs]**

**Known gaps**

| Gap | Evidence | Tag |
|---|---|---|
| Indoor GI is about zero without the stand-in (g_window 10.5 against 3.6 with ambient 0.8) | L/look C2 | [K] |
| Running the left-out passes without a BVH: +14 ms, the room is no brighter, purple notes turn black | L/port 3-4 (cgrt1) | [K] |
| Leaving them out leaves their outputs unwritten: at least one consumer reads stale memory (purple) | L/port 4, L/dataflow 26 | [K observation] [I mechanism] |
| TransmissionVolumetrics_Tiled 5dc3b259 and _Tiled_LocalLights 6f225b64 refused and dropped in our scenes; 3 more variants refused, unseen | COV, ATLAS | [K] |
| Builder on: dynamic structures overlap (8 of 65 good; 48 of 275) because sizes land late (X9); waiting for them cost 20 ms and did not mend it | FRT "Known gaps" | [K, AMD] |
| Builder on, NVIDIA: never run on cgbase by us. On the old base: 742 ms to 8.9 s a frame and a title crash class (#16) | RA, RTG | [K old base] [U cgbase] |
| Captures with the builder hang the card in a replay | FRT | [K] |
| Box-test semantics: the lineage followed Mesa (an empty child box is a hit at -inf); our old-base fix made it match RDNA2 as measured. Whether cgbase's `bvh.rs` has the fork's later fix (PR #464) or neither | RTG item 4 | [U] |
| Cache Shade a53a7977 and IntegrateSH 0a5d4f90 were APPROXIMATE on the old base; they run 0 groups in the first frames | ATLAS | [K old base] [U cgbase] |
| Not public and assumed: rounding of the node test, order of two boxes at equal distance, a ray exactly through an edge | FRT | [U] |

**Unknowns**: what the trace programs walk when only static structures exist (is the top level always built by the
builder?); whether RaytracingResolve also writes the miss/sky fallback its consumers need; whether the irradiance
cache ever reaches its relight threshold in a long run (counters were 9-30 against 64 at frames 1450-51); the
uncaptured sort between e07a678d and 5ff1c28e.

## 8. Stage 6: hair, skin, special materials

| Material | Passes | Console semantics at risk | CGBJ state / gap | Tag |
|---|---|---|---|---|
| Hair | CS InterpolateStrands (26 variants), InterpolateStrandStyle 269b802f, GenerateHairVB/IB, HairTile*, VisHair; PS_HairStrandGBuffer 0ce88770; TiledHairBlur; HairCopy (writes the HDR composite); 395-436 commands | strand buffers are GPU-written then drawn (X1 ordering); hair shadow masks are wave64 | all hair compute translates in the SAME form as the old base; picture "lumpy, intermittent"; lead is the raster side | [K: ATLAS, L/lab 13, L/look C3] |
| Skin (SSS) | PS_SSSResolve e070816c; CS_TileClassificationNeighborhoodBoundary (#4921, writes args) -> CS_IndirectApplyDiffusionInScattering 731a3917 (indirect over SSS tiles, writes the lighting buffer); CS_GatherDiffusion ce2378e5 | tile lists (X5), indirect args (X7) | GatherDiffusion was APPROXIMATE on the old base; Lucia's tile stripes are gone on cgbase in the window view, cell view not yet seen | [K: ATLAS, L/look] |
| Ped cut-outs | PS_PedTexturedCutOutTint_Zero (10 programs) | POPS: reads the collision word s18, spins until the overlapped wave exits, then read-modify-writes images | translate on cgbase; whether overlapping pixels are ordered (ROV) or race | [K: ATLAS POPS note, COV] [U: mapping] |
| Faces, mouths | blendshape/StickyLips compute over 16-bit buffers | 16-bit typed loads keep all bits | `d16` typed integer lowering on NVIDIA (BJ 16:50) | [K] |
| Eyes, transmission | ptfx_PS_Transmission (dual-source blend), transmissive eye/alpha shaders, AlphTransmissionPrefilterMip | prefilter must run or the transmission buffer is zero (black squares) | fixed in CGBJ (resource.rs guards) | [K: BJ 21:30] |
| Decals | CS_ProjDecalResolve c4183d3c / e4a9f58e -> GenerateMaterialMasks; decal trails (6 programs) and liquid trails (2) | wave64 | resolve was APPROXIMATE on the old base; the 8 trail programs are refused on cgbase (unseen) | [K: ATLAS, COV] |
| Water | ocean height/displacement compute; PS_PuddleDetect; ShallowWaterSim | CPU physics samples GPU-written textures (X9) | read-back on by default; puddle/water programs translate on cgbase | [K: FND, COV] |
| Fire, foliage LOD | *Fire variants, Octa SLOD, Imposter | mixed interpolation rows (X14) | validator failures, accepted by NVIDIA | [K: COV] |

## 9. Stage 7: transparency and forward

- 13 passes, 33 commands after opaque lighting (#4858-4870): glass and forward-lit surfaces
  (PS_TexturedLit_8, _ReflectionMap, MirrorReflection variants). **[K: ATLAS]**
- Particles: 33-47 passes, 136+ commands; `ptfx_CS_lightAtlas_Sprite` and `_Trail` are the two kernels CGBJ pins to
  the wave-wide form. **[K: ATLAS, code emit/mod.rs 540-552]**
- Integer-target blending and dual-source blending occur. **[K: L/drops 2, BJ 21:30]**
- Gap: glass shows a camera-dependent sky image over posters and a clock (old base). **[K: L/look 3b]** Reading:
  reflection rays miss everything with the builder off and return sky. **[I]** Not re-checked on cgbase. **[U]**

## 10. Stage 8: post and present

Order at the end of the frame **[K: ATLAS "End of the frame"]**:

| Step | Program | Output |
|---|---|---|
| Temporal AA | CS_TAA2_Resolve (#4958) | 2560x1440 |
| Hair copy | HairCopy | HDR composite |
| Exposure | chain e622b718 -> 510d1234 -> fc377576, luminance bilateral grid | 1x1 exposure |
| Bloom | c5310733 / 5460ce5f, 320x180 down to 40x22 | chain |
| Tonemap | PS_CompositeNMB 6318f669 with two 33x33x33 LUTs (1ac8fbab, fd5fcf78) | 2560x1440 f24 |
| Blur pyramid | BlurFilter analysis/synthesis (#5026-5036) | blurred background behind UI |
| Upscale | PS_TAA2_SpatialUpscale (#5037) | 3840x2160 |
| UI | Scaleform F*/V* Cxform programs (#5039); Bink video decoded on the CPU into mapped planes | 3840x2160 |
| Present | default_ps_tex composite (#5040), PresentX | - |

- Series S composes two planes; CGBJ fixed a black screen by reading the retail plane record at a 72-byte stride.
  **[K: CG lineage 1ad6e67]**
- Gaps (old base, not re-checked on cgbase): exposure stays blown out about 40 s after a white cut at low fps;
  a grey veil on the first frames after a skipped load. **[K: L/look 6, ATLAS findings]** Both are **[I]** temporal
  history effects of low frame rate rather than translation faults.
- Unknowns: output colour space and HDR handling; whether temporal passes are correct across our late-landing
  frames (history buffers are GPU-only, so **[I]** yes).

## 11. Gap register (ranked by correctness risk; details in the stage sections)

| Rank | Stage | Gap | Why it ranks here |
|---|---|---|---|
| 1 | 5 | GI/RT chain is cut: builder off, resolves left out, consumers read stale or empty buffers | It decides indoor light, reflections, lamp shadows, and at least one visible colour fault. It is also the only stage with a known late-readback hazard (X9) |
| 2 | 1 | Memory coherence has no offline oracle on cgbase: aliases, remaps, upcopies over card-written words, DefragHeap dropped | Faults here look like any other stage's fault and vary run to run |
| 3 | 2, 4, 5 | Wave64 on a 32-lane host: 26 refused, about 23 approximate, 2 wave-wide fallbacks; none has an interp-vs-card verdict on cgbase | Tile lists, shadow tiles and allocation lists feed all tiled lighting |
| 4 | 3 | Descriptor freshness and FSPX fallback unproven; 187 untraced entries | Silent: no drop is logged |
| 5 | 2, 6 | DXIL the validator rejects (71 + 48 + 3) and POPS mapping | Works by NVIDIA's leniency; one driver update from dropped peds |
| 6 | 1 | VRAM over budget on Series X | Speed first, then late and missing textures |

## 12. Unknowns register (each needs an owner and a tier of the ladder)

1. Title queues: how many, and what runs on a compute queue (X11).
2. DefragHeap: inputs, outputs, consumers.
3. FSPX refusals: does the title fall back on cgbase (probe exists).
4. Static-only ray tracing: which builder entry points make the top level; what traces walk with the builder off.
5. cgbase's box-test semantics against the RDNA2 measurements.
6. POPS mapping on cgbase.
7. The 187 untraced used-resource entries.
8. Aliases and remaps on cgbase; live upcopy conflicts.
9. Series S profile: sizes, pass differences, plane compose.
10. An outdoor frame: no atlas, no recording, no drop census on cgbase.
11. THREAD_DIMENSIONS tail threads.
12. The sort pass between e07a678d and 5ff1c28e, and the unnamed program 0e247e3b (1.57 ms, in no corpus).

## Update 2026-11-27 (lead): what the play log and the goldens showed
- RT with no BVH: every ray misses. CS_GenerateShaderBinOffsets gives the CS_RaytracingResolve* family (228 programs)
  ZERO groups, so leaving them out equals the console's no-hit path (lab, gs_window bridge after-state). The dark /
  violet interiors are the title's miss shading (CS_RayMiss, ScreenProbe_RayMiss, DummyResolve). With the builder on
  (cg-rt, rt1) the resolves run and the window still's luma gap to the real video falls from ~30 to 16.3.
- Grading/present chain (gs2_cell): HDR scene -> grading 312:16 (PS 6318f669: ten 33^3 LUTs via static s1
  MIN_MAG_LINEAR_MIP_POINT, curves, 1x1 constants) -> 10-bit #41952 -> blue-noise dither 325:13 -> 8-bit present
  planes #25/#16 (R8G8B8A8). The replay renders it correctly; live runs can LATCH into a posterized grading output
  from the cutscene->window cut (see STATUS open issue 2).
- Two pixel programs (55e52a40/a885ba5d, gs2_cell 231:156/162) sample a 26-cube BC7 array as 156 2D slices
  (image_sample_lz dim 5); the host bound a cube-array view there (fix: cg-cubearray).
- Present: on Series S cgbase composes two planes into an R8G8B8A8 swap chain; no precision is lost beyond the
  title's own 8-bit dither.
