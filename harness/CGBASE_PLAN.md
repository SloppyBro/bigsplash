# CGBASE PLAN: our fixes and tooling onto CGBJ, tested with our toolkit (lead, 2026-11-26 09:55)

Base: local/cgbase = CGBJ (codec-d/cool_fox f4b48ad + port's keepers). Lineage: VIctory, then avatarmanz VIctory-7900XTX
(0a43566, 25 Nov 16:14), then codec_d's RTX 5090 / 32 GB work (two-plane compose, fallback heaps, TablePlan, residency
guard, 256 MiB DirectStorage, WaitOnAddress fences, NVIDIA wave32 lowering for two pinned kernels and ACCC driver loops;
it REFUSES programs still at wave 64).
Measured here: cg1 (Series S profile, ambient 0.8) steady 52.3 ms, g_window 3.6, no tile stripes or bottom blocks;
defects: a PURPLE tint (the wall notes), hair a bit lumpy (the user: "not that bad"), lighting partly from the ambient fill.
Fairness runs pending: cg2 (no ambient), cg3 (Series X, no ambient), q2s (our old base on Series S), cgaa (A/A), cgsoak (20 min).

## Phase 0: make the base trustworthy (today, first)
| # | Item | Owner | Done when |
|---|---|---|---|
| 0.1 | Fairness: cg2, cg3, q2s, cgaa, cgsoak judged | look + port | steady/draws/scene scores on the same profile; noise from cgaa; soak with no crash |
| 0.2 | Play build to cgbase (old play kept as local/play-fx) | port | 0.1 clean; the user can play it |
| 0.3 | Laptop gate on cgbase, FIXED (hash the emitted DXIL, forward switches, record the host wave, control test) | laptop | a control switch shows its changes; fast + full baselines saved |
| 0.4 | Scorecard baseline = cg3 or cg2 | look | `scorecard.py --set-base` |

