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
