# HARVEST (lead triage 2026-11-28 late; CPU only, read-only). Fixes cgbase/play-rt3 lacks, correctness first.
Base checked: local/cgbase c83208a2 (B1), play-rt3 76f245a6, cg-b2/cg-u28/cg-viewpad (#1041). "Has?" = git grep of the
PR's own identifier on local/cgbase (NO = absent). The user's play profile is Series S, 720p render -> 1080p DLSS (rt3on2 log).
Rejected items (cg-deser #3586, dgcf #66/#80 trio, 776b73e6, fused MAD, E5, ambient/gamma hacks) are not re-proposed.

## Ranked: what the player sees
| # | Item (source) | Has? | Size | Fixes / evidence | Risk |
|---|---|---|---|---|---|
| 1 | Static samplers made in one kept order (fxceless #1461 + 9e907466; foxhound 9f8838b pipeline/samplers.rs 287 L; trustno1 #1131 composer sampler; VIctory #3674 is the same idea) | NO: no samplers.rs; compose.rs makes its own static-sampler root signature at the first two-plane present; pipelines load from ID3D12PipelineLibrary; ext/cgbj_cache is shared by every build/config | ~300 L, 3-4 files | fxceless issue #1459: on NVIDIA the picture depends on which launches filled the library: "shadows and hair wrong in the prologue cell, the wall beside lit in blocks", 20/20 runs wrong. Matches V-blackwall / V-glow. **FELL THROUGH** (never in any backlog) | med; OWN TEST |
| 2 | Indirect >65,535 groups on NVIDIA (trustno1 #1273, which supersedes #1005) | NO: indirect.rs:279 `widest(amd)`, NVIDIA clamped | +32/-10, 1 file | GI tile lists (2dc364df/940c2635, 8x4 tiles): 1440p loses its lowest 1,905 tiles; a 4K scene runs at most 131,070 of 259,200 tiles (streaks, blocks on faces). Not hit at 720p today, but **a hard prerequisite of batch 3 (1440p) and Series X** | low |
| 3 | A dispatch waits for its compute pipeline (dgcf 2a1965f2 PIPELINE_COMPUTE_WAIT) + f308ac60 (no frame waits >1 s for one pipeline) + 744c09ba/5e7faabe (a panicked or dead worker ends its entry, so no wait forever) | NO | 23+20+34+177 L; conflicts on rt3 (hand port) | In the prison corridor a first-time compute took 4.4 s, its one dispatch was dropped and old windows stayed blended over the picture for minutes. Ours: usersave_rt1 "dropped 1 without a host pipeline (7 being made)". Matters on a cold cache and in new scenes | low |
| 4 | Slot-eviction deadlock (trustno1 #1557) | NO: texture_slot_evict takes made.lock(index) like the freeze path (skornuta 0007 covers only the other self-wait) | +39/-12, 3 files | A freeze, then the watchdog kill, whenever eviction runs while a slot is made. **Needed before VICTORY_SLOT_EVICT=1 (the night VRAM test)** | low |
| 5 | Depth-plane twins published inside the list (trustno1 #1541) | NO: twins_to_depth only at list close | +95/-112, 3 files | A later draw in the same list depth-tests or reads stale depth; the lighting draw's depth classes. Candidate for black/wrong lighting patches | med; OWN TEST (depth twin tests) |
| 6 | Depth-plane SRV ring laps (trustno1 #1111) | NO: PLANE_VIEWS=256 ring, host.rs:1434 | +112/-87 | A depth array of >256 layers per list samples the wrong layer (shadow cascades / class masks) | med |
| 7 | Views start at the first mip that has memory (VIctory #3647 PARTIAL_MIP_CLAMP, opt-in) | NO | +224 | Streamed textures "sample black up close, right further away": a black-spot mechanism | med; OWN A/B |
| 8 | LDS loop atomics need no meeting + LDS out-of-bounds reads 0 (foxhound 9f8838b lower.rs, LDS_LOOP_ATOMICS / LDS_BOUNDS) | NO | ~140 L translator | CS_SortRayTiles (clouds): 8x4 squares of clear sky after cuts; host-wave meeting race in the paired form we now default to | med; T1+T3 |
| 9 | Sampler LOD bounds as RDNA2 (VIctory #3715) | NO: static sampler keeps inverted ranges; MIP_NONE clamps to min_lod | +133/-9 | Wrong mip (blurry or sharp) on inverted LOD ranges and on no-mip runtime samplers | low; translator key |
| 10 | Translator small fixes: #3716 unnormalized gradients (VIctory), #1516 tbuffer missing channels read 0 (check: our fill not found), #1421 SCC on s_add_i32 (trustno1), #1285 / VIctory #3008 CBV byte/short loads (cgbase lists ubyte as 8-bit: check the CBV path) | NO / check | 70-470 L each | Wrong mips, wrong 4th channel, refusals, wrong small constants | low-med; T1 |
| 11 | LOD crossfade sample mask, slot 142 / 0x470 (trustno1 #1407) | NO: list.rs:2401 ignores 0x470 | +424, 10 files | Both LOD levels draw every pixel during fades | med; OWN TEST |
| 12 | Placed 3D texture UAVs mirrored, aliases kept (dgcf e11479ae, applies clean); sparse mips refreshed before tile mapping (dgcf 6ad1eff1) | NO | +366 / +100 | 3-D volumes (froxels/volumetrics) and streamed sparse mips | med; OWN TEST |
| 13 | Stability, small: #1591 relay_wait with nothing left to land (same endless loop at host.rs:3645; check the caller's fallback first); #1124 HELD_FRAME_MS (off); #1121 STACKS_AT_KILL (diag); VIctory #3150/#3173 (empty DSV clears, non-UAV clears); #882 ResourceDesc1 64-byte stride (latent: the title passes 1 description) | NO | 3-70 L each | Hangs, watchdog kills, debug-layer errors | low |

## Speed / VRAM (after correctness)
- trustno1 #1062 (arena writes told to the journal): cg-arenas has bring_up + ask_once, no owner_wrote. GetWriteWatch was 27% of the submit thread with the builder on (7-11 ms/f). Part of the builder's +19 ms/f. +144/-7. With cg-arenas.
- trustno1 #1014 (read-only GPU pages clipped from UAV writes, +16% claimed): +701, 9 files. Own A/B.
- skornuta remaining: 0003 GPU detile (PRIORITIES 6), 0009-0012 bindless eviction (VRAM).

## Checked, not to take (has it / N/A)
#1571 tree culling: N/A (55679a05 translates and binds on rt3). #1504/#1575 wave64: N/A (0 "no wave32 lowering" in the last 5 logs).
#2885/#2464 structured raw: has the equivalent (descriptor/host.rs raw_window). #3540 raw 16 B: has it (host.rs:1340 own-bytes copy).
#2573 water copy-back: has texback.rs VICTORY_TEXTURE_BACK. #3102/#3118: N/A (U20). #2312: #1273 covers indirect; a direct Dispatch >65,535 is unverified (low).
#2729/#3646 rectangles: need the rectangle completion (V-gather chain). #1440 BVH_MISS: N/A with the builder on. #1459 presenter: N/A (no Presentation struct).
fxceless #1518: NVIDIA Linux 595 compiler only; we have 621.24. VIctory #2404 XG tiling: contradicts our comment on console behaviour, skip.
kelvaroq: UMA (U25) only. advantyx: stand-ins and perf only.

## Merge batches (one gate set each)
- **H1 host, low risk** (T4 + 1 smoke + 1 RT smoke + the existing card_runs_wide_indirect_dispatches test on the 4080): #1273, #1557, dgcf 2a1965f2 + f308ac60 + 744c09ba, #882, #3150, #3173, #1124/#1121 (off). Do before the night VRAM test (#1557) and before batch 3 (#1273).
- **H2 sampler order, alone**: (1). Zero-code pre-test first: one run with an empty pipeline library vs the shared filled one, same build and save (user-save cell view). If the wall or hair differs, port fxceless #1461 + #1131. OWN TEST.
- **H3 translator** (T1 + T3 diffs reviewed + card tests): #3715, #3716, #1516, #1421, #1285/#3008, foxhound LDS (8). One cold cache after.
- **H4 depth + streaming, each its own A/B**: #1541, #1111, #3647 (opt-in), dgcf e11479ae, 6ad1eff1, #1407.
- Later, with RT: #1062; then #1014.

## H5 candidates (11-29 09:00, from VIctory-NVIDIA overnight + ICONIC)
- trustno1 9e61270f (#1579) FG "upscaled 3D scene opens the movie gate" -> sent to the FG lane (likely our FG 1.00 bug).
- trustno1 532127a7 s_min/s_max set SCC; 17949795 constant table starts after instructions; c4cc5453 + 42aa872a quad reads in divergent flow (4c164220 was reverted); 3b864508 two-term address lowering; 9bba2a20 wave64 wave-wide fallback. Translator correctness: one batch, card tests + T3.
- trustno1 c380bc46/437aa655 "WHAT LIMITS FPS" box (tooling idea for our speed lane).
- neverresetbr/ICONIC-GDK-NVIDIA (new 11-29 01:27, VIctory-NVIDIA + 3 changes, squashed so no per-change diffs): missing-shader wait capped 500 -> 80 ms (no multi-second freezes), faster memory copies / less lock contention, bigger memory budget on 16 GB cards. Its preset runs the Series X profile with DLSS Performance (1080p -> 1440p): look at how the X profile gets the upscaler there (our X run had no FFX context, DLSS idle).
- Left from H4: VIctory #3647, trustno1 #1407.
## Open PRs worth a look (11-29 10:00)
- RT: VIctory #3806 (guard BVH node loads, split box/triangle by node type), #3822 (divergent aggregated atomic per host half, wave64: our hit-counter class), #3818 (tests: sparse BVH reads); VIctory-NVIDIA #2049 (RT reserve settle-decay, sparse copy_stale fast path).
- VRAM: VIctory-NVIDIA #2022 (texture queue: card sweep rule first over the line = our refill problem), #2038 (reclaim idle TEXTURES pool heaps over budget), #2015 (reclaim idle ahead buffers under pressure).
- Picture: VIctory-NVIDIA #2043 (keep coverage exports with early depth: hair/alpha-coverage grain candidate), #2059 (v_cndmask masks with partial_active on 32-lane hosts), #2042 (VICTORY_ALIAS_TARGETS opt-in: check ours).
- 1440p: VIctory-NVIDIA #2060, #2045 (dark blocks at native 1440p). Pacing: #1988 (present on its own queue).
- Knobs: VIctory #3817 (title LOD / cull / shadow switches: speed at a picture cost).
## oberon-gg/miranda (checked 11-29 17:40; VIctory-NVIDIA + foxhound base, Series X 1440p DLSS, NO RT: "slow and broken picture on this base")
- VICTORY_KEEP_CARD_WRITES: fix for speckled skin on hands/forearms -> candidate for our speckle/blotch symptoms (RT lane: read first).
- fix(texture): a partly mapped texture is read again the frame after a write; fix(play): temporary render targets not aliased by default -> same area as our aliased-RT-memory finding.
- Speed switches: VICTORY_TEXSPK_PASS_MS=8, VICTORY_PASSES_HOT=1, VICTORY_HELPER_PRIORITY=1 (cutscene worst second 74.8 -> 63.8 ms), and bigger worker pools on 16+ thread CPUs (THIN 12 / UNDER 8 / LAND 6-8) -> cpu lane (we have 28 threads).
- Tooling: a frame recorder/replayer that keeps only touched 1 MiB blocks (11.7 GB capture, 490 MiB kept) -> idea for our capsules.
- Same FG VRAM hold-back (a fifth) as the one we found costly.
## PastiiJay/klbf-lab (checked 11-29 18:30; 414 stars, ~121 contributors, already on our SLOW watch list)
- A product layer more than an engine fork: launcher with save manager, start straight from a chosen save (skips menus), F10 settings in game, F11 restart, report-a-bug zip, NVIDIA/AMD/Intel upscalers (DLSS/FSR/XeSS), Linux/Proton setup. Main dev card is an RX 9070 XT; no RT ("rooms too dark ... without ray tracing").
- Ideas for us: (1) F10 in-game settings = our T-livetoggle lane; (2) "shaders kept from one version to the next" (pipeline cache carried across builds: fewer cold-cache runs for our A/Bs); (3) a shared fps measurement method + 5-min hands-off bench from one spot with locked input (docs/klbf/MEASUREMENT.md, tools/fps-session.py, BENCH-BM-V1) -> compare with our judge; (4) Memory Light: give idle memory back to Windows sooner (out-of-memory, not fps).
## Upstream check 11-30 08:00 (since 11-29 21:00)
- XMem / address space: VIctory-NVIDIA #3767 (title reservations placed where our own walk finds room: same class as our XMEM_RT_LOW fix), #3760 (guard/alias VirtualProtect out of the GUARDS mutex + batching: our address-space lock contention), #3779 (write-watch refusals hiding new allocations), #3756/#3762 (write-watch epochs / refresh fusing). -> xmem lane / next batch.
- Resolution / Series X: VIctory-NVIDIA main 22:50 "native size: monitors <1440 lines or taller than 16:9 get 2560x1440 (start crash fix)", #3774 (Series X startup with explicit 1080p output), #3755 (bars instead of stretch in other-proportion windows). -> res lane.
- Correctness: #3759 (read VCCZ after scalar writes to VCC: translator), #3776 (alias copy layouts remade when the source texture changed), #3780 (waiting 1D/3D/cube slots show a gray stand-in, not black), VIctory #3870 (capped heap keeps 2^18 dynamic slots), #3871 (indirect mesh grids whole), #3865 (deserialized graphics pipelines). -> upstream batch.
- CPU: VIctory #3487/#3484/#3396 (submission heap steps, bindless fast-skip, pipeline-creation overhead). Preload fix (VIctory-NVIDIA main 22:50, #3156).
- Releases: VIctory-NVIDIA v2026.11.29.04/.05 (hotfixes). miranda/ICONIC unchanged since yesterday; klbf-lab small updates.
## foxhound (readmet3xt-lab, 402 stars) since 11-28, checked 11-30 08:45
- Correctness: GPU particle emitters translate (widened) instead of being dropped (11-30 06:50); water: no dark blocks on 32-lane cards, light programs' tiles all lit (11-30 00:10); small UAV textures get host copies with their views (terrain page table; 11-30 00:10, near our by-address texture finding); NVIDIA exact host forms for max/min/med3 + legacy product (VICTORY_HOST_FLOAT, 11-30 06:50); aliasing barrier only for block-cut textures (11-29 18:25).
- Speed/CPU: card compare/rehash batched in one dispatch (VICTORY_CARD_BATCH, on), write watch asked beside the first steps (ASK_FIRST), prepare the next submission while one is sent (SUBMIT_SPLIT, off).
- VRAM: textures without card room go into free space of card blocks before PC memory; tightest-hole texture pool.
- FG: FSR 3 frame generation (AMD) + letterbox rect; tearing-mode presents for FG.
## Whiplash-NVIDIA (ext/whiplash_src, partial copy: top-level src only; base trustno1 VIctory-NVIDIA ~11-27/28 + CGBJ pieces; no red flags: containment = 2 firewall block rules for its exe)
- RT builder: VICTORY_PRIORITY_READBACK (host.rs:13206, on): GetBVHCompactedSize read-backs on a fast copy queue ahead of relay; we also lack trustno1 801070ae BVH_SIZE_ANSWER (#718). -> builder/xlate lane, H5.
- VRAM: residency.rs (4-tier manager; unmaps top mips of sparse textures before evicting; tiles.rs SPARSE_ALL_2D), sparse_buf.rs VICTORY_SPARSE_WINDOWS. -> Series X / VRAM fit.
- gpu_owned.rs VICTORY_GPU_RESIDENT (GPU-written pieces stay in VRAM, CPU touch pulls back via NOACCESS trap; high risk, big CPU win). -> UMA plan.
- nanmeter.rs VICTORY_NAN_METER/NAN_ORIGIN: per-pipeline/per-instruction NaN/Inf counters -> diagnostic for the rainbow face's source.
- gpu_ro.rs (extends trustno1 shadow.rs GPU_READONLY list), written.rs no-store rule, depth.rs pipeline-worker stack guard.
- dakisback2/VIctory-Nvidia-Linux: opt-in hardware DXR ray tracing path (VICTORY_HW_RT), found via the Whiplash review 11-30. Not on our watch list yet: read for the RT speed stream (native DXR instead of emulated walkers).
- CAUTION (user 11-30 09:20): people report the Whiplash port crashes ~2 min in and has memory issues. Treat its ideas as unproven: port only with our own gates, smokes and >=2 user-save runs past 2 min; memory-related ideas (residency.rs, GPU_RESIDENT, SPARSE_WINDOWS) are higher risk.
## Upstream check 11-30 14:00 (since 07:00)
- Correctness: VNV #3931 (shared bindless buffer refreshes placed in submission order: same area as play-rt9's face-colour regression via small UAV host copies), VNV #3918 (textures keep the room FG holds: no gray flicker in cutscenes), VIctory #3877 (4444 render target gets a BGRA8 stand-in), #3845 (mapping pages a range already shows changes nothing = our MAP_FAST skip).
- CPU/memory: VIctory #3879 (write tracking guards sparse pages in 4 KiB blocks, VICTORY_WATCH_ADAPTIVE), #3878 (parallel copy-back compares), VNV #3943 (lock-free warm path in memory::ready), #3939 (placed-copy narrow barriers); mandy "next" branch findings: texture queue kept by due frame (-1.2 ms), indexed heap spans (-1.6 ms), BC7/BCn table-driven post-processing.
- Tooling: VNV #3920 (rolling 1% low FPS in the stats panel), #3932 (replay restored-resource hashes). foxhound v0.8.2 (launcher defaults: DLSS Balanced, steady 30 fps tier by card memory).
## foxhound v0.8.2 release (11-30 08:00) notes vs us
- NEW for us: VICTORY_HOST_FLOAT ("heavy lighting runs much faster on NVIDIA": max/min/med3 + legacy 0*x multiply as native ops) -> speed pick (translator; after the face bug); ocean height map read back for the CPU on both consoles' layouts (PR #71, DoubleGhosty via kibagami-nc) -> correctness (boat/water physics) pick; change checks one pass per resource (VNV 330d1c27); PR #80 CPU (SUBMIT_SPLIT, ASK_FIRST, one-go guard of refreshed memory).
- Already ours via H5: water dark blocks, terrain page table host copies; particles already translate here.
- Series X on 12-16 GB cards: foxhound recommends Series X 1440p (4K output on a 4K monitor, DLSS Performance) for 16 GB, tested only on 12 GB -> they fit X into 12 GB somehow: res lane should read how (texture loading Auto/room).
- Their known problems: black patches on some ground/walls (cause unknown), phone screens dark in bright scenes, 8 GB cards short of memory, no RT.
## vktory6/VKtory (cloned to ext/vktory6_VKtory 11-30; created 11-29, 138 stars, GPL-3.0; VIctory fork) -> LATER item (Vulkan / memory study), not now
- Linux + Wine/Proton + AMD RDNA4 (RADV) only: a direct Vulkan backend ("vkback", recorded on the Unix side of Wine as a unixlib) instead of D3D12. Shaders: console ISA -> DXIL (VIctory translator) -> SPIR-V via dxil-spirv.
- umem: "title memory IS GPU memory at the console's addresses, no per-frame copies" (greenfield/umem, uses VK_EXT_external_memory_host / buffer device address; identity_probe/sparse_probe tests). This is the structural fix for our biggest limit (faked unified memory) - but built on Linux/AMD; study how much carries to Windows/NVIDIA (external_memory_host + BDA exist on NVIDIA Vulkan too).
- Runs the title's own RT at the console's wave sizes (wave64 native on AMD). Claims: cell 22-23 fps steady (GPU ~35 ms, renderer CPU ~33 ms), boat 23.1 fps; their D3D12 start point ran 62-68 ms. Shaders not yet translated make the draw WAIT (overlay) instead of being dropped; shader store across runs. Known: streaming spikes, headlights cast no light, world parts turn black after 30+ min. PHILOSOPHY.md: "a crash beats a good-looking wrong run".
## Upstream check 11-30 18:00 (since 14:00)
- VNV main merged 494 commits (15:27). To H6: #3896/#3871 particle light atlas as local waves + lane-mask joins (indoor 4-8 -> 26-31 fps, interior stall), #3874 shadow rays without structures occluded, #3844 constant-trip loops, #3894 dword low-bit drop (vs our b1fa9e192), #3818 whole-range copy memo, #3840 deferred flips pinned. LATER: #3706 hardware RT merged (DXR 1.1 BLAS for XboxBvhBuilder, RayQuery; BLAS budget; no UNIFIED copy-back under HW RT due to DXR flicker). Judge separately: c71899d9 play-defaults bench set, 1a4c66ca SEND_BAR off (auto cost 7-8 % on 16 GB).
- foxhound: nothing new since v0.8.2 (13:32); open PRs #107 (FG VRAM hold-back on 12 GB), #108, #109, #93, #89.
## H6 verdicts (11-30 evening; bundle local/h6 on play-rt10 9a94ffc3; lanes/h6.md)
- TAKEN VNV #3896 (38c1d10a) as VICTORY_WAVE_PAIRED_SKIP=lightAtlas (default): play-rt10 ran ptfx_CS_lightAtlas_Sprite/_Trail "paired lanes" (= VNV's folded; VICTORY_WAVE_WHY); now local waves (form of 11-26). fea67e03.
- TAKEN VNV #3871 (b8f365ad/f1e2a0cd) for our paired form (VICTORY_PAIRED_JOINS, on): changes no other program of the 2,720 gate corpus. fea67e03.
- TAKEN VNV #3844 constant-trip loops (VICTORY_LOOP_TRIPS, on): 3 pixel programs change (a467d848 PS_IntegrateEnvBRDF, 8992ac65, f9b6e272). 45a9662c.
- TAKEN VNV #3894 dword low-bit drop (VICTORY_VMEM_ALIGN4, on): our b1fa9e192 was the retired SPIR-V path; CGBJ base had no drop (only sub-dword). Touches ~2,140 of 2,720 translations (one AND per raw dword access). 90ada11d.
- TAKEN VNV #3840 deferred flips pinned to the uploaded record (no switch). ae54a617.
- TAKEN foxhound #71 ocean height map SW_64KB_R_X read-back: every recent run logs "a texture copied back could not be tiled e=Unsupported". cc35c17f.
- TAKEN foxhound 03ab739 VICTORY_HOST_FLOAT (NVIDIA host forms of max/min/med3/legacy mul; =0 off). 643abb3f.
- NOT TAKEN: VNV #3874 shadow rays (only with BVH_MISS/NO_HIT, builder off; play runs the builder). VNV #3818 range memo
  (shadow.rs refresh / write-watch: CPU lane's files). VNV #3931, #3918, VIctory #3877: not merged on main, no local refs.
  miranda ce4b45d KEEP_CARD_WRITES: skips an upload on ANY card write in another list = what play-rt10's full-coverage
  CARD_WRITES_KEPT rule forbids; play-rt10's rule is the stricter one, nothing missing. b1fa9e192 comparison: N/A (above).
- H6 GATES/RUNS (local/h6 643abb3f): T1 PASS, T4 PASS, T3 CHANGED = gs2_water end-cut noise (same shaders replay inside
  the baseline A/A). Game h6ut2 39.0 ms/f (play-rt10 p10db1 38.2), rainbow 0, faces/shirt = play-rt10, ocean read-back
  warning gone. Open: office brighter (1.06 vs .73-.88 of console, n=1, HOST_FLOAT suspect); first start compiles minutes
  (align4+HOST_FLOAT give ~2,300 programs new DXIL; ~10-13 s each uncached on the NVIDIA driver at the loading frame).
## Upstream check 11-30 23:55 (since 18:00)
- Memory-model experiment inputs (VNV open PRs): #4173 shaders mark the pages they write, compare reads only those (VICTORY_VIEW_MARKS); #2776 windows of title memory in place over the page pool, soft writes; #4206 scoped invalidation on title writes (ports #3109); #3401 placement by card capability (RO_BAR/RO_TILES); #3626 one land_card per copy.
- Tooling: #4202 card time by kind + top pipelines + card memory by holder in release builds (VICTORY_PROFILE) -> worth porting for both experiments.
- Correctness: #4201 47 folded compute programs run in their exact unfolded form (VICTORY_WAVE_FOLDED_SKIP); #4179 padded depth for thin-tiled 3D mip chains; #4126 CopyTextureRegion subresource indices for partial copies.
- HW RT: nothing new beyond #3706. foxhound: nothing since v0.8.2.
## Upstream check 12-01 08:30 (VNV v2026.11.30.03 + open PRs since 05:00)
- Release .03 = mostly UI/docs (anti-aliased F1 menu, slim F3 panel, README of every setting). Merged of note: #4320 LDS wave32 read-after-read coalescing (translator), SSE4a replacement off by default, #2585 late console fault.
- Memory/CPU (our boat lock contention + refresh cost): #3943 lock-free warm fast path + off-lock sweep + batched land; #4393 release swept pool blocks outside allocator locks; #4143 no global remap lock during alias validation; #4294 refresh skips the stale-page walk for untouched ranges; #4340 shader-written copies resend only what changed.
- Faces band-aid lead: #4736 descriptor/resource fixes incl. a "make_again race" (remade copies) and slot-pinned dead RT refcount -> may explain PRELUDE_UPLOADS=again.
- Tooling: #3703 one line naming what each >100 ms frame waited for; #3702 pipeline library saved early on cold runs (our warm-run problem).
- Other: #4718 texture slots keep the shown texture until the new one uploads; #3690 FG depth/motion copied at upscaling (grain with minimap); #4727 RT-on stability defaults.
