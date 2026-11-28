# TECH_PLAN: correctness by stage, the speed picture, and a proper offline verification

Owner: arch3 (Fable), 2026-11-26. Derived from harness/RENDER_MODEL.md (stage sections S1-S8, cross-cutting X1-X16,
gap register, unknowns register). Base: local/cgbase. Nothing was built or run for this document.
Tags as in RENDER_MODEL: [K: source] measured or read, [I] inferred, [U] unknown.

## 1. The stance

1. **Work by stage contract, not by symptom.** Each stage of the frame has outputs with properties we can state
   (section 3). A commit is judged against those properties on recorded frames. A visual defect is a data point that
   says which contract to write next.
2. **Regression and correctness are different questions and need different oracles.**
   - Regression: "did this commit change what the frame computes?" Oracle: the baseline commit, on the same inputs.
   - Correctness: "is what it computes what the console computes?" Oracles we have: `wave_interp` (console ISA on the
     CPU), stage contracts, the DXIL validator and the D3D12 debug layer, and the reference video (scene level only).
   A ladder that only diffs against yesterday will keep today's wrong picture stable. Both kinds are in section 5.
3. **Three machines of state, three kinds of test.** The translator (program in, program out), the host frame
   (D3D12 work in, pictures out), and the coherence layer (title memory against card memory over time). CGBJ's
   `victory replay` covers only the second. This is the largest hole in the current plan (section 5.3, tier T4).

## 2. What is over-invested and what is missing

**Over-invested**
- **Game runs as the experiment.** 266 judged runs, 56 % returned no score [K: ARCH_V2 section 6]. Two identical
  runs differ in 5.1 % of K16 tiles [K: vg6_history cgaa1~cgaa2], so a single-run picture verdict is noise.
- **Scoring screenshots against the video.** The camera differs; the scores are "rough" by the lane's own note
  [K: lanes/look.md]. Keep it for the final scene-level look only.
- **Three capture formats.** Capsules (narrow, compute only), our layer recorder (old base, 19 GB snapshots, 4
  presents in 73 s), our frame shot (old base), and now CGBJ's frame recorder. Only capsules and the CGBJ recorder
  earn their keep on cgbase. Do not port layerplay or the frame shot.
- **Per-symptom hunts.** Four retractions in one day; five lanes on the dark rooms [K: ARCH_V2 P5, P9].
- **A gate that could not fail.** "Translations changed" hashed the input for days [K: lanes/laptop.md 1]. It is
  fixed with a control, and the lesson is general: every tier needs a control that must fail (section 5.5).

**Missing**
1. **No golden frames.** ext/records/golden/{cell,intro,window} are empty. One real recording exists (recp,
   11.7 GB contents + 1.5 GB deltas, Series X, window view) [K: ext/records].
2. **No noise floor for replays.** Atomics make replays differ run to run [K: replay.md "Runs that differ"]. Without
   an A/A mask per golden frame, an image diff cannot be a verdict.
3. **No bridge from a recorded frame to the interpreter.** `wave_interp` runs capsule dispatches only. The recorder
   holds every dispatch's inputs but in another format. So the console-semantics oracle reaches a few dozen
   dispatches instead of every compute pass of a frame.
4. **The interpreter does not model image instructions** (MIMG), MTBUF, `v_fma_mix` [K: docs/tools/lab.md]. Most
   lighting passes read or write textures, so they report FAILED rather than a verdict.
5. **No coherence test without the game.** `victory replay` replays host work with recorded copies "that stand for
   what the CPU wrote"; it does not exercise write watch, guards, refresh, landing, remaps or aliases
   [K: replay.md "Limits"]. Those are RENDER_MODEL's rank-2 risk and the whole Series S speed problem.
6. **No per-frame pass ledger.** Nothing lists, for one frame, every pass as exact / approximate / wave-wide /
   left out / refused / dropped with its consumers. Coverage is known per program (corpus), not per frame.
7. **No stage contracts.** No tool asserts "the probe atlas is non-empty" or "no NaN in the lighting buffer".
8. **Driver-leniency debt is invisible.** 122 programs fail the validator and run because NVIDIA accepts them
   [K: COV]. The debug layer has never been on in a replay (it needs the Graphics Tools feature and the user's OK
   [K: FACTS 23:53]).
