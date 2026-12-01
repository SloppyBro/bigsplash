# PLAN (lead). 2026-11-30 09:10, after a pause to take stock. Replaces the streams list in PRIORITIES.md.

Goal (standing): complete correctness, consistency with the console build, a reasonably fast run. Symptoms are
indicators (SCORECARD.md); a change that introduces a symptom does not ship until explained.
Way of working: at most 3 workers; one item each; changes land in BUNDLED play builds (one gate set + smokes per
bundle, not per fix); proven fixes become defaults; every bundle gets a short "what you'll see" note for the user.

## Where we are
Play build: play-rt8 (a0c60baa). RT correct in structure; runs 45 ms rendered on the menu save with FG on (~44 shown),
48-61 ms on the user save with FG off. Rainbow face rare (rebind), boat gap ~1 s, no RT-less overbright runs.

## Areas (status -> next)

## Next play build: play-rt9 = one bundle
play-rt8 + H5 picks (QoL/correctness) + switch defaults/cleanup + whichever of these pass by then: builder fix (A),
MAP_ASYNC fix (C). One gate set (T1/T3/T4) + smokes (menu FG on/off, user save to the boat) + matched-shot brightness,
rainbow and gap checks. Anything not ready waits for play-rt10; no per-fix builds for the user.

## Update 11-30 14:30
- A: builder garbage FIXED by VNV #718 BVH_SIZE_ANSWER (-70 % builder faults, ~25 fps rendered on the user save).
- play-rt9 = play-rt8 + H5 (minus foxhound 39e33eb small-UAV copies: caused magenta/teal/yellow faces 4/6 runs,
  0/2 without; confirming x2) + SIZE_ANSWER + list trail. cg-defaults NOT in (slower; lane finding which setting).