## Phase 1: our toolkit onto cgbase (in parallel; each off by default and gated)
| # | Tool | Owner | Note |
|---|---|---|---|
| 1.1 | Watchdog switch + VICTORY_TITLE_POKE (DONE on cgbase, with the #17 fix) | port | the title's hang watchdog off for capture/shot runs |
| 1.2 | NOT PORTED: cgbj has a frame RECORDER + offline replay (VICTORY_RECORD, `victory replay`, --timing detailed, --pixel x,y tracing, --skip-shader/--retranslate; ext/cgbj/docs/replay.md). Use it; port writes an adapter for look/dataflow tools | port |
| 1.3 | Capsule capture + wave_interp: port ONLY what the cgbj recorder lacks (the console-semantics interpreter vs card, declared-write verdicts, narrow scope), ideally on top of its capture format | vrt (plan first) |
| 1.4 | `victory dataflow` (index, graph, gaps, extract) + atlas scripts | dataflow | full-title coverage on cgbase translations |
| 1.5 | SHADER_SAVE skip-existing (corpus refresh) (DONE on cgbase) | port | |
| 1.6 | Harness compat: VG6_RUN_ARGS console, cgbj's switch set as the default env, cache dir | port + look | already partly done |

## Phase 2: fixes to TEST on cgbase. Per item: "has it?" check, port behind a switch, gate, ONE A/B run (steady + scene scores + tile_score + a look at the frames); default ON if it's correct and not worse
### 2A. Picture (first: the purple tint, then GI without ambient, then hair)
| # | Fix | Source | Why it may matter on cgbase | Owner |
|---|---|---|---|---|
| A1 | Normalized formats load their extremes as ±1.0; codes convert to the nearest float | darkworldhm | a colour/channel error: candidate for the PURPLE tint | lab |
| A2 | R9G9B9E5 replaced on render targets | darkworldhm | an HDR format mis-handled: candidate for the tint | port **Has it?** HAS IT: resource.rs:261 stands 16-bit float RGBA in for R9G9B9E5 render targets (fxceless 56bdea0 lineage). Not ported. |
| A3 | 16-bit values through typed integer views; a 16-bit tbuffer reads two channels per register | darkworldhm | colour and data errors | lab |
| A4 | Zero-byte CBV stays zero-byte (619b2dc) | fxceless | fixed a floor flicker | port **Has it?** HAS IT: descriptor/host.rs constant_bytes(0) = 0 (min 64 KiB, then a multiple of 256), so a zero-byte CBV stays zero. Not ported. |
| A5 | #927 face/mouth 16-bit buffer accesses (frozen faces) | fxceless PR #1052 | facial animation the user saw missing | lab |
| A6 | #1210 min-LOD clamp (blurry textures), #1170 COPY_SOURCE state after the water readback | fxceless | textures | port **Has it?** NO for both. tiles.rs show_from still lowers ResourceMinLODClamp (the #1210 bug), and host.rs textures_back settles to COPY_SOURCE with no restore (the #1170 bug). PORT both (picture batch 1). |
| A7 | #1041 descriptor loads traced in block order (wrong descriptors after split_irreducible) | fxceless | wrong textures | lab |
| A8 | #1024 cube image_get_lod refused | fxceless | dropped draws | lab |
| A9 | Quad reads up to the helper lanes; a descriptor restricted to the ranges that execute the access | darkworldhm | derivative/sampling errors | lab |
| A10 | The wave64 loop-exit limit tested at the loop's exits (e535b6d ported) | darkworldhm | only if a tile defect shows on cgbase | lab |
| A11 | Exact paired forms first (3c75530) | ours | where cgbase still approximates (or refuses) wave64 | lab |
| A12 | Validator signature-row order (sigorder 3a2cf8f, 72 programs incl. the ped G-buffer) | ours | NOT as is: cgbj sorts signature rows by name offset; dataflow checks cgbj's own validator failures | dataflow **Has it?** HAS IT (dataflow, full title, 25,889 containers): 0 signature-part fails on cgbase, so nothing to port. cgbase still fails 48 interpolation packing, 71 mesh outputs over 32 KiB and 3 out-of-bound coords; 26 wave64 compute programs are refused at host wave 32 (lab has the list). |
| A13 | POPS / ROV for the ped skin (PS_PedTexturedCutOutTint_Zero) | ours + VIctory #2395 | black skin later in the game | lab (later) |
| A14 | VIctory #2484 straddling writes, #2462 typed UAV formats, #2455/219878a0e alias handling | VIctory | memory correctness | port **Has it?** N/A: memory_mark_index, typed_store, guard_aliases and alias_source do not exist in cgbj (an older VIctory base; avatarmanz reworked these paths). Re-check only on a matching symptom. |
| A15 | Textures rewritten through DirectStorage sent again (incl. table textures); the opening video doesn't step back | darkworldhm | late or stale textures (cgbj's own README: "textures appear late") | port **Has it?** PARTLY: VICTORY_TEXTURE_HOT (the opening-video fix) is in texture.rs. The DirectStorage re-send (PAGE_SETTLE / TABLED_REREAD) is absent: PORT candidate (from darkworldhm, by hand). |
| A16 | avatarmanz after 0a43566: PORT_DESCRIPTORS (descriptor-table stores mark their slots), memcpy-marked view records, "every shader translates", a versioned shader store | avatarmanz | descriptor correctness, coverage | port **Has it?** NO: no PORT_DESCRIPTORS in cgbj. cgbj took avatarmanz 0a43566, and these came later (f249fe0, 9997d25, 4cb90be). PORT candidate. |
| A17 | Thread-limit with real group sizes (DispatchX 0x20) | ours | HAS IT: cgbj VICTORY_THREAD_DIMENSIONS, on by default (program group size + host bound word); not ported | - |
| A18 | The 40 "descriptor chosen by control flow" refusals (terrain, puddles) | ours (coverage) | outdoors (M5) | lab (later) |
| A19 | (port, proposed) FSPX / device slot 0x218 (DeserializeComputePipelineStateX) | ours (FSPX port) | cgbj's device.rs answers E_NOTIMPL to both 0x218 and 0x1c8. In cg21 the title called 0x218 over 2048 times and goes without those compute pipelines; our f18b6cd makes most of them. Open question: does the title FALL BACK after a refusal? The cg2 census cannot tell: there are no "no pipeline set" drops, so a skipped pass leaves no trace. Probe: cgbase now logs `followed_by_plain` (refusals followed by a plain pipeline creation on the same thread within 100 ms); it rides on the next cgbase build. Port FSPX only if passes are missing | port |
| A20 | (port, proposed) RT resolve / ray activation left out without a BVH (make.rs left_out: CS_RaytracingResolve, CS_ScreenProbes_ActivateRays) | cgbj 8cc31ab | LEAD for "GI without ambient". cg21 drops 591 indirect executions a frame, reported as "being made" (a mislabel: missing() ignores left_out; fixed on cgbase, not built yet). If these passes also write the miss/sky fallback, skipping them darkens GI. Test: VICTORY_RT_RESOLVE=1 VICTORY_ACTIVATE_RAYS=1. **Result cgrt1: NO.** drop_ind 591 -> 0, which confirms what was dropped; steady 58.8 against cgaa 44.7; r_window 0.39 against 0.73; the room is no brighter. Keep them left out. Side finding (LEAD): the purple notes turn near black with these passes on, so their colour comes from a buffer these passes write (Phase 3) | port |
| A21 | Validator failures left on cgbase: 48 mixed-interpolation packed rows, 71 mesh shaders over 32 KiB output, 3 out-of-bounds coordinates (dataflow, full corpus) | ours | find which run in our scenes, then fix the ones that do | lab (later) |
| A22 | 26 wave64 compute programs REFUSED on cgbase ("no wave32 lowering"; list test_out/cgbase_wave32_refusals.tsv); in scenes: DefragHeap 02384a60 (1/frame, HIGH correctness risk), TransmissionVolumetrics x2 | ours (paired form) | acceptance test of lab's paired-form port: all 26 back | lab |
### 2B-0. MEASURED (drops, 10:00): cgbase frame = our async submit thread 41-48 ms; card 60-72% busy (idle 10-18 ms waiting on us); ~30 ms = moving title memory to the card.
Refreshes 13-16 ms (~10,100/frame, ~9,000 copy nothing) -> LEVER 1 (skip no-op refreshes, shadow-verified); card-memory copies 7-9 -> lever 2; write-watch queries 4 -> lever 3; bytes under flights 3; copies/fills 2-3.
No remap storms on cgbase (waits >200 ms only during world load). Old-base storm = LEAD, parked.
### 2B. Speed (what's left of ~50 ms; measure first: drops splits cgbase's frame)
| # | Fix | Source | Owner |
|---|---|---|---|
| B1 | HEAP_WORKER (textures picked by index uploaded on their own thread) | fxceless d4a528b | drops |
| B2 | CARD_SYNC_BATCH, TABLE_STAGES, spare heap locks | fxceless | drops |
| B3 | QUEUE2 copy queue (fetch 55 → 7 ms on the old base) | fxceless/ours | drops (if cgbase fetches) |
| B4 | Precise guest-write tracking | DexNom bc3cd4b / ours | drops |
| B5 | Fill-wait narrowing / CBV_DIRECT (0b7c4cf) | ours | drops (if cgbase settles) |
| B6 | darkworldhm CPU items: compare before resend, pipeline once per list, root-view copy reuse, 64 KiB constant-view cap, INDIRECT_GATHER_LATE | darkworldhm | port **Has it?** PARTLY: the 64 KiB constant-view cap is there (constant_bytes). REFRESH_COMPARE, list-level pipeline reuse and INDIRECT_GATHER_LATE are absent: PORT candidates, after the drops lane measures cgbase's prep. |
| B7 | The remap-storm root cause (runs crawling at 7 s/frame) | ours | drops |
### Upstream tiers (lead 16:00; upstream_watch.sh)
- **Close** (every 15 min, commits + PRs; the sweep reads PRs/issues here): Marvisak/VIctory, fxceless/victory-gta6, avatarmanz, darkworldhm, DexNom (also into RT_WATCH.md), trustno1, Belobug, Peppacodes/playablegames-peppa (11-27).
- **Slow** (daily, commits only, UPSTREAM_SLOW.md): xcl, leonida (ubiq), ztrx, VItoriaBr, Bebrik229/VIctory-NVIDIA-Hybrid (11-27).
- **Dropped:** VICauseway, tudorek, cgbj (repo gone; ext/cgbj + local/cgbj + ext/cgbj_backup_20261126.bundle kept).

