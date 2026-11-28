# BACKLOG (G2 triage, drops lane, 26 Nov; offline only)

Base: local/main 124e323 (= train/5 + REFRESH_WHOLE off + intro overlay). "Applies" = `git cherry-pick -n` on main (worktree check).
Items already in main by content are not listed (paired chain, integer blend, FSPX 0x218, scripted, MEMORY_SCAN, texture queue, quad reads).

## Merge list for train/6 (CLEAR WIN)
Order W1..W5 cherry-picks together onto 124e323 without conflict (checked).
| # | Item | Evidence | Applies | Next test |
|---|------|----------|---------|-----------|
| W1 | 1a79a66 THREAD_LIMIT: DispatchX flag 0x20 counts threads, entry EXEC limited (default on, =0 off) | Console semantics; lab: offline bit-exact vs wave_interp on caa78b8c's last pass; 35/48 captured BLASes reach all leaves with it; labthr1/labexec ran in game with no new fault | clean | train/6 confirmation run (no crash, drops/frame and ms/f unchanged with builder off) |
| W2 | 82d1500 paired: v_permlane16/x16 allowed | Pick never leaves its 32-lane half, so the per-half read is exact; paired is the last form, so this only turns refusals into translations; shader tests 230/230 | clean | none beyond the train run |
| W3 | e8bd6ff diagnostics: VICTORY_DEBUG_NULL_VIEWS checkerboard (fxceless PR #687 part) + texture room refusal log | Diagnostics feature only; ran in drops-nullv1/drops-queue1 without effect on frames | clean | none |
| W4 | 1c7c29f v_fma_mixlo/mixhi over an f16 first half keeps zero | Translator correctness, unit-tested on local/glitch | clean | none |
| W5 | 683151c guard tests tell the guards before they unmap (fixed 9/150 suite failures) | Tests only | clean | `cargo test` in the train |

## CLEAR NO (drop)
| Item | Evidence |
|------|----------|
| 16ac9ee VICTORY_AMBIENT constant indirect light | User: no brightness hacks |
| 653656c/c9eb632 VICTORY_ALIAS_SYNC | t9a1: 174.6 vs 152.5 ms/f, GPU 49.4 vs 38.9, worse score |
| 3255f5e VICTORY_MAP_ORDER, MAP_STALE_SKIP | Parked for good (labss1, labmo1 dead) |
| b83f7c0 VICTORY_TEXTURE_SHORT_HOLD (#1078) | t8f1: 169.9 vs 152.5 ms/f, no gain |
| 4c7286e VICTORY_CLAMP_BATCH | xdb: device lost (tdr=45) |
| VICTORY_WAVE_PAIRED_FIRST (lab-rt 60a99b4) | Paired loses 28918b71's box bounds in game |
| 12dd17b WAVE_WIDE_ONLY, 21dbdf7 WAVE_DEEP_SKIPS_NOT | Diagnostic switches; gC no gain; the glitch they chased is the bottom strip (dropped by user) |
| 0968034 v_cvt_f32_f64, 90372f9 row permutations, d44e498 depth bounds | Covered by upstream in main (v_cvt_f32_f64, v_permlane16/x16 lowering, depth_bounds present) |
| local/desc e297fa4/25d9e53/423f13a | Upstream's unused_descriptor_kind covers it (T5_MERGE #7) |
| READ_PREDICT, ECHO_SETTLE, COPY_COMPARE, LEGACY_MUL, CARD_* perf switches of old main | T5_MERGE: no measured win or covered upstream |

- cgbase VICTORY_RESIDENCY_PRIORITY=1 (07febff) and VICTORY_VRAM_TARGET=90 (ab356a7): resB no effect, resC +7 ms and card use UP (placed textures: letting a copy go keeps its heap). Drop both; the VRAM lever must free heaps (lanes/resident.md 26 Nov 13:40).

## MAYBE (backlog, with next test)
| Item | Evidence | Next test |
|------|----------|-----------|
| build_uma (resident memory, one copy per page, windows) | Simulation 85.1 -> 7.0 ms, RT-off 152 -> 60-75 ms est.; collides with watch.rs | Staged, by-address path first (REVIEW_ARCH A); offline capsule replay before any run |
| dxr_replace (native DXR) | Paper only, 3-6 engineer-months, traversal < 10 ms today | Shelf until the builder is right |
| VICTORY_ASYNC_SUBMIT (Belobug a59f3e5 default on) | Their 200-238 -> 150-186 ms/f; ours is upstream's submit thread, never run (t8af parked) | One A/B run on main |
| Mem coherence fixes ce84a28, 6777c13+3746f56, bcc84f3, f9836f2, ef9fb2e, b796af6+7902389, a4509db/55d8cd9 | MEM_BUGS #1-#8 confirmed by reading and tests; 6777c13 alone cost 1.3 s/frame (fixed by 3746f56); all conflict with main (upstream rewrote shadow/watch) | Re-check each bug on main's code first (some may be gone), then port with the tests, one batch, one run |
| 0241a02 card room keeps only requested copies | Upstream now reserves limit - made - refused, CARD_ROOM_FOR_BUFFERS on by default, 1024 MB limit; t51 shows 60 room refusals (cell) | Port as "requested only" if an outdoor run shows refusals |
| 1f97a19 drop census ("prepare failed: <reason>") | Named every non-builder drop; conflicts with main's draw.rs | Re-port by hand (small) when an outdoor run needs reasons |
| 0fbadf8 descriptor read as data of 8 dwords = measured image | Candidate fix for PS_PuddleDetect/ShallowWaterSim drops (~8/f where water shows); conflicts | Re-port, check offline on the 3 hashes, outdoor run |
| a8722f3 clamp C1 (<= 65,535 groups) / C2 (no root-view reads past buffers), 0fc0aa8 | Safety fixes from vdraw; conflicts with main's indirect.rs | Check whether main can exceed 65,535 groups (indirect mesh max 1,073 seen), port if yes |
| b84ee2b, 8aba688, 9b5ba8f staging/alias waits (glitch lane) | Race fixes for texture staging under LATE_WAIT/RELAY; conflict | Check main's staging path for the same reuse; G1 capture first |
| 5164e22 hash guarded textures while new/changing | Glitch lane fix for textures changed behind guards; clean apply; cost unmeasured | One run with the stale-texture counter |
| 228e1a7 + b6c2593 offline probe tests (refused wave64, forced paired) | Tooling; conflict in wave64_tests.rs when stacked on W1-W5 | Hand-merge with G1 tooling |
| 4fbf900 paired form tried without early-outs/skips | Clean apply; no program known to need it | Probe the corpus: does any refusal turn into a translation |
| local/consist, local/capture, local/alias-consist, local/lab-rt tooling (capsules, CONSIST, BVH snaps, lab_replay, rdna2_bvh) | G1 tooling, not features | G1 owners (vrt, lab) merge as tooling |
| infra-717 overlay F3, slow-compile names, bench.ps1 | Upstream PR #717 (open) | Take when upstream merges |
| local/port 0x1c8 FSPX dump/logs (4c001c4, 7f5fc4f) | Diagnostics for graphics slot 0x1c8 (not implemented) | Port lane decides |
| Hair blob on cgbase (lab, parked) | All hair/strand compute programs translate in the same form as ours; next lead is the raster side, PS_HairStrandGBuffer 0ce887704e52e51d, or the hair chain in a capsule ALSO | MAYBE: test with a capsule |
| CollectTriangles x2 (6832a9da, 6b82bc7d) and BuildProjDecalTrail x2 (1d434307, 3b02415f) on cg-paired | Paired form: LDS full (32 KiB + 4-byte scratch) / waterfall loop not paired; none run in our scenes | Only if a scene uses them |
| Mesh output pruning at pipeline creation (lab, backlog 11-26) | 71 mesh programs 1-7 scalars over D3D12's 32 KiB (65-71 vertex scalars x 128 lanes); drop outputs the paired PS does not read; + VS-side row split for 13 PS with mixed attribute rows | Leniency floor 84 (PASS_LEDGER L9); NVIDIA accepts; cross-stage risk for little gain now |
| Paired form: descriptor waterfalls (s_andn2_wrexec 'lane mask from a carry') + VIctory #2816 mask-pair port (lab, backlog 11-26) | Would make decal resolves e4a9f58e/c4183d3c and BuildProjDecalTrail x2 paired | cgcap3d: decals match the captured after EXACTLY in their approximate form; revisit if a later capture shows them diverging |
| Ocean CS_MinMax_Int / CS_MinMax_Float T2 (lab, after lighting) | wave64 cross-lane reductions read back by the title (texback); gs_water capsule has them | low priority |
- lab (parked 11-26 by scope cut): interp-vs-card leftovers. FrameStatistics, visibility atomics, SH float noise, cgcap1t 22/60 (~0.3%), cgcap1t 54, cgcap3f 122/1734 369cbe90, 499/1434 d3e5b737 (ClusterLights). Re-open one only if it shows a real translation bug. cgcap3f CB-copy loss reported to vrt.
- lab (11-27): wave_interp V# SWIZZLE_ENABLE (19 sweep dispatches) and ADD_TID_ENABLE (12): need the RDNA2 ISA swizzled-addressing text (Mesa sid.h / ISA PDF not reachable from here); don't guess the element size. Park until a source is at hand.
