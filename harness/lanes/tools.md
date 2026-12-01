# lane tools (12-01): a release-build profiler (card time per pass, card memory by holder)
Branch local/prof (worktree ext/wt-prof, CARGO_TARGET_DIR ext/wt-prof/target) off local/play-rt11x 4e80e589.

## Why
The judge has stage times (prep/gpu/settle/back) and a per-frame time line, but no card time per pass and no memory
by holder. The diagnostics builds' VICTORY_GPU_TIMING sends each list alone (serialized; ~10x the real frame per
VIctory-NVIDIA #1846's own note), so its numbers are not the frame's.

## Prior art (12-01; read as data, nothing run)
| where | switch, state | approach | overhead / accuracy limits |
|---|---|---|---|
| ours (CGBJ base) | VICTORY_GPU_TIMING (diag) | each list submitted alone, stamp per noted command | serializes: inflated; diag only |
| ours | VICTORY_CARD_SPANS / stamps.rs (diag) | stamps around submissions for the timeline | per submission only, no pass names |
| ours | card clock line (all builds) | fence waits: "nothing of ours queued" per frame | busy %, not by pass |
| VIctory-NVIDIA #1846 (merged) | VICTORY_GPU_TIMES (diag) | stamp per noted command, submissions batched, sums by pipeline | diag builds; needs DRED notes |
| VIctory-NVIDIA main aea3bd82 (#1626) + #3080/#4228/#3671 (open) | VICTORY_CARD_METER (=on by default there), _PIPELINES | 2 stamps + resolve per list (ring 32k pairs, read 1 s later, global mutex per begin/end); optional pair per pipeline change; table per 256 frames | per-list kinds only by default; per-pipeline mode resolves at every pipeline change; stale-slot labels (#3671) |
| VIctory-NVIDIA PR #4202 (open, 11-30) | VICTORY_CARD_TIME (release) | stamp per command of note in 1 frame of 60, per-list heap, kinds + top-16 pipelines; card memory by holder every 10 s; VICTORY_PROFILE sampler in release | sampled (few frames per 5 s window at 20 fps); per-list 32 KB heap+readback each; overlap smears neighbours |
| oberon_miranda 2b1bd2d (11-28) | VICTORY_GPU_SHADERS (all builds) | stamp before every draw/dispatch/indirect + our placed copies, 256-stamp chunks of one 1M heap, resolve at close, read at reset; per shader set in the frame line | every frame; 2-3 mutexes per stamp (pool + names); reports 42 ms/f in ~1,140 pipelines in the cell block, no overhead figure |
| oberon_miranda e3d4bd0 | VICTORY_GPU_SPLIT | premade single-stamp lists between submission parts (steps/prelude/title/compare) | coarse, cheap |
| foxhound, mandy (LEONIDA_*), VIctory | GPU_TIMING only | serialized | as ours |

Chosen: miranda's chunked per-list stamps (fits this base: HostList, reset-time read) + #4202's kinds of command and
memory-by-holder idea, with fewer locks (heap cached per recording, pool lock once per 256 stamps, a name lock once per
pipeline per recording) and every frame by default (VICTORY_PROFILE_EVERY=n samples). Accuracy limit (all of them):
a stamp is written when the card reaches it while earlier work may still run, so a pass = "from its command to the
next command of note"; the sum is the title lists' card time, not each pass's own work. Time outside title lists
(preludes, compares, gaps) is not in the sum: compare with the clock line's busy time.

## What landed (local/prof)
- 22e47fdb: VICTORY_PROFILE CPU sampler in release builds (port of #4202 40168c12).
- 8d85ec51 + d8b5d838 + 0e12d532 (tip): host/prof.rs, VICTORY_PROFILE=1 (off by default). Every 5 s with the frame-time line:
  `card profile (VICTORY_PROFILE) per frame ...: X ms in the stretches of N title lists ...; by kind: ...`,
  `... the passes that took the card longest per frame (K shader sets): ms xcalls kind name | ...` (top 16),
  `card memory by holder (VICTORY_PROFILE): ...` (host textures fills/targets, tile heaps, title-memory copies + hashes,
  windows, mapped windows, free texture blocks, the profile's 16 MB; not counted by us = in use - ours).
  VICTORY_PROFILE is also a live switch (VICTORY_LIVE_AT=f..:VICTORY_PROFILE=0;...): overhead A/B inside one run.
  Memory approximation: with VICTORY_CARD_ALL=1 / VICTORY_WINDOWS_OWN=1 some "copies"/"windows" bytes are PC memory.
- vg6_judge.py (old copy archive/old_versions/vg6_judge.py.old.*prof): PROF lines after SCORE: card ms/f by kind vs
  gpu stage and clock-line busy, top 10 passes, memory by holder at peak use.

## Validation (12-01)
- Gates: 8d85ec51 T1 PASS, T4 PASS; tip 0e12d532 (adds the name set + live switch) T1 PASS, T4 PASS, T3 queued
  (rgate-0e12d532; the 8d85 rgate was stopped as superseded).
- profxc1 (0e12d532, X 1706x960->1440p, user save, FG off, xbxc1's env + VICTORY_PROFILE=1 + live A/B every 200 frames
  f1900-f5900): 51.0 ms/f whole run vs xbxc1 52.4 (cross-run, within noise).
  - Overhead, in-run A/B (judge LIVE lines): median ms/f on 47.6 vs off 47.2 (+0.4); before the load stall
    (seg2-5) on 34.0/34.3 vs off 33.4/34.1 (+0.4). Segment means swing +-5 ms between neighbours (scene), so the
    mean A/B (50.4 vs 54.8; B has the world+118 s 124 ms/f stall) does not resolve 1 ms. Verdict: ~0.4 ms/f, under the
    1 ms bar: fit to leave on for judged runs.
  - Sum check: stretches 41.3 ms/f (= first stamp to end 41.3; 101 title lists/f, 0 stamps left out) vs the clock
    line's card busy ~42.7 of 51.0 ms/f (97%). The judge's "gpu" stage (10.9) is the submitting thread's wait, not card
    time: it is not the number to compare.
  - By kind: indirect dispatches 16.4, dispatches 9.5, indirect draws 9.2, mesh 2.6, draws 1.5, our argument clamps
    1.5, indexed 0.3, clears 0.2, copies 0.1, placed copies 0.07 ms/f. Top: compute 6d7fe7745ab9c6d8 3.34 ms (x3),
    compute f22a76fcb967ee59 3.29 ms (x1 indirect), compute b58eb3ca6ee46427 1.36 ms; the top 10 = 12.7 ms.
  - Memory (peak): card 13978 of 14963 MB; ours 11290 (textures 5491: fills 3518 / targets 1973; tiles 768; title
    copies 1220; windows 1553; free in texture blocks 2241 of 5760 blocks); not ours 2687; PC shared 14372 (staging 3072).
    Note: 2.2 GB of the card sits free inside our texture blocks while the card is at 93 % of its budget.
- Tool note: runq_stop.sh does not match swsmoke labels by the plain label; `runq_stop.sh 'swsmoke\\\\ <label>'` (four backslashes) did.
