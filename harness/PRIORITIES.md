# PRIORITIES (lead). Updated 2026-11-27 23:55. History: archive/PRIORITIES_until_11-27.md.

## The direction
Faithful Xbox-like picture first (user, 11-27 21:10: "performance is good enough, get the visuals straight").
Plan by SYSTEM, not by symptom (memory: no-hyperfocus): find the mechanism, prove it offline, fix it, confirm in game.
Keep upstream flowing in; keep the play build at the best verified commit (smoke start before it moves).

## QUEUE 11-28 night (lead). 3 lanes in parallel share the one GPU; more would only queue.
In flight: rt2 = VIctory-NVIDIA #1041 (title pools above 128 GiB read 0; our base has the same 128 GiB directory) check + port + A/B; dof = up-copy ranges over the focus state (0x1d6fde850/870) + narrow fix; night = VRAM test (play-rt2 + batch 1, slot eviction + trimmer on/off), batch 2 (uppicks + water), banding controls on a quiet PC.
Done 11-29 02:45: H2 merged, cgbase ffbb7d79 -> 70b2c623 (sampler order: window/door glass see-through instead of orange glow 2/2; LDS clouds fix: 5-8 clear-sky squares -> 0 in 3/3; smoke 35.1 ms/f). H3 local/cg-h3 ebad0efd: T3 change being bisected (harvest3).
Done 11-29 07:30: H3+H4 merged (cgbase a0d4895d), B2 merged (cgbase b086a69f; uppicks +0.48 ms intro accepted). play-rt3 89627396 (on a0d4895d) passed 3 smokes, now in PLAY_GTA6_RT.cmd. DOF: 3/3 sharp on a0d4895d, controls pending. VRAM: cg-sampled not for play (see LEAD_BACKLOG).
Next, in order: 1) play-rt3 for the user = base (b1+b2) + DLSS + RT + arenas + #1041 + DOF fix + eviction if it fits (3 smokes incl. user save). 2) RT upstream batch: #1062 (arena writes told to the journal: RT CPU), #1124 (pipeline waits stop on a stalled frame), #1005 (>65,535-group indirect on NVIDIA), #1121 (stacks at a title kill), one gate. 3) Shade input 0x1dd66ffe0 (zero in cool runs) if #1041 doesn't explain the light. 4) batch 3: 1440p output + gathers. 5) #1014 (+16% claim, 609 lines). 6) GPU detile if eviction is not enough for VRAM. 7) black heads (likely #1041). 8) banding only if it reproduces.
FPS + MEMORY track (after items 1-2, as lanes free up; design: UMA_PLAN.md): 9) census run (VICTORY_CENSUS exists) on the RT build; 10) read-only title buffers in GPU upload heaps (VIctory PR 3102: 256 MiB read 0.38 vs 11.7 ms; our 4080 has ReBAR); 11) lazy copy-back (VIctory PR 3118: GPU-written pages land at the CPU's first touch; after the copy-back bugs are understood); 12) kelvaroq 0063 direct constant fills (CBVs over title memory; claims ~100 MB -> <8 MB copied per frame); 13) S-fg Reflex sleep growth (FG costs ~30 ms), S-heap (foxhound heap sync). Tooling when idle: T-flip, T-multiframe, T-places (gs2_boat).

## PLAN 11-28 evening (lead; 2 lanes + lead; GPU queue is the limit)
Lane rt (ray tracing): A1 arena fix verdict (arroom x2 + user save) -> A2 play build `play-rt2` = cgbase + dlss + cg-rt + cg-arenas (2 smokes + user save) -> PLAY_GTA6_RT.cmd -> A3 window-scene warm light: does the arena fix restore it? else GI chain interp vs card (cggi2).
Lane fix (picture + upstream + memory), merged in BATCHES, one gate + smokes per batch:
  B1 low-risk (default-off or test-only or tiny): cg-codetable, cg-dgcf (LOD slot), cg-slotevict (off), cg-wstrim (off), cg-witness (tests), arena fix (1)+(3) -> one T1, T3 (pre-check skips unchanged frames), T4, 1 smoke + 1 RT-env smoke.
  B2 translator, card-tested: cg-uppicks (4 VIctory picks), cg-water (+ fxceless 368967f8 as reference) -> card tests, T3, smoke, boat A/B (boatb/boatw).
  B3 risky: cg-gather (695 programs; T3 diffs reviewed), 1440p output (dgcf VICTORY_OUTPUT) -> separate smokes.
V-dof (NEXT picture item after A2): cutscene "smudge" = focus on the BACKGROUND (wall sharp), subjects blurred (user correction); reversed-Z: a zero/missing focus depth = far plane (user screenshot 19:17, arroomus, police-station cutscene); comes and goes. Hypothesis: DOF focus distance from a GPU depth read-back arriving late/stale (same class as the banding latch). Test: console video same shots; find the DOF passes and the focus source; A/B with VICTORY_RELAY=1 + VICTORY_SKIP_WC_BACK=0.
T-quiet (11-28 21:30): the user had a browser open ~19:30-21:30 during runs; timing/VRAM numbers from then are approximate. Add to vg6_run (port-owned, via the fix lane) a run-start line listing processes with >500 MB working set or GPU use, so background load is visible per run.
Parked: banding (stopped reproducing; resume only if it shows again), memory census/trimmer A/B (after B1), RT perf, trustno1 mouse+keyboard.
Rules: one report per verdict, <=5 lines; runs use VG6_STOP_AT; p1 only for the current lane item.

## NOW (in order)
- 11-28 13:40 (user): VRAM fit + memory (UMA) is a MAIN effort now, owned by lab: memXL runs, slot-eviction port, harness/UMA_PLAN.md. Banding (port) and RT (vrt) stay first on the GPU.
1. Ray tracing (vrt + lab). Builder on runs (rt1). Next: cgrt1 capture -> builder output interp vs card per stage ->
   CPU traversal vs brute-force rays -> an RT golden frame -> in-game A/B. Then cost: which of the 392 builder
   dispatches/frame are per-frame refits vs one-time work. Merge into cgbase only after the offline checks.
2. GIF banding latch (port + look). 4 runs with the slot/pipeline hook (09082fe5 x2 on a warm cache, tip x2),
   judged by latch_detect.py. Suspects: fallback 1-descriptor heap, stand-in pipeline, cold cache.
3. Play build: local/play-next (cgbase + DLSS SR) smoke, then move local/play. Includes the face fix + speed stack.
4. Cube-array fix (lab): smoke + debug-layer pair, then merge; slot_types proof on the next gs2_cell recording.
5. Tooling gaps found today (lead backlog T-*): record the async compute queue, record host descriptor state,
   short multi-frame recordings, an orphan-process reaper, a golden frame from the user's boat save.
6. Low priority: FG cost (dlss: Reflex sleep twin runs), thread-group counter fix (lab, cg-ticket ladder),
   foxhound heap-sync set (drops), peppa cg-pp batch, kelvaroq UMA design study (U25).

## Decided (don't reopen without new evidence)
- RT_NO_HITS interim: no effect (the resolves already get zero groups with no BVH); parked.
- cg-deser (#3586): parked; rebuilt programs do not translate and the title loses its fallback (sharp 8.3).
- VICTORY_REFLEX_SLEEP=0: worse (82.4 ms/f); not in BEST.
- 10-bit composite: not needed (the title dithers to 8 bits itself).
- Banding is NOT: the dither shader, LUT point sampling, late uploads, descriptor TYPE mismatches, 609331b5, show-after flips (latchsa 1/3 latched, 11-28), E5 stand-in (latchE 1/4). CAUSE AREA FOUND 11-28 12:30: complete copy-back (VICTORY_RELAY=1 + SKIP_WC_BACK=0) gives 0/3 latched (p~1.6% by chance); in latched runs the LUT blend chain stops (title CPU decides). Cost as-is +15-30 ms/f: split the switches, then a narrow fix.
- Compute implicit LOD: the LOD-0 shortcut stays (L12). LOOP_EXIT_LIMIT / avatarmanz #82 stay off. PAIRED_FIRST DEFAULT ON (decided 11-28 11:40: hit allocator 3703 = interp; RT A/B window gap 22.3 -> 17.4; the common room black without it, lit with it; builder-off cost +1.7% T3). Builder-on cost +19 ms/f (gpu 13.9 -> 42.0): vrt to explain.
- DLSS SR is the play default (5 ms faster, no worse); FG stays off until its cost is within +-3 ms of SR-only.
- T3 is blind to host-side changes; their gate is T4 + game runs.
- Legacy MAD/MAC stay UNFUSED (lab 11-28: console VALU = RDNA1 set, AMD XML marks only V_FMA as fused; VIctory #284/#1554 not taken; denormal-flush half untested). Decoder = AMD IsaDecoder on names, lengths, operands, modifiers (T0 isa_oracle).
- V-glow (user 23:19): cell windows / door window glow orange with BLOCKY, fuzzy patches (low-res light or a stale low-mip sample through the frosted glass); shots ext/shots/sheets/user_window_glow_2319a/2320b.png, play-rt build. V-blackwall: the back wall of the cell between bunk and partition near-black while side walls are lit (user_near_blur_2320c.png). V-near: a huge blurred bright smear when the camera is inside/near the top bunk (same shot): likely camera collision + near DOF; check against the console before treating it as a bug.
- DIRECTION 11-28 23:35 (user): do NOT chase the banding itself; focus on overall correctness, upstream, what we see: fit VRAM, RT working properly, memory fine, all rendering proper. The banding may fall out of those. Latches are side observations only.
- VRAM VERDICT 11-29 00:05 (night lane, rt3on/off): slot eviction frees 0 textures / 0 MB (~15,800 of 18-19k idle textures are held by other descriptor slots); card 15.3-15.4 GB on vs 15.0 off. NEXT for VRAM fit: skornuta memory-stack bindless usage feedback (0009-0012: shaders mark the textures they read, so slot-held idle textures can be evicted; VIctory #1074 VICTORY_SAMPLED_MARKS is the same idea) and/or GPU detile (0003). Needs its own T3 (emitter change).