### 2D. Upstream sweep 2026-11-26 11:10 (commits + PRs + issues, gh read-only; port)
Our PC: RTX 4080 SUPER 16 GB. "Has it?" = the switch or identifier is absent from cgbase 9ae0020 (grep crates/ apps/) unless noted.

- **codec-d/cool_fox is GONE.** `gh` and `git fetch` both answer "Repository not found" (11:05). Our copies are the only ones: ext/cgbj and local/cgbj f4b48ad in victory-gta6. Keep them; never prune.
- **New upstream to track: trustno1-coder/VIctory-NVIDIA** (main 033be27, 26 Nov 03:41).
  - afd84de adds render scale + own upscaler + watchdog title patches.
  - a9632bc adds VICTORY_DYNAMIC_SLOTS on a capped view heap (stops dropped draws).
  - 77e13a9: faces move, RT mostly off, intro video fix.
  - It is the base of fxceless issue #1268: RTX 4080, Series S, 27.2 fps median (36.7 ms steady), with render scale 0.667 + own upscaler and the PR stack listed below.

| # | Candidate | Source | Has cgbase it? | Why for us | Kind |
|---|---|---|---|---|---|
| U1 | Render scale + own upscaler (VICTORY_RENDER_SCALE / OWN_UPSCALER) | trustno1 afd84de | NO | Series X is GPU-bound (80 ms); 0.667 scale is the 4080 recipe's main lever | speed (picture trade-off) |
| U2 | Card compare reduction: VICTORY_SKIP_WC_COMPARE / SKIP_WC_BACK + VICTORY_CENSUS | fxceless PR #868 | NO | compare passes -71% in #1268; −11..−20 % frame on 3 GPUs | speed |
| U3 | Early depth for pixel programs whose DB_SHADER_CONTROL bit 12 is set (the glass prepass over hair) | fxceless PR #907 | NO (no ForceEarlyDepthStencil) | the blurry glass square over Lucia's hair | picture |
| U4 | Write-watch: interval skip, coalesced VirtualProtect, O(dirty) re-arm | fxceless PR #1279 (#1238) | check (cgbase watch.rs differs) | Series S: ~30 ms a frame moving title memory (PRIORITIES 3) | speed |
| U5 | The skinning passes' whole-heap declaration is ~70 ms of submit-thread waiting | fxceless issue #1256 (RTX 4090) | open problem | likely on cgbase too; drops to measure | speed |
| U6 | Withheld ranges drop only their marked pages (copies 397 -> 232 MB a frame) | VIctory issue #3089 | check | copy-back volume | speed |
| U7 | Texture pool spares scaled by VRAM headroom | avatarmanz PR #119 | check | Series X spills 12 GB to shared memory | speed |
| U8 | Bake sources uploaded before their bake draw (VICTORY_BAKE_SOURCES) | fxceless PR #1264 | NO | late character decoration textures | picture |
| U9 | VICTORY_TABLE_SETTLE + longer RECHECK_FRAMES | fxceless PR #1248 | NO | wave-wide form for 3 wave64 programs + table settle | picture/coverage |
| U10 | Refused wave64 programs: paired form (DexNom PR #64, a port of fxceless #854 = ours); wave64 mask recovery (avatarmanz PR #155 from DexNom 76749ce); half-local cross-lane ops (VIctory PR #3115); 2-D group console threads (fxceless PR #1261, #1243); distinct lane ids for packed waves (Belobug PR #236 / issue #216) | several | NO: cgbj refuses 26 wave64 programs at host wave 32 (dataflow) | correctness, 02384a60 etc.; lab owns | correctness |
| U11 | Legal texture states on the direct queue (VIctory PR #3140); keep bound targets alive (#3128); flush before depth-twin copies (#3129) | VIctory | check (cgbj is VIctory lineage) | memory/state correctness | correctness |
| U12 | Shader fixes: 64-bit texture add carry (VIctory PR #3135); cube coords (#3127); SDWA WORD_0 sign-extend (#3124); stencil write mask (#3131); array slices undefined in LOD queries (Belobug PR #235) | VIctory, Belobug | check per fix (translator: the laptop gate shows changes) | translation correctness | correctness |
| U13 | A raw buffer view's range stays inside its buffer (fxceless PR #1266); a heap slot is read as a CBV only when it holds one (DexNom PR #66); overlapping depth slices rejected (DexNom PR #65); newer CPU writes kept across copied-buffer overlaps (Belobug PR #238) | several | check | descriptor/memory correctness | correctness |
| U14 | Pipeline workers: 6 at lowest priority, WAIT_MS 150 (the #1268 recipe); the cgbase switches exist (PIPELINE_WORKERS, PIPELINE_LOWEST, PIPELINE_WAIT_MS) | fxceless issue #1268 | HAS the switches | stutter; a switch-set A/B, no port | speed (config) |
| U15 | VICTORY_CARD_BUFFERS_MIN_KB=64 caused black shard flashes (~18/min); MIN_MB=1 + CARD_BUFFERS_MB=1536 did not | fxceless issue #1268 | cgbase_env.txt HAS MIN_KB=64 (CGBJ's launcher) | possible flicker source in our default set config A/B. **Result (cfgmin pair, 01e44d3, Series S): keep MIN_KB=64.** cfgmin1 (MIN_KB=1024 + CARD_BUFFERS_MB=1536) steady 50.4, glitch=1; control cfgmin01 steady 46.6, glitch 0 (A/A spread 0.6-1.5 ms). #1268's black flashes are not seen here with 64 |
| U16 | Frame-rate unlock VICTORY_FRAME_INTERVAL_MS; PORT_CONSTANTS / PORT_DESCRIPTORS | avatarmanz main | NO | am1 (queued p2) measures them | speed |
| U17 | RT off cleanly: VICTORY_BVH_MISS ends ray walks at the root | trustno1 24a479d | NO | relates to A20 / the purple notes (RT outputs when there is no BVH) | picture |
| U18 | Issues to watch: 0x218 int3 on RTX 5070 (VIctory #3110); BVH_BUILDER crash "no number left for another copy" (fxceless #1257); RX 9070 amdxc crash (#1259); 4050 laptop: seven computes cost ~125 ms once a 32-lane port runs them (#1278) | issues | - | A19 (0x218) and U10 context | info |
| U19 | avatarmanz main, read as code (am1 lost 191 vs 45 ms, closed). Translator fixes: 41d3184 (level query without array slice), 0dc5d1b (one interpolation mode per signature row), e70e031 (XDAT 0x0c native code), 2d30943 (live-set register walk). Hand ports pending (conflicts): 368293e (retained registers), d1f883e (mask ops on joined numbers), 027e367 (view address at a computed index). cf9ba08 SHOW_NEW_LATER (a texture slot race). wave32 PRs #142/#82/#66/#4 go to lab (L4) | avatarmanz | NO (patch subjects absent from cgbase) | the 4 clean ones on local/cg-am-xlate 4d63d04, laptop gate running; the 48 interpolation validator fails may drop | translator / descriptor correctness |
| U20 | Memory/speed (VIctory PRs, open): #3102 shared memory simulated in video memory on discrete cards; #2705 opt-in video-memory side for title-buffer copies; #3118 VICTORY_LAZY_COPY_BACK; #3120 VICTORY_GPU_OVERLAP (submissions return before the host GPU runs them); #3139 batch dirty heap ranges in sync_heaps; #3136 upload space only for dirty texture subresources; #2985 tracked texture writes detile only touched rows; leonida #1867/#2163 slot shadows keep GPU writes | VIctory, leonida | **drops 14:05 (lanes/resident.md "Upstream U20/U23"):** N/A for #3102, #2705, #3118, #3120 (built on VIctory's copy_back_marks/withheld/bitmap code, which cgbase lacks). #3139: possible but small (2-3 ms at list close). Still to read: #3136, #2985, leonida #1867/#2163. No diff applies cleanly; each is a hand port | Series S ~30 ms moving title memory; Series X spill | drops |
| U21 | Coherence (VIctory PRs): #3108 copy back before retaking shared pages; #3125 scan all sub-regions before marking a 64 KiB page unmapped | VIctory | #3108: N/A (VIctory-only code). #3125: cgbase already passes (new T4 scenario 9) | coherence | drops (T4) |
| U22 | Translator (VIctory PRs): #3115 FIND-7 half-local cross-lane ops for wave64 on 32-lane hosts; #2885 FIND-11 raw structured views for NVIDIA heap reads; #2999 compute implicit-LOD samples follow lane quads; #2816/#2869 wave64 masks and waterfalls; #3135 64-bit texture add carry; #3124 SDWA WORD_0 sign-extend; #2723 NVIDIA compute-pipeline crash | VIctory | **lab 14:45 (local/cg-u22):** ported #3124 (fb89caa), #2869 (d722940), #3135 test only (4400911); gate-full PASS, 0 lost, no translation changes (correctness only). cgbase HAS #2723. Open: #3115, #2885, #2999, #2816 (430-965 lines, conflict with lower.rs/resource.rs; after the xlate1 T2 verdicts, #3115 first). avatarmanz #82 ported (xlate1-am b212c90); #142 and #66 parked until cgbvh | wave64 refusals (L4), translation correctness | lab |
| U23 | Replay hang candidates (VItoriaBr #117 null CBV -> 0x887A0006 on AMD; VIctory #3129 flush before depth-twin copies; #3128 keep bound targets alive on lists) | VItoriaBr, VIctory | the replay makes a null CBV (size 0) only for a missing resource: legal; recp's hang is in the load's CopyTextureRegion (cardrep1), not the frame, so these don't explain it. #3128/#3129 are host-layer items | T3 | port (#117 checked); #3128/#3129 to drops |
| U24 | NVIDIA speed forks (PortWatch, 11-27). **peppa** (Peppacodes/playablegames-peppa, ext/Peppacodes_playablegames-peppa, ref local/up-peppa): cool_fox f4b48ad (history rewritten without the game name) + avatarmanz main (Renderer ports 1/2/6, ASK_GAP, heap-records work: the am-main line that ran 4x slower here, am1) + trustno1 (faces/RT off) + 59 own commits, mostly copy-back and write-watch switches, all off by default: WRITE_JOBS, REFRESH_STAMP, SPARSE_REFRESH, COMPARE_JOIN, WATCH_RESERVATION, WATCH_TEXTURES_JOINED, GUARD_BITS, READBACK_POOL, MERGE_SUBMISSIONS, FEED_ONE_CALL, COLD_SKIP, SKIP_WC_KEEP/BACK, BURY_ASIDE, LAND_ASIDE, QUIET_WINDOWS, WIDE_PRIORITY; mimalloc; replay --bytes. Claims 23.5 fps in a house interior on an RTX 5080 (not our scene). **Bebrik** (Bebrik229/VIctory-NVIDIA-Hybrid): one squashed import of avatarmanz + DoubleGhosty/cool_fox (a cool_fox mirror) + vicky-cgbj ports; 14.5 fps only at render scale 0.5; water-light switch leaves TransmissionVolumetrics out. | peppa, Bebrik | **Has it?** cgbase has NONE of peppa's 59 own commits (VICTORY_SCRATCH name only, a different thing) and none of the am-main part (by design, am1). Plan: first ONE run of peppa's tip as is (its launcher set, Series S, gswarm-like) to see whether its stack is faster here at all; only if it is, port the own-commit switches that sit on cgbj code (they need am-main's guard/ask code underneath: check each), behind their switches, A/B per bundle. Bebrik: nothing to port. |
| U25 | kelvaroq 0063 UMA (stellarr-studio/kelvaroq, ext/kelvaroq, GPL patches on VIctory f85101b; native/patches/0063-uma.patch ~2000 lines: host/uma.rs, inplace/pool.rs, memory/pool.rs; VICTORY_UMA): the title's physical-page SECTIONS opened as D3D12 heaps in 64 MiB slabs; READ-ONLY lists read title bytes in place (no refresh/watch/copy), raw-address shaders through a per-64 KiB-page directory; written buffers keep copies. Coherence: shared pages (last CPU store at execution), direct reads blocked against in-flight shader writes, remaps re-resolved at submit after earlier directory readers finish, constants on private pages per detached recording. Also read: 0045 watch-reservation (= peppa WATCH_RESERVATION, <0.5 ms there), 0039 rebar copies (= our bet 2, small per split1), 0023 compare-result reuse (minor). | kelvaroq | **Has it?** cgbase has the base (inplace.rs opens sections with OpenExistingHeapFromFileMapping; memory.rs directory) but not SEC_COMMIT openable slabs in xmem, the PoolRead step, direct-read blocking, directory remap publication. Plan (lead 11-27): a DESIGN SPIKE after the speed stack lands, scoped to the submit-thread win; FIRST measure the PCIe caveat (per-pass GPU cost on Series X with in-place reads vs copies; VIctory #3102 found in-place slower than VRAM copies on a discrete card), then a hand port behind a switch with T4 remap/alias scenarios first. Owner: drops. |
| U26 | Correctness PRs (lead 11-28; gh read-only, PR heads fetched as local/pr-t1-* / local/pr-vic-*) | trustno1, VIctory | **Ported on local/cg-u26 (ladder pending):** trustno1 #225 formats 189-191 (2dd05e4d, cgbase lacked them); #223 split submissions give their tables' dynamic slots back (7bfa7752; a long run leaked slots; its 2nd commit, the min-LOD clamp of moved views, is fxceless #1210 = already in cgbase); #55 XMem page numbers reused before they pass the title's 21 bits (cc474b50; cgbase only counted up, aliasing past ~124 GiB of allocations); VIctory #3386 BC7 dictionary layout (9afe41c1; the rotation guard came with cg-t1fix). **Not yet:** trustno1 #473 (mip streaming under the VRAM budget: memory/speed, parked by the user's direction; 3 conflicting files); VIctory #3586 (console pipeline-state deserialize: device 0x218 compute + 0x1c8 graphics = PASS_LEDGER L5/L6; hand port, conflicts in device.rs/pipeline.rs; next). **Skipped:** #475 (ambient floor, a hack). Banding latch: #223 is a slot leak over a long run, not a cut-time event, so not the latch's cause on its own. |
| U27 | Visual-correctness upstream (lead 11-28) | trustno1, VIctory | **On local/cg-u27 (gate running, then smoke):** trustno1 74d6f24 (pin the texture a placed view aliases while its copy is recorded: a use-after-free / wrong-texture copy, a black-spot candidate; its bake_sources hunk and the external.rs caller left out, so local/dlss must adapt alias_of().get() at the next play-build merge), c1d8179 (mask lane bit by console lane in halves mode), feb90ad (division fixup zero operands), 5b6955c (reject MSAA block-compressed layouts), VIctory #3609 d54570166 (v_exp_f16 rounding). **Not taken:** trustno1 8fc2254: its underwater fix retries without VICTORY_LOOPS_WAVE, which cgbase does not have (N/A; tearing and FG parts are speed/launcher); VIctory #3613 (gather footprint): builds on #3583 (gather_first / gathers at a level) that cgbase lacks, so it is a translator chain for lab; VIctory #3646 (packed rectangle colours): needs VIctory's right-angle rectangle completion (expand_rects a/b/right) that cgbase lacks. |
| U28 | DoubleGhosty/cool_fox (lead 11-28: 1440p, then stall fixes) | DoubleGhosty (remote dgcf, from f4b48ad7) | **On local/cg-u28 a137adc6 (T1 running):** d52b61ed VICTORY_OUTPUT / VICTORY_RENDER_SCALE / VICTORY_FFX_SCALE / VICTORY_UPSCALER (byte-checked sites; its frame-rate hunk in run.rs left out, and resolution.rs gets its own Patched enum since cgbase has no frame_rate module), e88de91c (jump over the back buffer pool's 2 MB left-over int3 at +0x247af25 for non-4K sizes), 51bcf6cd (RENDER_SCALE for the title's own upscaler only; FFX scale separate), 4a028f31 VICTORY_LIBRARY_STORE_LATER (a pipeline made during a library save is handed out at once, stored after). dacddbff is launcher env only: VICTORY_LIBRARY_STORE_LATER=1 + VICTORY_PIPELINE_WAIT_MS=0 (cgbase default 500); its PORT_CBV/PORT_CONSTANTS lines do not apply. Ladder: T1, then smoke at VICTORY_OUTPUT=2560x1440, then the stall env A/B, after the latch controls. |

Next: U15 and U14 are config-only (one A/B pair each, no code). U2, U3, U8 and U9 are fxceless PRs on a different lineage: hand ports.
U1 is the biggest speed lever on X, but it trades picture. U10 goes to lab. U11-U13 get a "has it" check each when picked.

### U24 table: peppa's 59 own commits against cgbase (port, 11-27)
"Applies" = `git apply --check` of the commit alone on cgbase 09082fe5 (most fail because they sit on am-main's host.rs/watch.rs/shadow.rs).
Hashes are peppa's (ref local/up-peppa 14d8e9d). Has it = cgbase has the switch or an equivalent. Provenance in every port commit: "from Peppacodes/playablegames-peppa <hash>".

| Group | Owner | Commits (switch) | Applies | Has it |
|---|---|---|---|---|
| Copy-back / write-watch / refresh (memory path) | **drops**: T4 + host-trace bench before any game A/B | 71ac558 WRITE_JOBS; 889afa4 GUARD_BITS; 794ae61 WATCH_RESERVATION; 4047625 WATCH_TEXTURES_JOINED; bcf9042 SPARSE_REFRESH; 44d8d30 COLD_SKIP; ca2432b SKIP_WC_KEEP/BACK (+ 6035add, 4204777, 3cc0a8d, e8bcad6 census; SKIP_WC_COMPARE marked unsafe); fa060eb COMPARE_JOIN; 56659d3 READBACK_POOL; 9cbc101 MERGE_SUBMISSIONS; 3b93a4c REFRESH_STAMP; 889b88b last copy up to date; 267d16c card_dirty touched-only; 7678783 send_copied; 4a942f7 ask_ahead early out; c48e146 lockless may-write; 71693da FEED_ONE_CALL; 7f5d826 QUIET_WINDOWS | applies: fa060eb, 9cbc101, 267d16c, 71693da, 7f5d826; the rest no | none |
| Submit-thread housekeeping | port | cd95029 mimalloc (VICTORY_ALLOC=system back); 8d26345 + df93f70 SCRATCH; 404992d list keeps an object once per reset; 92b7cf9 + e38bfb0 BURY_ASIDE; cb41295 LAND_ASIDE; a370bde WIDE_PRIORITY; 5479d48 WIDE_SPIN in-run; f3645c5 sorted snapshot pool; cf61f6d Batch::clear | applies: cb41295, a370bde, 5479d48, f3645c5; the rest no | WIDE_SPIN yes (switch), others none |
| Diagnostics | port | 4137064 in-run A/B multi-switch bit; 8d6daef WORK_CENSUS; timeline (c976fa2, e9c2470, 01a3844, 0bbaba7, 43178c3); 1df626c replay --bytes | partly | timeline: ours differs; --bytes none |
| Correctness / translator | port (has-it each; translator ones to lab) | d994204 sharded dynamic slots; c5b4f28 UAV writes on the placed texture; 9aa92ae card steps read fills via placed copies; f9f62a4 placed R9G9B9E5 read from R32_UINT; 0e6c0b9 + b4aed92 + 90f71c2 output descriptor scoping and real clears; a8f0095 pool spares by VRAM headroom (#94); c1ea490 fallback heaps (avatarmanz PR 42); a5d7c0f loop limits per named shader (lab); 8a1d9e3 divergent single-wave barrier guard (#34, lab) | applies: 9aa92ae, f9f62a4, 0e6c0b9, b4aed92, a8f0095 | R9G9B9E5 partly; loop limits: our LOOP_EXIT_LIMIT is global |
| Loader / misc | port | 526f7f3 NO_WATCHDOG hook; b683c08 64 MB pipeline-worker stack; 8de4503 VICTORY_ADAPTER; tests (277190c, fd59659, eb0fc0e, 5beab44) | applies: 526f7f3, b683c08, 8de4503 | none (we have TITLE_WATCHDOG=0 instead) |

Order: pp1 (as is) first for the headroom number, but each idea is judged on its own on cgbase. Port lane first: mimalloc, SCRATCH, LAND_ASIDE, BURY_ASIDE, WIDE_PRIORITY (one bundle, A/B), then the correctness group by has-it.

### 2C. Later
- RT: DexNom --rt-static-bvh (cheap RT) once the picture lever needs reflections; the sky-in-glass test.
- Story (M4): -skipToIIS (local/titleargs), the user's input path replay.

## Phase 3: tooling-led defect hunts on cgbase
- The purple tint: a frame shot (ONE_FRAME) of the window view, shot_trace on the notes region, the first pass where the colour turns purple, then the format/descriptor of the texture it samples (look + dataflow).
- GI without ambient: the shot chain FinalGather / screen probes on cgbase (dataflow); capsule interp vs card on the probe chain (lab + vrt).
- The laptop farm on cgbase captures (laptop).

## Rules
- Every port: provenance in the commit, off by default unless it's a pure correctness fix, gate PASS (the fixed gate), one A/B run on the default no-skip keys, compared on "steady", the scene scores and tile_score, plus a look at the frames.
- One upstream sweep a day (fxceless, VIctory, DexNom, Belobug, avatarmanz, darkworldhm, CGBJ); CGBJ is now the "upstream" we track most closely.


## Appendix: what cgbj has against our old base (port, from harness/archive/CGBASE.md)
- **Lineage:** VIctory, then avatarmanz 0a43566, then codec_d e05d463 (two-plane compose, fallback heaps, TablePlan, residency guard, 256 MiB DirectStorage, WaitOnAddress fences), then 8cc31ab (NVIDIA wave32 lowering, movie-plane uploads, XMA audio, 32 GB residency), then 1ad6e67 (Series S two-plane fix).
  No common history with fxceless.
- **Launcher set** (ref/cgbase_env.txt; vg6_try adds it for every cgbase ref):
  - RELAY=2, WIDE_BACK, CARD_REHASH_RUNS, JOIN_COPIES;
  - INDIRECT_WINDOW, RELAY_COPY, CARD_STEPS=2, INDIRECT_BATCH=2;
  - MAP_THREADS=1, CARD_AWAKE, SHOW_AFTER, THIN, JOIN_PARTS=8;
  - UPLOAD_AHEAD, LEVELS_ON_DEMAND, CARD_BUFFERS_MIN_KB=64, TEXTURE_NO_WAIT;
  - cache dir ext/cgbj_cache.
  - Their launcher also sets VICTORY_AMBIENT=0.8 and VICTORY_AMBIENT_AIR=1.5 (a stand-in for the ray-traced indirect light) and Series S. vg6_try adds neither; Series S goes through VG6_RUN_ARGS='--console series-s'.
- **Already in cgbj:**
  - THREAD_DIMENSIONS (our thread-limit's job);
  - SHADER_SAVE (we added skip-existing);
  - the R9G9B9E5 stand-in;
  - the 64 KiB CBV cap with zero-byte CBVs kept;
  - TEXTURE_HOT;
  - a frame recorder + offline replay (docs/replay.md), used instead of porting our frame shot.
- **On cgbase (local/cgbase, oldest first):**
  - 52e63e3 SHADER_SAVE skip-existing;
  - 5387c74 + 2822e34: the watchdog switch + the #17 fix;
  - 2d85351 / 9ae0020: merges of local/cgdataflow 9d1eabe and local/capture-cg 310ecb2;
  - 6d58131: VICTORY_REPLAY_STAMPS;
  - 41f6107: "left out" drop reason;
  - b00417d: the 0x218/0x1c8 followed_by_plain probe;
  - 5b6d17f + 01e44d3: fxceless #1210 + #1170 (A6, pic1 neutral);
  - 38cace1: replay --cuts;
  - b7e8c8e: --retranslate with the run's settings + the recording check;
  - c4efd54: merge of cg-xlate1 (the paired wave64 form; PAIRED_FIRST / LOOP_EXIT_LIMIT off). **SIGNED OFF 18:10 (port):**
    - T1 PASS (+3 gained, 0 lost, 1 changed: 2cc4c197) and T4 PASS.
    - T3 CHANGED on all four goldens; each frame differs from its recording in exactly one program (2cc4c197, CS_Tiling_Generate_Opaque), so every picture change is downstream of it (gs_intro's first, 204:80 RayBudgeting_Cull, traced by dataflow through the ray-tile counters).
    - Ledger PASS, debug layer clean, contracts as the baseline (C4 PASS).
    - Timing via the live A/B cgpair2 (45.0 vs 44.6 ms, neutral); T3 timing was NOT JUDGED (memory-bound) on 3 of 4 frames.
    - The 4be5a3d goldens cannot exercise the restored DefragHeap/TransmissionVolumetrics (no commands recorded); the gs2 re-record covers them.
  - 4d548b1 (--watch title:), 1d7a50f (restore copies to PC memory), 21ed568 (title clock), 09082fe5 (cache key: PAIRED_FIRST / LOOP_EXIT_LIMIT; one cold translation cache after it).
  - **d5d1efd: VICTORY_THIN on by default.** VICTORY_RELAY was already stage 2 by default. Drops' T4 scenario 6: without both, descriptors written between record and submit read zeros. Runs don't change (cgbase_env sets both); a missing env var can no longer break descriptors. VICTORY_THIN=0 / VICTORY_RELAY=0|1 still override.
- **Dropped (stays on the frozen fxceless line unless a bet needs it):**
  - our paired wave64 chain, FSPX/0x218, scripted/gameinput;
  - REVIEW_CODE fixes, the train/6c visual picks (except A6), avm's ports.

## Appendix B: merged into cgbase on 2026-11-27 (lead; tip 81684f45)
- 609331b5 recorder: lists recorded from their reset whenever VICTORY_RECORD is set (VICTORY_RECORD_ALWAYS default on).
- 2df2d7fe cg-t1fix (trustno1/foxhound): BC7 rotation only in modes 4/5 (6726920), raw views clamped to their buffer
  (aec85ef, VICTORY_RAW_VIEW_CLAMP on), dynamic slots released to their own heap (47747d6), CLI hashes the embedded DXBC (b1369af).
- fda7ad82 cg-preparewhy (lab): a failed indirect prepare names its step and shaders (diagnostics).
- 8876f4ef cg-mouths (lab): fxceless #927 / 58de9bf4 "Mouths move" (16-bit face-network buffers via unsigned twin views).
  Verified: only the face network changes; every lighting program byte-identical (62 gs_window dispatches).
- 60d85249 / 2abefd2f / 52db27aa (cg-u22 picks, NOT #82): the #3135 test, #3124 SDWA sign-extend, #2869 descriptor waterfall.
- 81684f45 the speed stack (drops, local/cg-resident-merge 300db0c, 32 commits): from Peppacodes/playablegames-peppa
  MERGE_SUBMISSIONS, FILL_TITLE=2, LAND_ASIDE, PORT_GUARD + its follow-ups, SKIP_WC with KEEP (BURY_ASIDE off);
  our VICTORY_LATE_UPLOADS (a texture written between record and submit goes into that list's prelude) and the T4
  scenarios 10/11. Measured: steady 37.0-39.1 ms vs 42.6 (Series S); late uploads ~0 ms.
- Not merged (branches): cg-rt/cg-rtcap (BVH builder, vrt), cg-cubearray-rb (lab), cg-ticket (854f57f, lab),
  cg-pp (port's peppa batch: mimalloc opt-in, SCRATCH, WIDE_PRIORITY/SPIN), cg-nohits (parked), local/dlss (play-next).
