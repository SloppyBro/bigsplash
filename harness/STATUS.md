# STATUS (lead only; short). Updated 2026-11-27 23:55.
Read first: README.md (what each doc is). Priorities: PRIORITIES.md. Lead backlog: LEAD_BACKLOG.md. Plan: TECH_PLAN.md.
Older state: archive/STATUS_until_11-27.md.

## Now
- RESUMED (11-28 00:30): daemon up, parked jobs requeued (cube-array tests parked: that fix crashes the GPU at world load).
  Lanes cut to 3: vrt (RT), port (picture + play build + upstream), lab (translator/interp); laptop = infrastructure.
- USER DIRECTION (11-27 21:10): performance is good enough; VISUALS first (RT lighting, GIF banding, glitches).
  Keep the play build current; no need to wait for the user's play sessions.

## Builds (ext/victory-gta6)
| Ref | Commit | What |
|---|---|---|
| local/cgbase | 81684f45 | Base for all work: CGBJ + our merges (speed stack, late uploads, face fix #927, trustno1 fixes, preparewhy, u22 picks) |
| local/play | 55dd349e | 09082fe5 + local/dlss (smoked). PLAY_GTA6.cmd (no DLSS), PLAY_GTA6_DLSS.cmd (SR), PLAY_GTA6_FG.cmd (SR+FG). Old: local/play-nofg 09082fe5 |
| local/play-next | 7ebfbc39 | cgbase 81684f45 + local/dlss 0f1f6f0a, DLSS SR quality on, FG off. Becomes local/play after play_smoke.sh PASS |
| local/dlss | 0f1f6f0a | DLSS SR + FG (Streamline 2.14.16, ext/sdk). SR: 39.8 vs 44.8 ms, picture no worse. FG: works (2.00 shown/rendered) but +25-30 ms, parked |
| local/cg-rt / cg-rtcap | b8af6675 / f40215d6 | BVH builder on (vrt). rt1: 10 min stable, 0 RT drops, 60.7 ms steady, window luma gap 16.3 vs ~30 |
| local/cg-cubearray-rb | 86b7b9da | Cube maps read as 2D arrays get a face view (lab). T1 PASS; smoke + debug-layer pair pending |
| local/cg-slotwatch / play-slotwatch | 27b860c7 / 6d1b38e1 | Banding-latch diagnostic hook (port); 4 runs pending |
| local/cg-ticket | 1e60b3a7 | Thread-group counter translator fix (trustno1 854f57f); ladder pending |

## Active lanes (one result per report, <=5 lines)
port (cgbase merges, play build, descriptors, banding latch), vrt (RT builder), lab (translator, interp, cube-array),
drops (memory path; next: foxhound heap-sync set), look (picture metrics, banding), dataflow (pass graph),
laptop (gate, farm, sweeps), dlss (FG cost, low priority). Stopped: yolo, arch3, cpuwatch, layerplay, light, scenes.

## Open known issues (by system, not symptom)
1. RT off = every ray misses -> dark/violet interiors, no reflections (the title's miss shading). Fix = BVH builder (vrt). 11-28: CONFIRMED by shots: with BVH_BUILDER=1 + PAIRED_FIRST the purple notes are cream paper and the walls neutral (shots/sheets/D_notes_rt.jpg); the play build needs RT on for a correct picture.
2. GIF banding: a LATCHED live state from the cutscene->window cut in some runs; grading pass 312:16 (PS 6318f669)
   posterizes live while every input is identical in replay. Suspects: 1-descriptor fallback heap, stand-in pipeline,
   cold cache. Also seen in peppa's build (a CGBJ-core bug). Detector: latch_detect.py.
3. 19:54 burst of ~120 failed indirect prepares/frame (5 s): preparewhy now names them if it recurs.
4. FG cost: our card work slows ~23 ms with FG on (not VRAM): Reflex / queue contention suspects (dlssfgt parked).

## Rules (all lanes)
- PROCESS from 11-28 17:00 (user: fewer tokens, more focus): ONE focus at a time, ONE worker lane on it (others not running until needed); worker messages = verdicts/blockers only, <=5 lines; lead heartbeat hourly and silent; stallwatch check-in every 3 h (problems still wake the lead at once); non-focus jobs parked in .runq/parked, not queued. Current focus: memory.rs arena ceiling (RT first-load burst + user-save crash), worker `mem`.
- GPU time is the bottleneck (11-28). p1 only for a smoke of a build headed to the user or a run that unblocks a lane today; everything else p2/p3. No T3 for test/docs-only or translation-identical commits. Runs stop when their verdict is known (STOP_AT, port). One report per result: a message OR an idle summary, not both.
- Commits local only; never push/PR/comment. Trailer lines as in the session. Provenance line for every ported commit.
- Only the firewalled ext/VIctory/target/release/victory.exe runs the game, via the harness. Never online.
- Queue ONLY via vg6_try.sh / lane scripts, with a purposes.txt line. Stop ONLY via `bash runq_stop.sh <label>`
  (handles vg6try and rgate jobs).
- Replays (card or WARP) only as exclusive runq jobs. Exception: `victory replay --listing` (CPU only) at Idle priority.
- While a game runs: no heavy CPU (builds, translate) except Idle priority -j 2; prefer the laptop.
- Script owners: vg6_try/vg6_run/play_smoke/slot_types = port; runq/runq_stop/stallwatch/upstream_watch/lib_live = lead.
  Edit scripts atomically (write .tmp, mv old away, mv .tmp in). Check a file name is free before creating one.
- Backslash edits via the Write tool, then grep for control characters (NUL, BS, CR).
- Two builds compared = one CARGO_TARGET_DIR per worktree (a shared one handed both sides the same exe).
- SMOKE START before any build reaches the user: `bash play_smoke.sh <ref> <launcher VAR=value...>` PASS, plus the
  feature's own log lines (e.g. DLSS "first upscaling recorded").
- T3 (golden replay) can't see host memory-path or descriptor changes (base replay tool, no title CPU): their evidence is
  T4 scenarios + game runs (TECH_PLAN note).
- Evidence before claims: quote the log line or number before naming a cause; report each result ONCE.
- Disk floor 40 GB free on C:. Recordings ~12 GB each; old gs_* go when their gs2_* baseline advances.
- No ambient/gamma hacks; no decryption or protection workarounds; never touch gameos.xvd; never commit game data,
  keys or SDKs (ext/sdk stays outside git).
- No OS/system settings changes without the user's OK (sleep/hibernate were set to never on 11-27 with OK).
