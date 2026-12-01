# Frame atlas (G2): how one prologue frame renders

Owner: dataflow. Status 2026-11-26 02:50: MAIN FRAME = shotp-1375 (ext/atlas/shotp-1375), the first coherent shot:
one frame, 420 pictures, window view at the title-card time (no veil in it, see Findings). shot1-1435 is kept as the
older, multi-frame skeleton. Next frames: shotc (cell view, per-draw pictures of the HDR lighting buffer), shota (cell
view, every render target). Every defect hunt starts here, and every finding is written back (into this file and
harness/atlas_names.json).

## How it is made
- `python harness/atlas_build.py <shot folder> --name <frame>` (~10 s) writes `ext/atlas/<frame>/`: `atlas.json`,
  `index.html` (passes in card order), `pass/<k>.html` (commands, programs, reads with the pass whose write each one
  sees, writes, pictures), `res/<id>.html` (format, size, role, lifetime, writers, readers, aliases), and `summary.txt`.
  These contain game imagery and stay local.
- Order is the card clock (stamps). A pass is a run of consecutive commands writing the same set of resources, and a
  phase is a run of passes in one group. Reads and writes come from the shot's table lists, filtered by the static index
  (`victory dataflow`). An entry a program never reads, or a UAV it never writes, is dropped.
- Names: `atlas_names.json` (program prefix to role) plus heuristics from outputs (MRT, HDR f10, depth, 3840 UI).
- Region lineage inside the atlas: `harness/shot_trace.py <shot> --rect ...`. Who writes an address statically:
  `victory dataflow who-writes/frame/graph/gaps` (TOOLS.md).

## Caveats (read before trusting a row)
1. shot1 pictures come from frames 1435/1547/1653, read back in parts. Pictures of different textures can show
   different camera framings (look). Compare regions only within one texture, or across textures after an eye check.
2. Snap `n` numbers are recording order, not card order. The atlas and shot_trace use card order.
3. The card timeline spans 497 ms in five bursts (CPU waits at 7 fps). See "Frame structure"; the first two bursts may
   be the previous frame's tail or a second view (open).
4. Writes by raw address (root views and by-address programs) are shown as "writes by address / unresolved" unless
   the shot names the root view. Exact ranges need a capsule (cap3e).
5. Buffers read but never written in the shot are inputs from an earlier frame, a CPU write or an upload. cpuwatch will
   split them.