- C: MAP_ASYNC parked (no gain over MAP_FAST, stable now). E: H5 done. G: inventory done, defaults pending.
- New, running: golden frames gs2_counsel/boat/bridge (T3 coverage for faces, water, cuts).
- Next upstream batch H6 (after play-rt9): VNV #3931 (bindless refresh order: proper fix for the small-UAV faces),
  #3918 (no gray flicker in cutscenes with FG), VIctory #3877, miranda KEEP_CARD_WRITES (rainbow candidate),
  CPU picks (VIctory #3879/#3878, VNV #3943, mandy texture queue -1.2 ms / heap spans -1.6 ms).

## Order of work (workers)
Now: play-rt9 bisect + ship | switch-defaults diagnosis | golden frames.
Then: F RESOLUTION + SERIES X (next big item) -> H6 upstream batch -> D translator VFX shader -> B RT speed
re-measure on play-rt9 (it is now ~25 fps rendered: new baseline) -> office flicker / brightness outliers.
LATER (not before F): Kelvaroq memory model, Vulkan feasibility (mandy), hardware DXR.

## Update 11-30 19:00 (lead review)
Play build: play-rt10 9a94ffc3 (faces + shirt clean). Done today: A1 builder garbage (SIZE_ANSWER), H5, face fix, switch defaults, Series X fits at 960p->1440p (sxU1 user save 46.1 ms/f, prep 23.4 gpu 6.1).
Now (3 workers): F res10 = Series X play build on play-rt10 (+ smear: FSR reactive / T&C masks dropped by our DLSS mapping); S CPU prep (prove it is the limiter first; per-frame frame-time stats: p50/p95/p99, 1% low); H6 upstream (VNV main 15:27: light atlas, shadow rays, loops, dword bits, copies; #3931/#3918; foxhound HOST_FLOAT, ocean readback).
Then: play-rt11 = H6 + CPU (S and X launchers) -> 4K memory fit (foxhound placement ideas) -> D translator LDS -> B RT speed (mirror-buffer idea) -> office flicker if H6's light-atlas fix doesn't cover it.
Gaps found in the review (lead): (1) zero-data symptom class (dark faces, blotchy indoor clothes, dark wall patch) never re-checked after SIZE_ANSWER + CARD_WRITES_KEPT: re-check on play-rt10 frames + one long reference-sequence run past the boat (offline sheets vs console stills). (2) No "read before any write" meter: a systemic counter for the zero-data class. (3) Series X RT misses (scorecard) not re-verified on X runs. (4) Golden frames blind to the memory path: parked (re-record steps in lanes/goldens.md). (5) Backup: big-splash main is play-rt8; push play-rt10 + docs. (6) Disk ~68 GB free; old frames + play-rt8 recordings are the cleanup candidates.
LATER unchanged: Kelvaroq memory model, Vulkan (mandy, VKtory), hardware DXR (VNV #3706 now merged).

## Update 11-30 23:45 (user)
Dropped for now: Series X indoor brightness (user checks the office himself), 4K memory fit (may not need 4K).
Focus: STUTTER, SPEED, FLICKER, in as few efforts as possible:
 1. Stutter/correctness of memory (running: unbacked pages after load; then texture bursts = whole-texture re-sends).
 2. Speed + flicker of RT (steady-scene walker cost; office/indoor flicker = RT/coherence; cut spikes).
Faces proof worker finishes its 2 runs, then stops.
After that, three experiments, ranked by the measured bottleneck (lead assessment 23:45):
 A. Memory model (largest: CPU refresh ~15 of 31 ms/f on the submit thread, hashing 350-400 MB/f in bursts, the zero-data class). D3D12 can do it (OpenExistingHeapFromAddress / placed buffers; VNV #3962 uses it). Experiment: software dirty bits + GPU-owned data with lazy readback on one memory class, measure refresh ms and p99.
 B. Hardware RT (walkers ~40 % of card time in steady scenes, cut spikes = ray count x per-ray cost). VNV #3706 merged (DXR 1.1 BLAS from XboxBvhBuilder, RayQuery). Experiment: port behind a switch, measure card ms + picture vs our emulated RT (flicker risk: VNV turns off unified copy-back under HW RT).
 C. Vulkan: an enabler (BDA pointers, memory import), not a fix by itself; D3D12 covers A and B. Only if A/B hit a D3D12 wall. Not now.
- 11-30 01:00 Experiment B (hardware RT) verdict: NOT NOW. Ceiling (RT work off, hwoffa1/b1): 34.6/35.7 ms/f vs 42.9/43.6, p99 74/82 vs 114/116 -> HW RT gains at most -8 ms/f, -37 ms p99; with RT gone the frame waits on CPU prep (23-24 ms). Cut spike mostly not RT. VNV #3706 = 14k lines, 56 conflict hunks, replaces our builder, uses 3 band-aids (fake triangles, forced misses, budget-hidden instances), and upstream #4323 device removal on our exact card/driver. Revisit when #4323 is fixed, with the faithful design in lanes/hwrt.md. => the memory model (A) is THE bottleneck; RT stream = flicker root cause + walker per-step cost (mirror buffer).

## Update 11-30 23:50 (user)
TARGET: Series X profile (960p -> 1440p) at a STABLE 30 fps rendered (user: "just getting it to stable 30 fps and it's perfect"). Measure every speed change on the X launcher env, p99/1% low included. Band-aid removal (PRELUDE_UPLOADS=again etc.) = lower priority.
PRIORITY: Series X reads indoor scenes too bright (office ~1.8-2x console in every X run; S ~1.0): root-cause fix.

## Plan 12-01 00:00 (lead step-back): target Series X stable 30 fps + correctness
Where X stands (p11sx1/sxfg1, user save): 48.5-49.5 ms/f rendered, p50 39, p99 143-154, 9-11 % of frames >100 ms. GPU lightly loaded (~126 W, ~9 ms/f). Stage times: prep 23 (refresh ~15), settle ~9 (waiting for the card so the CPU can see card writes), back ~4 (copy-back), watch ~6, moves ~6. RT-off ceiling only -8 ms/f.
Biggest lever = the unified-memory emulation: refresh + settle + back ~= 28 ms/f of serial work the console doesn't do.
Streams (max 3 workers):
 1. MEMORY/CPU (speed + stutter, main): size refresh per class (running) -> VNV #3838 copy-back by memory class (merged upstream: GPU writes the title never reads stay on the card; attacks settle+back) -> partial texture uploads (only changed mips/pages; the ~1/3 whole re-sends) -> written-page marks (#4173) for compares -> builder post-load bug (v10 check, running). Judge each on the X env: prep/settle/back ms, p99, >100 ms count.
 2. RT/GI CORRECTNESS (one stream): office/indoor flicker + dark cafe wall (running, candidate rtc11) + Series X too-bright office (running) -> merge into one worker after the current runs.
 3. BUNDLE + TOOLS (rotating): play-rt12 when 1/2 land; port VNV #4202 per-pass card time + memory by holder (needed to judge 1 and 2); upstream harvest.
Later: walker per-step cost (mirror buffer, ~3-5 ms) if X is still above 33 ms after 1; band-aid removal (PRELUDE_UPLOADS=again, walker rebind, XMEM_RT_LOW reach limit); hardware RT when upstream #4323 is fixed.
- 12-01 00:20 (user): re-check hardware RT once X has real RT structures (xbright fix). Decision input: X RT cost = X with RT (fixed) vs X RT-off ceiling, user save. If RT > ~10 ms/f on X, re-open HW RT (faithful design in lanes/hwrt.md; still gated by VNV #4323 on our card) vs the walker mirror buffer.
- 12-01 00:50 lead queued sxoff (play-rt11x, X, RT work off: BVH_BUILDER=0 BVH_MISS=1) = X RT ceiling for the HW RT re-check, vs xbxc1 52.4 ms/f.
- 12-01 02:00 X numbers (play-rt11x, user save, FG off): RT on xbxc1 52.4 ms/f; RT work off sxoff1 40.8 ms/f (p50 32.2, p99 118, >100 ms 52 vs ~114-138) => RT costs ~11.6 ms/f on X (> the 10 ms threshold) -> hardware RT RE-OPENED as a candidate (faithful design lanes/hwrt.md; gated by VNV #4323) alongside the walker mirror buffer (~25-45 % of walker time). Profiler (local/prof 0e12d532, VICTORY_PROFILE=1, ~0.4 ms/f): card BUSY ~42.7 ms/f on X with RT (97 % of per-pass sum 41.3), indirect dispatches 16.4, top passes 6d7fe 3.34 / f22a76 (walker) 3.29; card memory 13978/14963 MB, ours 11290 of which 2241 MB free inside our texture blocks. CORRECTION: the judge's "gpu" stage is the submit thread's wait, not card time; the card is NOT lightly loaded on X with RT (126 W = latency-bound, not idle).
=> Stable 30 on X needs BOTH: CPU memory work (prep 23 ms) AND RT walker cost (~11.6 ms). Next RT-speed item: decide HW RT (faithful) vs mirror buffer with the profiler's per-pass data.
- 12-01 02:20 RT-speed decision (lanes/hwrt.md 12-01): X walkers 9.7 ms/f median of 38.2 busy (builder <=0.9); spikes are walkers (after load f22a 13-82 ms/f; cut 85-100 of 116). (a) faithful HW RT ~42-46 ms/f, 8-12 days, high risk, parked until VNV #4337 merged + #4323 closed + >=1 GB free card memory. (b) CHOSEN: builder-update root cause (after-load spike) then mirror buffer (~48-50 ms/f, 4-6 days). No RT path alone reaches 33: CPU memory stream required.

## Update 12-01 09:30 (user: "be more effective")
Ship over diagnose. Every run must decide something; no 4th candidate without a written hypothesis that the last run supported.
Next ship: play-rt13 = play-rt12 + sampler fix bb8e487b + boat-fill b208d4dd + land-order c8ad9aa3 + CBV_RUN 2b6c1cc1 (only once its 2 T3 textures are explained). One assembly + one smoke set, then all 3 launchers.
Then one decisive step each: RT (rlw verdict -> fix or stop), lighting (rtwm verdict -> fix or park), memory (guard fix). 2 workers default.
- 12-01 09:40 lighting PARKED into the RT stream: flicker energy enters via walker f22a76fc (cache equal, FinalGather 3x in flicker); the walker's bad data (2x/3x addresses; title descriptor has base 0 + absolute pointers -> host address mapping suspect) is the RT lane's mechanism. One RT worker after rlw covers stutter + flicker; judge both. Lighting tooling done (IEEE from containers, replay defaults).