9. **No Series S and no outdoor evidence.** The atlas is old-base Series X prologue only.

## 3. Correctness work by stage

Ranked inside each stage. "Tier" names the rung of the ladder (section 5) that verifies it.

### S1. Streaming, residency, memory (RENDER_MODEL 3, X1-X4, X9)

| # | Verify or fix | How | Tier | Done when |
|---|---|---|---|---|
| 1.1 | DefragHeap 02384a60 runs | Merge local/cg-paired 3a00925 (paired form, 24 of 26 refusals back) behind a switch; interp-vs-card on its recorded dispatch; find its consumers with `victory dataflow` | T2, T3 | verdict "equal"; ledger shows no dropped pass |
| 1.2 | Upcopies never overwrite card-written words | `victory replay --upcopies` and `--check-written` on each golden frame; live counter `VICTORY_UPCOPY_CHECK=1` in the confirm run | T3, T6 | 0 undeclared pieces, 0 conflicting words |
| 1.3 | Alias and remap coherence on cgbase | Synthetic-title scenarios (T4): two views of one page, remap during a flight, DirectStorage page write under a guard | T4 | byte-exact on WARP and the card |
| 1.4 | Texture freshness: min-LOD clamp (#1210), COPY_SOURCE (#1170), DirectStorage re-send, PORT_DESCRIPTORS | Port each behind a switch; unit test per fix; golden-frame diff must be confined to texture consumers | T0, T3 | diff explained per pass |
| 1.5 | Late read-back hazard (X9) | List every GPU-written range the title's CPU reads (cpuwatch on a golden scene, once), then a T4 scenario for "read N frames later" | T4, T6 | list exists; each entry has a rule |

### S2. Geometry and visibility (RENDER_MODEL 4, X5-X8, X12-X14)

| # | Verify or fix | How | Tier | Done when |
|---|---|---|---|---|
| 2.1 | Culling and tiling outputs equal the console's | Interp-vs-card on every culling/tiling dispatch of a golden frame (buffer-only programs: the interpreter can run them today); compare as SETS where appends are atomic (X8) | T2 | all "equal" or "equal as a set" |
| 2.2 | Wave-wide fallback of CS_Tiling_Generate_Opaque, approximate GenerateShaderBinOffsets | Same, plus cross-form differential: paired form against the fallback on the same inputs | T2 | forms agree or the exact one becomes default. DONE 11-28: the exact (paired) form is the default (PAIRED_FIRST on, PASS_LEDGER L10) |
| 2.3 | THREAD_DIMENSIONS stops tail threads | A card test with a partial last group and a store per thread | T0 | test in the suite |
| 2.4 | Mesh output over 32 KiB (71), mixed interpolation (48), out-of-bound coord (3) | Split outputs or re-pack rows in the emitter; the validator count is the metric. Until fixed, the gate lists them as "leniency debt" and fails if the count grows | T1 | 0, or a justified floor |
| 2.5 | Indirect records: none clamped, none starved by the list budget | Count clamped and starved records per golden frame in the replay report | T3 | 0 in every golden frame |

### S3. Materials and descriptors (RENDER_MODEL 5, X4, X15)

| # | Verify or fix | How | Tier | Done when |
|---|---|---|---|---|
| 3.1 | FSPX fallback | Read the `followed_by_plain` probe from the next cgbase run. If the title does not fall back: port the compute FSPX parser (VIctory PR #2396 lineage, our f18b6cd on the old base) | T6 once, then T1 | every refusal followed by a plain creation, or pipelines built |
| 3.2 | The 187 untraced used-resource entries | `translate --list` names them; classify each as dead or as a real binding the host must supply | T1 | 0 unexplained |
| 3.3 | Descriptor seen by a draw = descriptor last written | `victory replay --slots` and `--flow` on the suspect passes; T4 scenario "table store between record and submit" | T3, T4 | no stale slot |
| 3.4 | Format stand-ins (R9G9B9E5 target, B5G5R5A1, B4G4R4A4, d16) | A contract per format: a card test that writes through the stand-in and reads through every view kind the title uses | T0 | tests in the suite |

### S4. Shadows (RENDER_MODEL 6)

| # | Verify or fix | How | Tier | Done when |
|---|---|---|---|---|
| 4.1 | Tiled cascade programs (9 variants) equal the console per tile | Interp-vs-card on recorded dispatches; needs image loads/stores in the interpreter (section 6 step 3) | T2 | "equal" for exact forms; approximate forms listed with their tile error |
| 4.2 | No shadow program is approximate on a path into the lighting buffer | Ledger rule: an APPROXIMATE form upstream of the lighting buffer fails the gate unless waived by name | T3 | 0 unwaived |
| 4.3 | What "all rays miss" leaves in the shadow mask | Read the mask from `--images --raw`; contract: mask is "unshadowed", never stale | T3 | contract holds |

### S5. Lighting, GI, RT, volumetrics (RENDER_MODEL 7)

The decision this stage needs is a policy, not a tweak: **a pass may be skipped only if its outputs are put into
the state its consumers expect.** `left_out` today breaks that rule [K: lanes/port.md 4].

| # | Verify or fix | How | Tier | Done when |
|---|---|---|---|---|
| 5.1 | Left-out resolve/activate passes | For each output of the 7 passes (`dataflow who-writes`), name its consumers and the neutral value; either clear to it at the skip, or run the pass. Test on the window golden frame with `--skip-shader` against "run" | T3 | no consumer reads an unwritten buffer (contract C5) |
| 5.2 | TransmissionVolumetrics_Tiled x2 run | cg-paired port; interp-vs-card | T2, T3 | ledger clean |
| 5.3 | Probe and cache chains are correct with what they are given | Interp-vs-card on the Primary chain and the irradiance-cache chain of a golden frame, chained (one memory, as the console has); this is REVIEW_ARCH leap 2, now on the recorder | T2 | every member "equal"; Schedule's groups match the interpreter's |
| 5.4 | Node test equals RDNA2 as measured | Run our 311-case comparison and scene_tests against cgbase's `bvh.rs`; port efb9dc4 if it fails | T0 | pass on the card and WARP |
| 5.5 | Builder correctness before builder speed | Offline only: a builder capsule, interpreter as reference, BVH validator on the output. No game run with the builder until every stage is "equal" | T2 | 52 of 52 stages equal on one batch |
| 5.6 | Static-only RT | Read which builder entry points build the top level (static analysis of the 52 programs + the title's call order in a recorded frame). Decides whether DexNom's static-BVH mode is a real option | T1 | answer written into RENDER_MODEL |

RT order of work: 5.1 (stops visible garbage, cheap), 5.3 and 5.4 (prove the consumers), then 5.5, and only then
builder cost. Lit rooms through the builder are worth nothing until the Series X memory picture is fixed: the
builder's copies need card room we do not have [K: RT_GAP "card memory pressure"].

### S6-S8. Special materials, transparency, post (RENDER_MODEL 8-10)

| # | Verify or fix | How | Tier |
|---|---|---|---|
| 6.1 | POPS mapping on cgbase | Read the lowering (lineage: Belobug 522d2bc); a card test with overlapping triangles and a read-modify-write | T0 |
| 6.2 | SSS tile chain | Interp-vs-card on TileClassification and GatherDiffusion; indirect args within bounds (contract C3) | T2, T3 |
| 6.3 | Hair | Raster-side lead: `victory replay --pixel` on a hair texel of the cell golden frame names the draw; then per-draw pictures with `--split` | T3 |
| 7.1 | Glass reflections | Follows 5.1; no separate work until then | - |
| 8.1 | Post chain | Contracts only: exposure finite and in range, tonemap output not clipped over a threshold share, UI plane untouched by scene passes | T3 |

## 4. The speed picture

### 4.1 Series S profile: CPU-bound on our submit thread [K: lanes/resident.md cgbase]

| Where | ms a frame |
|---|---|
| Frame (steady) | 44-52 |
| Our submit thread | 41-48 |
| - refresh checks in list steps | 12.7-16.1 (about 10,100 refreshes per flush set; about 9,000 skipped cheaply) |
| - copies in card memory | 7.2-8.6 |
| - write-watch asking on that thread | 3.9-4.1 (17.6 ms over all threads: 344 askings a frame over 9.3 GB, 9.27 GB unchanged) |
| - title bytes under flights | 2.7-3.2 |
| - heap-view pass (aside) | 8.7 |
| Card | 60-72 % busy, idle 10-18 ms waiting for us |
| Title threads | wait 17.6-21.7 ms at present for our thread |

Reading: about 30 of 45 ms is noticing and moving title memory. The title needs 33 ms, so 30 fps needs the submit
thread under about 30 ms: **15 ms to find**. The card is not the limit on this profile.

Levers, ranked by expected gain per risk:

| # | Lever | Expected | Risk | First offline step |
|---|---|---|---|---|
| S-a | Ask the kernel less: the askings find nothing 99.7 % of the time. Classify why `nothing_new` could not rule a range out (diagnostic fb3661a is built). Then: one asking per flush set over merged ranges, or a guard-based dirty bit for ranges that were clean N frames | 5-10 ms | Low-medium: a missed write is a stale read | T4 scenario per skip rule; the diagnostic's two counts |
| S-b | Card copies: only 12.4 ms of real moves a frame, yet 7-9 ms of card-side copies on the thread. Batch them per submission; keep hot windows resident on the card | 3-5 ms | Low | `victory replay --timing detailed`: copies' share per submission |
| S-c | Split the submit thread in two stages in a row (FND "What is next" 1) | up to 10 ms | Medium: ordering | T4 ordering scenarios first |
| S-d | Fewer refresh ranges: 21,470 a frame; declare-once and table plans already exist, measure what is left | 2-5 ms | Low | copystat by range origin |

Do not start S-c before T4 exists. Every memory-speed change so far was verified only by game runs.

### 4.2 Series X profile: GPU-bound because the card is over budget [K: lanes/resident.md "VRAM spill", lanes/port.md 1]

| Fact | Value |
|---|---|
| Steady frame / GPU | 115.5 ms / 80.5 ms (cg31) |
| Card memory in use / budget | 16,123 / 14,924 MB |
| Shared PC memory used by the card | 11,480 MB |
| Host textures | 10.0 GB (7.2 GB title-filled in 19,438 copies; 2.8 GB targets) |
| Host copies of title memory | 6.5 GB (1.26 GB on the card; 5.5 GB of 4 MiB windows in PC memory) |
| Texture passes refused for room | 721 |

Reading: the console has 16 GB for everything; we hold its textures plus copies of its memory plus our targets on
a 16 GB card. The GPU time is mostly bus reads of spilled data [I: rxpci 4-7 GB/s in the judge lines].

| # | Lever | State |
|---|---|---|
| X-a | Residency priority: targets and buffers high, texture-only blocks low | built (07febff), A/B queued |
| X-b | Hold the total under a share of the budget by letting idle texture copies go | built (ab356a7), parked |
| X-c | Windows on the card by heat (VICTORY_CARD_WINDOWS_MB), only together with X-b | switch exists |
| X-d | Texture staging and upload buffers "made so far" 13.7 GB + 7.4 GB: audit what stays alive | not started |

Verdict rule: Series X speed work is memory accounting until dedicated use is under budget. Series S is the profile
on which 30 fps is reachable first; say so in MILESTONES and score both profiles, but drive speed on S.

### 4.3 Speed verification
- GPU side: `victory replay --timing detailed --loops 5`, median, per pipeline, against the baseline commit. This is
  deterministic enough to be a gate (T3).
- CPU side: there is no offline measure (missing item 5). Until T4 carries timing, a speed claim needs a same-day
  A/A pair [K rule: ARCH_V2 P8].

## 5. The verification ladder

### 5.1 The rungs

| Tier | Question | Runs on | Time | Oracle | Exists? |
|---|---|---|---|---|---|
| T0 | Does it build; do unit and card tests pass | laptop (Linux crates), PC (victory-gpu suite, WARP + card) | minutes | tests | yes |
| T1 | Does every title program still translate and validate; what changed | laptop | 60-80 s fast, 7 min full | validator; baseline per base; wave-64 control | yes (fixed today) |
| T2 | Does a translated program compute what the console computes | laptop CPU (interp), laptop 4070 or PC card (replay) | seconds per dispatch | `wave_interp` | partly: capsules only, no images |
| T3 | Does a whole recorded frame still render the same, pass by pass; do stage contracts hold; what does it cost on the card | PC card, game not running | 2-5 min per golden frame | baseline commit + A/A mask; contracts; debug layer | tools yes, harness no, goldens no |
| T4 | Is title memory coherent with card memory under writes, remaps and aliases | PC (WARP + card), no game | minutes | byte-exact expected values | NO |
| T5 | Is nothing getting worse over hours | laptop farm, nightly | hours | T2 at scale; T1 full corpus | partly (farm) |
| T6 | Does the game agree | PC, one batch | one run + A/A | judge, scorecard, a human look next to the video | yes |

A commit climbs only as far as it can affect: a translator change needs T0-T3; a memory change T0, T3 (timing), T4;
a harness change T0. T6 confirms batches, never single commits.
Note (lead, 11-27): T3 replays with the BASE replay tool and only takes the candidate's translations, and a replay has no title CPU, so host memory-path changes (watch, guards, write-combine, fills, submits) never run in T3: T3 gives them neither correctness nor timing evidence. Their offline gate is T4 (a scenario per changed mechanism); their picture check is the warm game run's shots against the reference run (T6).

### 5.2 How the existing pieces combine

```
corpus (25,889 containers) --T1--> emitted DXIL hashes, forms, validator   (laptop)
                                        |
golden recording (frame.bin, contents, deltas)                              (PC, recorded once per scene/profile)
   |-- replay --retranslate --> shaders of THIS commit
   |-- replay --compare --shaders A --shaders-b B --> picture + timing diff          T3 regression
   |-- replay --images --raw --> per-pass textures/buffers --> contracts, per-pass diff vs baseline with A/A mask
   |-- replay --flow / --listing --> pass ledger (which pipelines ran, with what form) joined with atlas roles
   |-- replay --debug-layer, --check-written, --upcopies --> invariants
   '-- EXPORT one dispatch (container, bindings, inputs, outputs) --> capsule --> wave_interp diff           T2
synthetic title (tests/fixtures/hle-probe) --> the real layer (watch, shadow, land, queue) --> bytes         T4
```

### 5.3 What each new piece must do

**T3 harness (`replay_gate`)**: one command, per golden frame:
1. `--retranslate` with this commit; fail if a pipeline no longer translates.
2. A/B against the baseline's shader folder with `--compare`; record picture difference and per-pipeline timing.
3. `--images` for both; diff per texture outside the frame's A/A mask; map each texture to its writing pass and the
   atlas role; print "first divergent pass" in card order.
4. Pass ledger: per pipeline that ran, its form from `VICTORY_WAVE_WHY`, joined with left-out, refused and dropped
   lists; diff against the baseline ledger.
5. Contracts (5.4) on the dumps.
6. Verdict PASS / CHANGED (expected diff, to be signed off with the pass names) / FAIL (contract broken, new
   refusal, new approximate form on a guarded path, timing worse than the A/A spread).

**A/A mask**: replay the baseline 5 times; per texture keep the set of texels (or the tolerance) that vary; passes
named by `--diverge` are compared as sets or skipped with a printed reason. A frame whose noisy share exceeds a
limit is rejected as a golden.

**Recorder-to-capsule bridge**: for a dispatch `<list>:<command>`, write the pipeline's console container, its
bound views with addresses, the bytes each view holds before (`--until` the command before) and after. Buffers
first. This turns every compute pass of every golden frame into a T2 case, and makes the laptop farm's corpus the
frames we care about instead of what three capsules happened to hold.

**Interpreter images**: sampled and storage image ops for the formats the lighting chain uses (f10, R16F, R8,
R32_UINT, depth), point and bilinear first. Without this, T2 stops at the door of stages 4-6.

**T4 scenarios** on the existing stand-in title (tests/fixtures/hle-probe; our own code, no game data). Each is a
short program that does what the title does to memory and checks every byte:
- CPU writes a constant buffer between record and submit; the draw must see the submit-time bytes.
- A compute pass writes a buffer through a table UAV; an indirect command reads it; the CPU reads it two frames
  later (X9).
- Two views of one page; write through one, read through the other, on both sides (X3).
- Unmap and remap a page while a list that names it is in flight.
- A DirectStorage-style physical page write under a guard.
- A descriptor table store between record and submit (X4).
- A list that waits on a memory value another queue writes (X10).
Run on WARP for bytes and on the card for timing. This tier is also where S-a to S-d get their safety net and a
repeatable CPU cost.

### 5.4 Stage contracts (first set; each is a check on a golden frame's dumps)

| # | Stage | Contract |
|---|---|---|
| C1 | all | No NaN or Inf in any float target a later pass reads (per pass, first offender named) |
| C2 | 2 | Every culling/tiling count is within its buffer; every list entry indexes an existing instance or tile |
| C3 | 2, 6 | Every indirect record a consumer executes was written in this frame by its generator and needed no clamp |
| C4 | 2 | G-buffer targets are written wherever depth is nearer than far (no hole in albedo under valid depth) |
| C5 | 3, 5 | No pass reads a texture or buffer range that nothing wrote in this frame or declared as history (the replay knows writers; history buffers are listed by name once) |
| C6 | 4 | Shadow masks and tiled cascade outputs lie in [0,1]; tiles are uniform where the console's algorithm is tile-wide |
| C7 | 5 | Probe atlas and cache atlas are not all "fill"; staleness counters only rise or reset |
| C8 | 5 | With the builder off, every RT-fed input of TiledLighting holds its neutral value |
| C9 | 8 | Exposure is finite and inside the LUT's range; the tonemapped frame is not clipped beyond a set share |
| C10 | 1 | `--check-written` clean; `--upcopies` reports no undeclared piece |

C5 and C8 would have flagged the purple notes as a contract failure with the pass named, with no screenshot
scoring and no hunt.

### 5.5 Controls (each tier proves it can fail)
- T1: the wave-64 control must change translations (exists).
- T2: a deliberately wrong lowering of one opcode behind a test switch must turn verdicts to DIFF.
- T3: `--skip-shader` of one named lighting pass must produce a FAIL naming that pass.
- T4: each scenario has a "broken" mode (skip the refresh) that must fail.
A tier whose control passes is reported BLIND and counts as not run.

### 5.6 Limits to plan around
- The recorder does not record reserved resources, bundles, ray tracing, `ClearUnorderedAccessView`, or lists of
  other queues; addresses inside indirect arguments are not rewritten; builder captures hang [K: replay.md
  "Limits", fork-ray-tracing.md]. recp's notes also show `Barrier` (52 calls) unrecorded and one resource that
  died at frame start [K: ext/records/recp/capture-1/notes.txt]. A golden frame is accepted only after its
  notes.txt is read and each line is waived by name.
- A recording is 9-13 GB and replays need the card. It cannot go to the laptop (8 GB card, small data only). T3
  runs on the PC between game runs; the queue must treat it like a timing run.
- Both our cards are 32-lane NVIDIA. Card-vs-card proves nothing about wave64 semantics; only the interpreter does.
- Recording stops the title for seconds; the watchdog switch is needed.

## 6. First concrete steps (in order; 1-5 are the reply's "first 5")

1. **Record the golden set on cgbase** (the only game runs in this list): window, cell and one intro/outdoor frame,
   on Series S and on Series X, builder off. Read each notes.txt. Replay each 5 times: A/A mask, timing baseline,
   `--check-written`, `--upcopies`. Owner: port.
2. **Build `replay_gate`** (5.3) with the pass ledger and contracts C1, C3, C5, C8, C10 first; wire its verdict into
   `.gate/<sha>` beside the laptop gate; add the T3 control. Ask the user once for the D3D12 debug layer and run
   `--debug-layer` in the gate from then on. Owner: laptop (runner) + dataflow (ledger, roles) + look (diff).
3. **Bridge recorder to capsule and add image ops to `wave_interp`**. First customers: the 3 in-scene refusals
   and the approximate/wave-wide forms on paths into the lighting buffer, then the Primary and irradiance-cache
   chains. cg-paired is accepted through this, not through a game run. Owner: vrt (bridge) + lab (interp).
4. **Close the ledger for the golden frames**: every left-out, refused, dropped and approximate pass gets a named
   decision (run / neutral clear / waive). Includes 5.1 (left-out resolves), 1.1 (DefragHeap), 5.2
   (volumetrics), and the FSPX probe result. Update RENDER_MODEL's gap and unknown registers. Owner: lab + port.
5. **Build T4** on hle-probe with the seven scenarios and their broken modes; then, and only then, take speed
   levers S-a and S-b through it. In parallel the Series X memory A/B (X-a, X-b) with same-day A/A. Owner: drops.
6. Leniency debt to zero or a floor: 2.4 in the emitter, counted by T1. Owner: lab.
7. Atlas on cgbase from a golden recording (rec2shot adapter exists), for Series S and an outdoor frame; replace
   RENDER_MODEL's old-base tables. Owner: dataflow.
8. Unknowns 1, 4, 5, 6 of RENDER_MODEL by reading code and recordings (no runs). Owner: arch reviewers.

Stop or freeze while 1-5 run: new capsule captures on the old base, layerplay, frame-shot ports, scene_score
tuning, symptom lanes (purple, dark room, hair as separate hunts), builder-on game runs.

## 7. Where upstream is likely to hold fixes

Read from our local clones' logs only (ext/VIctory, cgbj, avatarmanz, darkworldhm, dexnom, belobug) and our notes.
Each needs the "has cgbase it?" check before porting; cgbase took avatarmanz at 0a43566 and predates later work.

| Area | Where to look | Why |
|---|---|---|
| Wave64 on 32 lanes: refusals, approximations | ours: local/cg-paired 3a00925, loop-exit e535b6d; darkworldhm (LimitExits, LDS flags, paired, POPS hunks) [K: lanes/lab.md 15]; VIctory PRs #162, #1381, #1784, #2347/#2967 (spilled lane masks, wave reductions); DexNom 76749ce (voxel visibility mask) | rank-3 risk; the paired form is ours and already ported offline |
| Interpolation rows, mesh I/O | DexNom/VIctory 13091f6 (pixel and mesh I/O, 16-bit packing, signature rows), e29391f (v_interp_p2_f16), Belobug 2823ba1 (half of an interpolation read on its own) | the 48 mixed-interpolation failures |
| POPS / ROV | Belobug 522d2bc; VIctory #2395 | 6.1 |
| RT builder and memory by address | avatarmanz after 0a43566 (f4cc8d8 sizes wait, adf5706 bounds, 30f46c9 fences are in); fork PRs #36, #156, #464, #46 and issues #16, #17 [K: RT_GAP]; DexNom 27c3dc9 / 0f63757 (page table), `--rt-static-bvh`, bc3cd4b (precise writes), cd94d35 (view marks) | S5; static-BVH mode is the cheap path if 5.6 allows it |
| Descriptor freshness | avatarmanz f249fe0, 9997d25, 4cb90be (PORT_DESCRIPTORS, memcpy-marked records, versioned shader store) | 1.4, 3.3 |
| Texture freshness | fxceless #1210, #1170, d4a528b (HEAP_WORKER), 619b2dc; darkworldhm PAGE_SETTLE / TABLED_REREAD; DexNom e34cb53 (sampler min_lod) | 1.4 |
| Indirect budget | DexNom 4ab20fc / PR #1510 (budget charged in record order); VIctory 07bae5d50 (count buffer, null root views) | 2.5 |
| FSPX | VIctory PR #2396 and 0b35b7f (FidelityFX paths, native programs) | 3.1 |
| Memory correctness | VIctory #2484 (straddling writes), #2462 (typed UAV formats), #2455; ae39e9c14, cb49bd188 (shadow copies in VRAM, fewer read-backs) | S1; not applicable as code today (different paths), re-check on a matching T4 failure |
| Residency and speed on NVIDIA | codec-d/cool_fox itself (18bdf79, ab75ac3 and what follows): the only fork tuned on NVIDIA with a memory budget | Series X; track it daily |
| Verification ideas | VIctory's ISA census test across every opcode table; fork test PRs for wave32 joins | cheap T0/T1 additions |

## 8. What this plan does not claim
- The pass tables behind it are old-base, Series X, one indoor frame. Step 7 replaces them.
- No estimate here was measured on cgbase beyond the lane numbers quoted. The 15 ms on Series S is a target, not a
  forecast.
- Whether the title falls back after FSPX refusals, and whether static-only ray tracing is possible, can each
  reorder stages S3 and S5 when answered.