## Frame structure (shotp-1375, coherent: 9,867 commands, 5,050 passes, 9,922 resources)
Every program is named by its own container string (for example `PS_SSSResolve_44ece319_Wrapped`), and
`atlas_roles.py` gives each a role (1,624 high and 876 medium confidence; the rest from static facts or by hand).
| card time | commands | what runs (by role) |
|---|---|---|
| 0-19 ms | 3,686 | skinning and facial animation (1,618), compute (558), depth prepass (501), hair strands (395), water (240), simulation (158) |
| 36-46 ms | 1,882 | G-buffer (1,691) into six 2560x1440 targets + depth |
| 89-150 ms | 2,739 | shadows (2,051), late G-buffer (238), prepass (165), culling (120), particles (69) |
| 187-325 ms | 1,543 | ray tracing (649), irradiance cache (20), lighting, SkyMain, glass/forward (#4858-4870), SSS, TAA2, post, tonemap, UI, present |
- One frame renders ONE view: a single G-buffer and shadow pass. shot1's doubled structure was work from neighbouring
  frames mixed into a multi-frame shot. Settled.
- End of the frame (shotp): CS_TAA2_Resolve (#4958), then hair copy, luminance bilateral grid, PS_CompositeNMB tonemap
  (#5024, 2560x1440 f24), a Gaussian blur pyramid of the result (#5026-5036, BlurFilter analysis/synthesis, the
  blurred background behind UI), PS_TAA2_SpatialUpscale to 3840x2160 (#5037), Scaleform UI (#5039: F*/V* Cxform
  programs, colour transform multiply+add), and the present composite (#5040, default_ps_tex).
- Indirect: of 5,128 indirect commands, 5,122 have their argument writer in the frame.

## Pass groups (all of shot1; full list in ext/atlas/shot1-1435/summary.txt)
| group | passes / commands | notes |
|---|---|---|
| shadows | 1,906 / 2,139 | CascadeShadows and others, S5 |
| G-buffer / opaque geometry | 1,563 / 2,108 | six 2560x1440 targets (f27 albedo, f28 x4, f34) + depth 0x25455e1ae90 |
| depth prepass / linear depth | 1,234 / 1,235 | LinearDepth*, PositionOnly, AlphaPrepass |
| facial / skinning / animation | 49 / 2,119 | PedStandardSkinning, blendshapes, StickyLips, small matrix ops |
| ray tracing | 11 / 654 | RaytracingResolve, ray bins and misses (the builder is off: 851 dropped stages) |
| compute into buffers / textures | 483 / 726 | names matched no rule; static facts only |
| hair | 7 / 406 | strands, TiledHairBlur, HairCopy (writes the HDR composite 0x255ebb071b0) |
| culling / GPU-driven setup | 163 / 249 | BatchCull (meshlets, props), tiling, depth pyramid, visibility |
| particles / vfx, water, simulation | 47 / 640 | ptfx, ocean and puddles, wind, cloth |
| lighting | 28 / 233 | TiledLighting, spot/point/box volumes, emissives (writes 0x25455e1b920) |
| post / image | 110 / 227 | TAA2, bloom chain, blur, velocity/depth resolve, LUTs, exposure |
| GI | 108 / 110 | irradiance cache (20, named), screen probes / bent cones / denoise (55), probes (33) |
| transparency / glass / forward | 13 / 33 | after the opaque lighting (#5740..#5752): where to look for the glass on the clock/poster |
| fog / volumetrics, sky | 24 / 25 | SkyMain 348e1e8c (adds sky where depth == 0), Transmittance, phase function |
| subsurface scattering (skin) | 3 / 3 | PS_SSSResolve (e070816c), CS_IndirectApplyDiffusionInScattering (731a3917) |
| UI / 2D, tonemap | 65 / 89 | Scaleform-style F*/V* programs, Bink video; PS_CompositeNMB 6318f669 = tonemap |

## GPU cost (shotp-1375; `python harness/atlas_cost.py <shot>`, ext/atlas/shotp-1375/cost.json)
Card time per command = its stamp to the next stamp in the same list (waits inside a list count). Commands total
62.5 ms, against a median of 34-43 ms "on the GPU" per frame in normal frames of the same runs, so shot timing
inflates by about 1.5x: use the ranking, not the absolute numbers. The 89-150 ms "shadow burst" holds only 14.6 ms
of command time; the rest of the span is gaps between submissions, not GPU work.
| role | ms | commands |
|---|---|---|
| shadows | 14.6 | 2,098 (cascade mesh draws, GenerateShadowMasks, tiled cascades) |
| G-buffer | 9.4 | 2,075 |
| GI screen probes / denoise | 8.6 | 54 (ScreenProbes ray binning 3.5 ms, RegisterAllocationRequests 2.6 ms) |
| culling / GPU setup | 5.2 | 233 |
| compute into textures | 4.2 | 71 (DepthProcessingHBO 2.3 ms) |
| ray tracing, irradiance cache, post, prepass, skinning | 2.4-1.7 each | |
| layer work (ours) | SYNC 329, CHECK 196, PRELUDE 133, SNAP 51 | inflated by the shot's read-backs, but the largest items |
Out of line for their size (translation form from `VICTORY_HOST_WAVE=32 VICTORY_WAVE_WHY=1 victory translate`):
| program | ms | dispatch | console wave | our form |
|---|---|---|---|---|
| 14264103 CS_Primary_RegisterAllocationRequests | 2.63 | 8x8x40 | 64 | "without skips" retry |
| 2f03a2df CS_DepthProcessingHBO | 2.30 | 160x90 | 64 | plain |
| 0e247e3b (not in shaders_v1, unnamed) | 1.57 | 20x12 | ? | ? |
| 0a5ecfee CS_GenerateShadowMasks_HairOnly | 1.09 | 320x180 | 64 | local waves, APPROXIMATE (any mask) |
| 9ef9a9d8 CS_ResetTiles | 1.08 | 10x6x64 | 64 | plain (a reset at 1 ms: wait or bloat) |
| 922e1d0e/be6ce5d8/ab5455fc CS_ShadowRenderTiledCascades* | 1.22 | 1 each | 64 | "without skips, scalars followed" (group barriers) |
| 8dd8d739 CS_GenerateShaderBinOffsets | 0.35 | 6 | 64 | local waves, APPROXIMATE (any mask) |
Big but expected: cb6adcc6 ScreenProbes ray binning (3.53 ms, 57,600 groups, native wave32) and 5cf00dc3
GenerateShadowMasks_Checkerboard (3.25 ms, full screen, wave32).

## APPROXIMATE translations on paths into the lighting buffer (shotp)
The lighting buffer in shotp is 0x269694f72f0 (2560x1440 f10). Its writers are TiledLighting with TL_PS_PBR_MATERIAL_*
(#4715/4717, indirect args from CS_MaterialTiles #4569), SkyMain, ApplyCombinedDeferred, SSS
CS_IndirectApplyDiffusionInScattering (#4950, args from CS_TileClassificationNeighborhoodBoundary #4921), and forward
draws. Of 184 console-wave64 compute programs upstream of it (atlas edges plus indirect generators), 11 translate only
in a "local waves (APPROXIMATE)" form:
| program | hops | into |
|---|---|---|
| 20b78ee1, ce79e9eb, fa0bd10a CS_ShadowRenderTiledCascades*PPPC | 1 | TiledLighting reads their shadow textures |
| 0a5ecfee CS_GenerateShadowMasks_HairOnly | 2 | TraceShadowRays, then TiledLighting |
| ce2378e5 CS_GatherDiffusion | 2 | SSS diffusion (#4950) |
| c4183d3c, e4a9f58e CS_ProjDecalResolve (Vectorized/Scalarized) | 2 | GenerateMaterialMasks, then the lighting buffer |
| d3e5b737 CS_ClusterLightsWorldSpace | 4 | RaytracingResolve, screen probes, TiledLighting |
| 8dd8d739 CS_GenerateShaderBinOffsets | 4 | RaytracingResolve indirect args only; not the TiledLighting/SSS args or tile lists |
| a53a7977, 0a5d4f90 irradiance cache Shade, IntegrateSH | 4-6 | screen probes / LightMixer (they run 0 groups) |
Edges other than indirect args are whole-buffer overlaps ("may"), so a path is an upper bound.

## Coverage gaps (whole title, 25,889 containers; harness/test_out/full_corpus_list.txt, per program)
In our runs (14 of the 274 failing programs were ever loaded; all 13 that a run used were created and bound, because
NVIDIA takes DXIL the validator rejects): no draw is dropped in the prologue.
| gap | programs | in runs | visual risk |
|---|---|---|---|
| emit "hardware SGPR input" | 10 PS_PedTexturedCutOutTint_Zero (ped cut-out tint) | no | HIGH once peds with cut-outs appear: no pipeline, draws missing. f4438b3 zeroes stray SGPRs for compute only |
| emit "descriptor chosen by control flow" | 40: MST_DS_TerrainTransform + PS_TexturedDeferred_e4f169e0 (terrain), PS_TexturedDeferred/MirrorReflection_b939d3e0 (16), PS_TexturedLit_8 (8), _ReflectionMap (7), PS_PuddleDetect (6), cascade shadows PNTri | no | HIGH outdoors (terrain, wet ground), none in the prologue |
| validator: signature row order | 72: ped G-buffer (PS_DeferredPedTexturedNC, PedDecal, PreSkin), mirror peds, foliage, water | 10 | none: rows sorted by column; fixed in local/sigorder 3a2cf8f (all 72 validate, tests pass) |
| validator: mixed interpolation in a packed row | ~70: foliage Fire, VfxVBuffer AlphaClip, TransformUnlit, Imposter, Octa SLOD Fire | 2 (MS_VS_OctaSLOD[Wind]Fire) | LOW-MED: one row gets one mode, so a flat value interpolates or vice versa (distant LOD, VFX) |
| validator: mesh output > 32 KiB | 71: ped Fire/Decals/Transmission, skin spatter, MS_VS_Transform* | 2 (MS_VS_TransformD bound at frame 1357) | none on NVIDIA (accepted); would fail on a strict driver |
| emit, other | 5 CS_TraceShadowRays_* (builder off), 2 CS_TransmissionVolumetrics*, 1 PS_VoxelizeVisiblity | no | none today |
| validator: out-of-bound coord | PS_DeferredTextured_AlphaClip, mirror variant, PS_VfxVBuffer_AlphaClip | no | LOW |

The ped SGPR refusal is POPS (primitive-ordered pixel shading), not a stray register. These programs read s18, the
hardware's POPS collision word (bit 31 overlap, [9:0] and [25:16] wave ids), and then set HW_REG_POPS_PACKER. They
spin on `s_sleep` until `src_pops_exiting_wave_id` passes the overlapped wave, then do `image_load ... glc` read-modify-writes.
The same entry also reads s17, and s126/s127 (exec) at entry. I checked 4 of the 10 programs.
Disassembly: test_out/bb3f113d13bd2788_PedTexturedCutOutTint.dis.txt.
Host mapping: s18 = 0 ("no overlap") skips the wait. Ordering then needs the critical section's UAVs declared as ROVs,
otherwise overlapping pixels race.

On cgbase (CGBJ, laptop 2026-11-26; test_out/full_corpus_cgbase[_w32].txt). As on NVIDIA, VICTORY_HOST_WAVE=32:
- Translate: 14,247/14,247 vertex+pixel, 8,765/8,765 mesh, 2,651/2,682 compute. Validate: 14,220, 8,673 and 2,651.
- CGBJ translates all 53 non-compute emit refusals above, including the POPS ped and the terrain/puddle programs.
  It has NO signature-part mismatches, so sigorder isn't needed.
- It still has 48 mixed-interpolation fails, 71 mesh outputs over 32 KiB and 3 out-of-bound-coord fails.
- It REFUSES 26 wave64 compute programs ("no wave32 lowering"; list in test_out/cgbase_wave32_refusals.tsv). 3 of them
  run in our scenes, and cg3's log shows them dropped:
  - CS_DefragHeap_ComputeRelocations 02384a60 (GPU heap defrag, dropped 1.0/frame). HIGH: what the title moves is
    never relocated.
  - CS_TransmissionVolumetrics_Tiled 5dc3b259 and _Tiled_LocalLights 6f225b64 (volumetric light).
- The other 23 aren't seen yet: proj-decal trails, liquid trails, Emit_Dynamic_Model*, CollectTriangles, hair
  screen-space shadow masks, and 3 TransmissionVolumetrics variants.
- None is on the bet-1/GI list: every screen-probe and FinalGather program translates on cgbase.

M5 item (outdoors): before outdoor scenes are scored, the 40 "descriptor chosen by control flow" refusals must
translate. They are terrain (MST_DS_TerrainTransform_bf04fd13/e4f169e0 with PS_TexturedDeferred_e4f169e0), wet ground
(PS_PuddleDetect, 6), PS_TexturedDeferred/MirrorReflection_b939d3e0 (16), forward-lit PS_TexturedLit_8 and
_ReflectionMap (15), and cascade shadows of tessellated geometry (MST_DS_CascadeShadows_PNTriTexture). Until then
their draws are missing: no pipeline exists. The hashes are in test_out/full_corpus_fails.tsv.

## Key resources (shot1 ids, 2560x1440 unless noted; host ids change per run)
| id | format | role | writers / readers (passes) |
|---|---|---|---|
| 0x25455e1ae90 | f19 depth+stencil | main depth | 9 / 2,768 |
| 0x255df6fc5a0 | f27 | G-buffer albedo | 1,569 / 43 |
| 0x25455e1b920 | f10 | HDR scene lighting | 76 / 9 |

## Known chains
- Irradiance cache (cap3d, exact): e07a678d (appends 26 requests, u62[11]), uncaptured sort to t373, 5ff1c28e
  (classifies into lists 12/14/15/17/19 by staleness counters), 00e6aef2 (Schedule args = u62[12], u62[17]),
  Schedule 29cb081b, 3ead96ab (args for ShadowTrace, ShadeCopy, e127e346), e127e346 (args for Shade and IntegrateSH).
  Lists 12/17 are empty while counters are below 64 (+3 per frame), so Schedule, Shade and IntegrateSH run 0 groups.
- Tonemap 6318f669 reads: exposure 1x1 (chain e622b718 to 510d1234 to fc377576), bloom chain (c5310733/5460ce5f,
  320x180 down to 40x22), LUTs 33x33x33 (1ac8fbab, fd5fcf78), HDR composite 0x255ebb071b0.

## Findings written back
- Lucia stripes (look #1): the bands are already in 0x25455e1b920 before 348e1e8c (CS_SkyMain) in card order. The
  suspects are the lighting draws before that point: box-volume lights (sga_dr), TiledLighting with PS_SSSResolve
  (subsurface scattering, which only characters get, and in screen tiles), spot/point lights and emissives. A
  character-only, tile-shaped fault points at the SSS path first: PS_SSSResolve (e070816c) and
  CS_IndirectApplyDiffusionInScattering (731a3917, indirect over SSS tiles; it writes 0x255df6f5580 and the lighting
  buffer). Per-draw pictures are coming in shotc. The depth twin is ruled out (it serves UAV views only).
- Refused compute pipelines: FSPX deserialize only; the title falls back, so no pass is missing.
- Grey veil (look #3): not in shotp. That run's saved frames show no grey frame near 1375, and the final picture has
  normal contrast (std 67). In shot1's run the veil frame (1407) directly follows a black loading frame (1399): it's
  the first frame after the loading screen, and a shot has to be timed on that transition, not on a frame count.
  Candidates once caught: the Scaleform Cxform add term (#5039), or the blur pyramid (#5026-5036) faded over the scene.
- Dark cell (A1) and block garbage (shotp): CS_FinalGather's diffuse GI is ~0 over the whole interior, and the probe
  atlas from CS_Primary_ShadeCopy is nearly empty. The screen-probe "Primary" chain allocates/schedules like the cache;
  14264103 RegisterAllocationRequests is its only non-plain wave64 member. The bottom-edge blocks first appear in
  CS_FinalGather (wave32), with outdoor texture sampled at the wrong place; its G-buffer/depth inputs are clean there.

## Next
1. shotc (cell view, one frame, per-draw pictures of 0x25455e1b920): rebuild the atlas as the main frame, name the
   S1..S5 bursts and both G-buffer passes, and find the lighting draw that makes the stripes.
2. cap3e: exact buffer ranges for by-address writes, and the uncaptured passes (`victory dataflow gaps`).
3. cpuwatch: split "input never written" buffers into CPU-written and earlier-frame.
4. look: reference comparisons per pass picture, to find the first divergence from the console.
