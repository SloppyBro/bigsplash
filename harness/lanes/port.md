# port lane (picture correctness, play build, upstream) — updated 2026-11-28 00:30

## 11-28 15:40
- cg-viewpad (lab, VIctyx 244afe77 placed-view padding) fast-forwarded into cgbase: local/cgbase = bc94e6da. The merged
  build IS the smoked one (psmoke_bc94e6d PASS 37.5 ms/f, devlost 0), so no second smoke needed.
- U28 (DoubleGhosty 1440p + library store-later) on local/cg-u28 a137adc6 (from 68721d75; rebase onto bc94e6da before
  merge): T1 running. CGBASE_PLAN U28 row.
- latchcs1-3 (6e52e57b, samplers killed): SMOOTH x3 (14.4/14.4/14.3 colours/100px, 37.5/39.7/51.5 ms/f). Latch now
  0/22 since ~12:30. Option (1) running: cold rebuild of 6e52e57b in ext/coldtgt_6e52 (worktree ext/vg6-cold); first
  compare its exe hash with the 12:47 cache exe (9af2fa4e), then 3 runs on it.
- User save (0xc18d1a read 0x159c): rt1 crash 10 s after f1440 had 2,946 "no copy" pages (2,843 build dispatches);
  best1 crash ~20 s after frames with up to 3,132 no-copy pages (sum 17,339 over 40 warns); rtwd1 survived, max 164.
  Arenas 14/14/12: no difference. usersave_nobvh1/2 (play-best, BVH_BUILDER unset) queued p1.
- U28: T1 PASS (a137adc6). Rebased onto cgbase bc94e6da = fe863e48. psmoke_u28_1440 PARKED (lead: until the arena fix lands; job in .runq/parked).
- Cold build of 6e52e57b: 95 crates, exe ec6b9b93 (12:47 exe 9af2fa4e, same size; saved as ext/victory_6e52_1247.exe).
  Swapped into the exe cache for latchcold1-3 (p1); ext/latchcold.sh restores the 12:47 exe after. Then stop (lead 15:50).

