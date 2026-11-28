# PRIORITIES (lead). Updated 2026-11-27 23:55. History: archive/PRIORITIES_until_11-27.md.

## The direction
Faithful Xbox-like picture first (user, 11-27 21:10: "performance is good enough, get the visuals straight").
Plan by SYSTEM, not by symptom (memory: no-hyperfocus): find the mechanism, prove it offline, fix it, confirm in game.
Keep upstream flowing in; keep the play build at the best verified commit (smoke start before it moves).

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