## Pending (11-28 09:00)
- latchE1-4 (E5 stand-in r11g11b10, local/cg-e5 11a7e133) + its smoke; then latchlut1-3 (LUT capsules) unless E5 fixes it.
- cg-u27 (local/cg-u27 34b8afc8): T1 PASS; smoke queued. U27 row in CGBASE_PLAN.
- Series X VRAM: after lab's cg-codetable (#2143) lands, one X run with the memory-minute line, then decide on
  2eade68 (fxceless pool gate; ~700-line hand port; only gates texture blocks, while ~6.9 of X's 17.0 GB is non-texture).
- rgate-6e52e57b3save (baseline advance with signoff) queued.

## VRAM plan (lead 11-28; behind the latch work)
- After memXL1 (local/memx = cg-codetable + dlss, Series X, memory minute; locum attached by the lead) names where the
  17 GB go: port skornuta/victory-memory-stack (ext/skornuta_victory-memory-stack, AGENTS.md order/invariants) in small
  pieces: slot eviction 0006+0007 (together: 0007 fixes 0006's deadlock), allocator trim 0013, prelude pool 0020,
  budget pack 0023, compare in pieces 0024, stage/upload pool numbers (0018/0025). Our memory minute = their 0004/0005.
  Later, each with its own T3: GPU detile 0003, bindless feedback 0009-0012. Per piece: T1, X run + memory minute, smoke.

- Slot-eviction source comparison (lead 11-28, decide after memXL2): skornuta's 0006/0007 sit on the Neptune-import
  slot_evict (isolated, ~400 lines + descriptor evict/remake); trustno1's is inside the omnibus 64d4931 (44 files,
  +4,664/-952: water light, pads, menu, memory), which conflicts in 19 files on cgbase. If needed: port skornuta/Neptune
  as the spec, using trustno1's 63b902f defaults only as a reference. memXL0 (baseline) + memXL2 (VRAM_TARGET=95) queued p3.

## Results 11-28 08:10 (overnight)
- LATCH: SHOW_AFTER=0 does not prevent it (latchsa21 LATCHED f2209; 11, 31 smooth). LUT contents next: latchlut1-3
  queued (cgbase tip, capsule at f2600 of the LUT builders 0560ac64/f76d0645/c381deae/497f59fd/052a2316, before/after
  states); latch_detect picks one smooth + one latched to diff. The LUTs are built on the DRAWING queue (gs2_cell
  304:17, 304:24 ...: 33^3 f10 UAVs), in the same frame, before the grading 312:16.
- rgate-6e52e57b3 (cg-u26) CHANGED: not BC7 (T3 replays recorded card contents; the decode does not rerun). The diff =
  32 retranslated programs since the recordings (cg-mouths face network + u22 SDWA/waterfall, both signed off) +
  end-picture 1-4% same-statistics replay noise. Baseline advance queued (rgate-6e52e57b3save, gs2_* frames).
- cg-deser (#3586) c7c5bf8 smoke: picture broken (sharp 8.3 vs ~1000, real_k16 0.05, gpu 0.3 ms): 1,240 rebuilt
  compute programs parse but most do not translate ("an address not from a root parameter" / "two computed terms"):
  the rebuilt FSPX lacks what the title's own containers carry, and the title stops falling back to its plain
  creation. PARKED (not merged).
- psmokeX11 (Series X, BEST env, DLSS q, no FG/RT): world f1150, steady 65.2 ms/f (69.7 avg), gpu 28.4, VRAM 17.0 GB
  of a ~15 GB budget (over: spills to shared). psmoke_reflex01 82.4 ms/f: REFLEX_SLEEP=0 NOT added.
- gs2_window baseline advanced (02:43) -> gs_window/capture-1 deleted; the old gs_* set is gone. C: 147 GB free.

## Results 11-28 02:35
- LATCH: latchold11 LATCHED f1978, latchold21 f2026, latchw11 SMOOTH, latchw21 LATCHED f2127 (tip still latches).
  latchw11 vs latchw21: 6318f669's bindings IDENTICAL (one pipeline object, no drops, no fallback heap, all 40
  slots of both tables same views/dims/formats, DIFFERS ~2.5% in both). Only pending show-after flips differ
  (smooth 30-140 vs latched 0-20 from f2100). Not a binding-level fault: next = LUT contents or SHOW_AFTER=0 (lead picks).
- cg-u26 merged (6e52e57b; smoke PASS 35.6 ms/f). cubearray merged (502a82cc). memory minute line (ed85aacc).
- cg-deser (#3586) SMOKE FAIL: 483 deserialized compute shaders "an FSPX resource of an unknown root type"; the title
  no longer falls back to plain creation -> 3,257 drops/frame. Not merged; plan: refuse when the rebuilt container
  does not parse (+ keep 0x1c8 refused), then port VIctory's FSPX root-type support.
- gs2_window recorded (609331b5, whole, capsule closed, window scene not blown); golden files written; first
  baseline queued (rgate-609331b5bsave); gs_window/capture-1 goes after it.

## Now
- GIF banding LATCH test (lead design, 4 runs, queued p2 00:29): 09082fe5+hook x2 (latchold1/2, local/play-slotwatch
  6d1b38e1) then cgbase tip+hook x2 (latchw1/2, local/cg-slotwatch 27b860c7); VICTORY_SLOT_WATCH=6318f669e4f17d65:1700:16:40
  logs the grading pass's heap slots vs the title's records, its bound heaps (fallback heap?), pipeline objects and drops.
  Judge: look's latch_detect.py (now port's, with its scorecard). Then the log diff banded vs smooth around the cut.
- gs2_window re-record queued (609331b5, stall 900); then its baseline, then gs_window/capture-1 goes.
- S-fg (low): psmoke_reflex0 queued p3 (play-best + BEST env + VICTORY_REFLEX_SLEEP=0) vs dlssfgt1; if ms/f -> ~40 with
  FG 2.00 shown/rendered, add the switch to PLAY_GTA6_BEST.cmd.
- Play build: local/play = play-best 7fa8343f (cgbase 81684f45 + dlss + cg-rt), PLAY_GTA6_BEST.cmd (lead 11-28).

- Owned from look (handover 11-28): latch_detect.py, vg6_judge.py + scorecard.py (baseline ref/scorecard_base.txt =
  cgbb1), scene_score.py, tile_score.py, rec_diff.py / rec_contracts.py (used by replay_gate), deliverable_check.py,
  shot_trigger.py, anchor_watch/calib, preflight.sh; docs/tools/look.md + runs.md; open findings in lanes/look.md.

## Done 11-27 (details in CGBASE_PLAN Appendix B, GOLDEN_FRAMES)
- cgbase merges: cg-t1fix (trustno1 BC7/raw clamp/dyn slots/CLI hash), preparewhy, cg-mouths + u22 (#3135/#3124/#2869,
  not #82), drops' speed stack (cg-resident-merge 300db0c) -> 81684f45.
- Goldens gs2_intro/cell/water recorded and baselined (recorder now records lists from their reset, 609331b5);
  old gs_intro/cell/water captures deleted.
- Tools: slot_types.py (every descriptor read finds its type: gs2_cell 0 type mismatches in 94.6k), play_smoke.sh,
  latch_colours.py (superseded by latch_detect.py), the slot watch hook.
- peppa/foxhound/bebrik assessed (CGBASE_PLAN U24); peppa memory path to drops; cg-pp (mimalloc, SCRATCH, ...) parked
  on local/cg-pp 84901d21, tests clean (keep_targets flaky, 5/5 on both).

## History: report of 2026-11-26 10:55
1. FAIRNESS (same profile, CGBJ vs ours). Series X: cg31 steady 115.5 (GPU-bound: gpu 80.5, prep 23.4, r_window 0.731) vs q21 149.0 (gpu 31.8, prep 84.6, r_window 0.232).
   Series S: cgaa1/2 steady 44.4/45.0 vs q2s1 about 117 ms. q2s1 is COLD (Series S pipelines not cached) and never reached a scene, so its scene scores are missing; a warm rerun would confirm. CGBJ is 1.3x faster on X and about 2.6x on S. On X its GPU costs 2.5x ours: that is the next speed question.
2. Drops per frame on Series X: CGBJ has builder 345, indirect 631 (the left-out RT passes), 02384a60 1, refused 0x218 calls ≥2048; ours has builder 318, indirect 0.
3. A20 cgrt (RT resolve + activate-rays on): drop_ind 591 -> 0, which confirms what the 591 were. Steady 58.8 against cgaa's 44.7 (+14 ms). r_window 0.386 against 0.73, glitch=1, and the room is no brighter. Verdict: keep them left out.
4. LEAD (one cgrt capture, 8 frames; the 3 control runs agree): the PURPLE NOTES depend on those RT passes. Pixel (820,330) half-size: purple (102-125, 0-29, 152-190) in cgaa1, cgaa2 and cg21; near black (16,7,3) in every cgrt1 frame from f2150 to f2822.
   So the notes' colour comes from a buffer the left-out RT resolve/activate passes write: unwritten (purple) when skipped, zero when run without a BVH. The console shows cream. Next: recp's --pixel trace names the pass and the buffer.
5. local/cgbase = 9ae0020: merged local/cgdataflow 9d1eabe and local/capture-cg 310ecb2 (both clean). The laptop gate is running. local/play stays at 2822e34.
6. Queued: recp (running), pic1 (p1), am1 (p2). The idle -j 2 build of the replay stamps + 0x218 fallback probe starts during recp.

- Next capture-cg merge into cgbase: at ab87d13 or later (e5d6798 broke the build without the capsule feature). The merge check must include a play/release build without the capsule feature. That merge also brings lab's newer interp (format decoding, indirect groups, the ARGS? verdict, ...).

## Older handover (2026-11-25)

- Alias fix: harness/archive/ALIAS_PLAN.md. Code is on local/alias c9eb632 (main 214929c + 2 commits), behind VICTORY_ALIAS_SYNC=1, off by default. Merged GPU writes go to the other host copies of the same physical page, flushed after each merge with no copy lock held. local/alias-consist 9c37e7a is the same code on vrt's local/capture, for the CONSIST check.
- Alias results: t9a1 (ALIAS_SYNC=1) scored 174.6 ms/f against t71's 152.5, GPU 49.4 against 38.9, r_window 0.189 against 0.442. That r_window may partly be pose variance; check the frame. Keep it off. rtca (does alias_divergent reach 0?) is parked, and so is light's irrAS (do the zero indirect args become non-zero?). ALIAS_PLAN step 0 (lag vs a real stale read) and step 2 (share backing at bind) are not done.
- t8 (#1078 TEXTURE_SHORT_HOLD): local/t8 b83f7c0. t8f1 (SHORT_HOLD=1) was OK at 169.9 ms/f, GPU 36.4, against t71's 152.5: no gain seen, keep it off. t8af (with ASYNC_SUBMIT=1) is parked and has not run.
- harness/archive/T6_CANDIDATES.md: #1073 (memory directory in queue order) is parked. #1081 and #1070, and Belobug 000ffdd and ff920f2, are skipped.
- Done and in main: train/5 (harness/archive/T5_MERGE.md); upstream's four switches on by default; REFRESH_WHOLE off (t7); docs (43be716).
- Open from the bisect: paired wave64 costs +40 ms GPU (bpaironly 123.9 against bup 87.8). It is probably real work from 4 compute programs that used to be refused (369cbe90 culler, 02384a60, 2cc4c197, 2da4beb3) and is not timed per shader yet.
- Branches: bis/* (bisect points), train/5-merge (old merge attempt, reference only), local/desc (superseded by upstream), local/t5fix and local/t7 (both in main). Worktrees: ext/vg6-t5, vg6-port, vg6-desc, vg6-pbase.
- Dumps: ext/fspx_dump holds game data, outside any repo. Never commit it. 0x1c8 (graphics FSPX) layout is in harness/archive/notes_light.md, not implemented.
- 11-25 late: train/6 built (harness/archive/T6_MERGE.md): fxceless 9c184b3 + keepers + thread-limit + PRs #1134 #1150 #1156 #1152; tests, clippy, validate (2652 = main) OK; t10 queued p0.
- 26 Nov: train/6 456cc0f = fxceless 9c184b3 + keepers + G2 W2-W4 + REVIEW_CODE #1,#2,#4,#5,#8,#9 fixes (harness/archive/T6_MERGE.md); intro and 1a79a66 thread-limit out (lab's fixed version pending). t10 queued p0 with upstream's run-253 switches. Daily fxceless merge from now on (REVIEW_ARCH).
- 26 Nov, t101 vs t71 (logs only). t101 = 456cc0f with run-253's switches and my builds overlapping; t71 = main defaults.
  - Same draws (6,940 vs 6,870). Prep is equal (84 vs 83); t101's copy-back is better (34.5 vs 80.6 ms).
  - But GPU 57.0 vs 33.9 ms, and the submit thread waits for the card 54-59 ms against 34-37.
  - Submissions per frame: 10 in t101, 31 in t71. The card is idle behind us 43-54 ms against 33-36.
  - shot1 (the same commit on defaults) is 158.6 ms/f, gpu 38.7, so the code is not the cause.
  - Suspect: VICTORY_ASYNC_SUBMIT=1 (with QUEUE2) bunches the frame into a third as many submissions, and the card starves between them.
    LEVELS_ON_DEMAND, CARD_REHASH_RUNS and the copy switches show no card-side growth (hash/compare lists 18-37 ms in both).
  - One run to confirm: train/6 defaults + VICTORY_ASYNC_SUBMIT=1 alone, no builds during. Compare with shot1 (158.6 ms/f, about 31 submissions/frame).
    If ASYNC_SUBMIT is the cause, expect gpu above 50 and about 10 submissions/frame.
- t11 = train/6b (THREAD_LIMIT on) + run-253's set minus ASYNC_SUBMIT and QUEUE2, as a timing run. The goal is t101's copy-back of 34.5 ms (t71: 80.6) without the submit starvation.
  Switches still on, and whether they touch copy-back:
  - MERGE_GAP=64: joins changed runs over gaps of up to 64 equal bytes when GPU writes are merged back. Fewer, larger copy-back runs: likely.
  - MERGE_RUNS=4096 (default 512): runs a submission may send before flights are settled; 50 ms of settling a frame at 512. Likely.
  - COPY_PLAIN=1: copies of title memory into host memory made in place, on the copy path. Possible.
  - CARD_REHASH_RUNS=1: hash passes after sends, joined on the card. Card side; affects the fetch, not copy-back bytes.
  - Not copy-back:
    - TEXTURE_NO_WAIT (texture refresh lock);
    - STAGING_POOL=0 (texture staging);
    - LEVELS_ON_DEMAND (tiled texture levels);
    - INDIRECT_WINDOW, INDIRECT_GATHER, JOIN_PARTS, BACK_OWN_VIEW (already on in our defaults).
  Bisect order if t11 wins: MERGE_GAP + MERGE_RUNS first (one run), then COPY_PLAIN.
- 26 Nov, ARCH_V2 leap 3 (the avatarmanz prep stack): scope before porting.
  - avatarmanz shares no git history with fxceless (no merge base). Its layout differs: list/thin.rs, queue/behind.rs, host/send.rs, titlewrite.rs, plus loader write_sites. So every piece is a re-implementation, not a pick.
  - The sizes:
    - THIN 3a99ee6: +1.1k lines;
    - COPY_BESIDE/STORE_BESIDE f19e55b: +1.2k, including an x86 store decoder;
    - WRITE_SITES 83a1bcf: +440, touching the loader;
    - AVX2 b620284: +300. Ours already has an SSE 64-byte mask compare (changed_runs_wide), so the gain is small.
  - Our numbers (shot1, the framelog's usual frame):
    - 644 guard faults a frame (t71: 720-760; t101: 428), so the "stores into guarded memory 69 -> 6 ms" win depends on few faults here;
    - recording on all threads 325 ms in 53.8k calls (THIN's target);
    - submit preparing 93.4 ms; copies 48.7; copy-back 89.3.
  - Done: the prep breakdown line (our old 7e27b88, "preparing in parts per frame") on local/avm 0f62710. The next run shows asking/steps/snapshots/card.
  - Proposal:
    - run that line first (it rides with the avm run);
    - then port THIN only if recording is the prep wall, otherwise the part that line names;
    - each port is 1-3 days of hand work. No blind multi-thousand-line ports.
