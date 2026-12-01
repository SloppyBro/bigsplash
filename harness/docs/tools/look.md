# look lane tools: scene scoring, per-scene judge axes, shot trigger, deliverable check, VG6_UNTIL=frame

Only the look lane edits this file. Reference material (video frames, caches, side-by-sides) is game imagery: it stays
under ext/ or harness/test_out and is never committed or published.

## Reference: the user's video and the scene library
- Video: `%USERPROFILE%\gta\GTAVI-Prologue.mp4` (1920x1080, 60 fps, 2805 s; not in any repo).
- `harness/ref/scenes.tsv`: the scene library, one line per scene: `scene <TAB> from s <TAB> to s <TAB> what`, in
  story order (gameplay only moves forward). Windows were read off a 5-s contact sheet (`ext/intro_ref/prologue_sheet_5s.png`).
  Scenes: intro 397-464 (the cutscene that plays from ref/save_menu_v1: yard, fence, diner flashback), window 464-483
  (PROLOGUE title, our anchor), cell 483-522, corridor 522-550, block 550-605, corridor2 605-640, office 640-700,
  flashback 700-745, store 745-800, outdoor 800-860, office2 860-890, alley 890-940. Edit windows there, not in code.
- Cache: `ext/intro_ref/v<t0>_<t1>_<fps>/r%04d.png` (480x270 video frames; built on demand with ffmpeg),
  `ext/intro_ref/full/r<t>.png` (960x540 frames for side-by-sides), `ext/intro_ref/lib_<ref>.npz` (library features;
  rebuilt when scenes.tsv or scene_score.py is newer).

## scene_score.py: our frames vs the console, per scene or shot
`python harness/scene_score.py <run label | frames folder> <ref> [--mode story|seq|pool] [--top K] [--hints F] [--out D]`
- `<run label>`: `ext/shots/vg6_<label>/frame-N.png`, times from `ext/vg6_<label>.log`, world frames only.
  A frames folder (a play recording `ext/playrec/<stamp>/frames`): frame number from the name; menus and loading are
  left out using `../run.log` (the "first frame of 500 draws" line, or else the first 5-s window of >= 500 draws/frame).
- `<ref>`: `all` (video 380-940 s at 2 fps, story), `prologue` (462-700, story), `intro` (397-486 at 10 fps, seq),
  `video:<t0>-<t1>[@fps]` (pool), or a stills folder (`ref/real`, scene = subfolder, pool).
- Modes:
  - **story** (gameplay, the default for all/prologue): every frame gets a scene of the library. Per frame and scene: the
    mean of the 3 best similarities to the scene's reference frames, similarity = 0.4 structure (vg6_judge's
    local-contrast score, letterbox cut) + 0.6 colour/tone histogram (a*/b* 12x12 + L* 16, Hellinger) + 1.0 x
    max(0, structure - 0.3) (pose match). Then a forward-only path over the scenes (scores centred per frame); flat frames
    and frames whose best similarity is < 0.45 stay unassigned. 21-22 of 23 hand-labelled session frames right (either
    feature alone with the path: 10-16). Per scene, gaps vs the MEDIAN of the scene's reference frames (pose-independent):
    dL (mean L* ours - real), dLlo / dLhi (10th / 90th percentile: shadows / highlights), da, db, dE, black % (letterbox
    cut); side-by-sides of the K best pairs.
  - **seq** (cutscenes, `intro`): a monotone path through (our frame, reference frame) maximising structure, penalised
    0.08 per s when the reference step differs from our clock step; each frame's match = the best reference frame within
    +-1 s of console time around the path point; groups = shots (cuts in the reference). The intro runs ~1 fps but by
    the clock (about 1 console second per frame): save every world frame (VICTORY_CAPTURE_WORLD_EVERY=1).
  - **pool**: best match anywhere; `--hints F` (lines `<frame name> <t0> <t1>`) restricts each frame to a video window.
- Output: `harness/test_out/scene_<ref>_<ours>/` (or --out): `<group>_<k>.png` side-by-sides (ours | real, scores in the
  footer), `scene.json`, `index.html`; seq also `align.png`.
- `intro_score.py <label>` = `scene_score.py <label> intro --out test_out/intro_<label>`. Keys for an unskipped intro:
  `ref/vg6_keys_intro.txt` (Enter taps 8..40 s only).
- Examples: `test_out/intro_drops-phi1` (seq), `test_out/scene_play0111` (pool + hints), `test_out/scene_story_play0111`.

## Per-scene judge axes (vg6_judge.py + scorecard.py)
- Every judged run gets `scene_score.story_scores(label, upto=...)` (about +10 s): history `| scn
  <scene>:n<frames>/s<structure>/dL<..>/da<..>/db<..>/k<black%> ...`; a scorer error shows as `| scn error ...` and
  never costs the verdict.
- Reachable scenes: up to `cell` unless the run's env line carries `VG6_SCENES_UPTO=<scene>` (path runs). Without the
  limit, the dark window frames of t71 were labelled office.
- Scorecard: `g_<scene>` = dE gap (corr, lower is better, threshold 2.0, only when the scene has >= 8 frames: a skipped
  intro has 3-7); `s_<scene>` = structure (info, pose-dependent). Like builds agree: g_window 15.3 / 15.2 / 14.8 and
  g_cell 13.4 / 13.3 / 13.8 (t71 / shot1 / cw1). `r_window` was demoted to info (0.35-0.44 on like builds).

## shot_trigger.py: take a frame shot at a content moment
- `VG6_SHOT_SCENE=<scene>` (or `VG6_SHOT_EVENT=loading-end`) with `VICTORY_SHOT=<folder>` and no `VICTORY_SHOT_AT`:
  vg6_run.sh starts `shot_trigger.py`, which reads the saved frames and drops `<folder>\take` once the scene is
  recognised in `VG6_SHOT_FRAMES` (default 2) saved frames in a row.
- A list fires in order: `VG6_SHOT_SCENE=corridor,office` takes the corridor shot, waits until the layer has taken it
  (one more `<folder>/shot-*/done`, at most 15 min; the layer deletes `take` when it acts on it), then looks for the
  office starting from the corridor. Replay on the user's session (every 60th frame): corridor f2160, block f2520,
  office f3180, all right; corridor2 never (too few frames at that spacing). History: `TRIGGER(corridor,office: f..,f..)`.
- Recognition is online story order: candidates are the scenes from the last one recognised (K frames in a row) up to
  the target; the target must lead the next by 0.02. Without that floor the dark cell view matched the dark diner intro.
- Why: world-relative counts drift. The cell view came at world+240..1128 frames in tlfix1 / cw1 / shotp1 / t101 /
  shot1 / t71 (a fixed +1176 misses 4 of 6); the replay fires on a real cell view in all six
  (`ext/intro_ref/trigger_check.png`). loading-end fires on the veil frames t71 f1271, shot1 f1407, cw1 f1335.
- History line: `TRIGGER(<scene>: take at frame N | never)`; log `<log>.trigger`; warm-up runs drop the trigger.
  Latency: frames are saved every VICTORY_CAPTURE_WORLD_EVERY (8) world frames, plus a 1 s poll, so 1-3 s; fine for
  scenes. For 1-2 frame events use port's in-layer `VICTORY_SHOT_AFTER_LOAD` (docs/tools/shot.md).
- Offline check: `python harness/shot_trigger.py x ext/shots/vg6_<label> ext/vg6_<label>.log --scene cell --replay`.

## deliverable_check.py: a run must deliver what it was for
`python harness/deliverable_check.py <label> <expect...>` (one or several, or one comma-separated list):
- `capsule:<dir>`: `<dir>/closed` exists and events.jsonl has >= 1 dispatch and >= 1 after event.
- `capsule:<dir>:inputs`: a console-inputs capsule (VICTORY_CAPSULE_AFTER=0, no read-backs by design): closed, written during the run, >= 1 dispatch; no after events owed (vg6_try.sh emits it for gs_* golden re-records).
- `shot:<dir>[:one]`: taken = vg6_run.sh's rule (no `SHOT_NOT_TAKEN` on the run's history line; outside vg6_run, a
  `<dir>/shot-*/done`); `:one` (VICTORY_SHOT_ONE_FRAME=1) also needs all pictures of a shot from one frame.
- `scene:<name>[:<n>]`: the run's JUDGE line `scn` part has >= n (default 8) frames of the scene.
- `frames:<n>`: a saved frame numbered >= n.
vg6_try.sh `--job` runs it for every run after the judge, with `VG6_EXPECT=<list>` (env, or as a VAR=value argument)
plus defaults from the switches: VICTORY_CAPSULE -> capsule, VICTORY_SHOT (+ONE_FRAME) -> shot, VG6_SCENES_UPTO ->
scene. A miss writes `HH:MM DELIVERABLE MISSING <kind> <why> (<label>)` to vg6_history.txt and the job exits rc 4.

## VG6_UNTIL=frame: end a run on progress without a capsule
`VG6_UNTIL=frame` runs vg6_run.sh's progress watcher (capture_watch.py) without a capsule: the run ends at
`VG6_MAX_FRAME=<n>`, after `VG6_STALL` s (default 180) without frame progress, or at the hard cap `VG6_UNTIL_CAP`
(default 3600; replaces `<secs>`). Progress comes from the log's `frame=` lines and the saved `frame-N.png` lines; with
sparse saves at low fps (builder on), raise VG6_STALL (rtoff/rton use 900). The history line ends `ENDED: ...`.

## tile_score.py: before/after scoring of the tile defects (BET 1)
`python harness/tile_score.py <baseline label> <label...> [--upto cell] [--frames]`: per scene of each run (story
labels), mean `stripes` (long luminance edges on the render's 8-px tile grid minus the off-grid rate, above the bottom
band; the orange bands on Lucia, the light streaks in the intro yard), `bottom` (the same in the bottom band, render rows
1240-1440: the bottom-edge blocks) and, in the cell, `lucia` (mean L* of her figure box: the black silhouette), plus
g_window / g_cell / r_cell from the SCORE line; then `DELTA <label> vs <baseline>` per scene. Spread on like builds
(t71 / shot1 / cw1): cell stripes 0.38 / 0.62 / 0.51, lucia L* 11.7 / 12.3 / 11.8, window bottom 0.86-0.99. Real
console: stripes 0.0, bottom 0.04. Compare cell views in the same pose (the scripted camera turn), not tlfix1's quick turn.

## Harness fixes owned here since REVIEW_CODE2 (2026-11-26)
- `lib_live.sh`: `mark <file> [pid]` writes the pid plus `<file>.start` (process start time); `alive_file <file>` is
  false for a dead or reused pid. Used by buildlock/gamelock/vg6_run/stallwatch/runq; pid-only markers still work.
- `anchor_calib.py [anchor_watch files...]`: anchor_watch's calibration over every judged log (run length from the
  header: VG6_UNTIL_CAP, 3600 with VG6_UNTIL, 340 quick, else 290); with two files, every label whose decision differs.
- anchor_watch and preflight (now owned here): documented in docs/tools/runs.md, which this lane owns since 2026-11-26.
- preflight rules may combine conditions: `a && b`, `a || b && c`; see the header of preflight_rules.txt.

## Judge: steady speed, COLD/REMAP, turn time (2026-11-26)
- `steady` (JUDGE line "| steady X ms/f over N s from world+S s (window view)", scorecard axis `steady`): frame-weighted
  ms/frame in the window scene from scene start+30 s to +90 s, or to 1 s before the run's camera turn. It does not need
  the anchor. It is the PRIMARY speed number: the scorecard's speed verdict (FASTER-ONLY/SLOWER-ONLY/MIXED) uses it
  when both runs have it, else ms and w90 as before. Like runs: q21 139.9, t71 148.1, shot1 150.1, t101 143.7.
- `COLD` / `REMAP` verdicts (slow runs only: no anchor or > 400 ms/f): >= 500 pipelines being made between world-90 and
  +120 s / after world+60 s the title's memory remapping takes >= half the frame time in >= half the lines. Their SCORE
  line says NO VERDICT. A REMAP needs one rerun before the code is cleared (irrTL, a code problem, is also REMAP).
- The moved frame and the steady window take the camera turn time from the run's own keys (`w<t>+..:RS_LEFT` on the
  log header): old runs world+175 s, ref/vg6_keys.txt v5 world+230 s (run length 330 s, ref/vg6_secs.txt).
- Warm markers (release/victory.warm) name `exe=<sha256 prefix> cache=<shader cache dir>`; vg6_run.sh skips its warm-up
  only on an exact match.
- Default keys v6 (no skip, turn w230), VG6_SECS 360; skip variant ref/vg6_keys_v5skip.txt; no-skip shot keys ref/vg6_keys_cell.txt (turn w200).
- shot_trigger.py --file NAME (default take; CGBJ records: --file go with shot dir = VICTORY_RECORD); the next list target waits for the file to be consumed when no shot-* folders are made.

## rec_diff.py: judge a commit on a recorded frame, without the game (T4 golden-frame replays)
`python harness/rec_diff.py <A> <B> [--out D] [--tol 0.01] [--top 12]`: A and B are rec2shot.py outputs of ONE capture
with the same cuts, made with the baseline and the candidate build (`rec2shot.py <capture> <out> --exe <build> --cuts
...`). Per cut (the frame up to a command) and texture it compares the replay's own statistics (cut-*.txt: least /
mean / greatest per channel, % zero, not-a-number counts; exact floats, not the toned pictures) and, where both were
toned alike, the pictures (mean |d| in levels, % pixels > 8). Reports the FIRST cut in frame order where anything
changed (the earliest diverging pass), every changed (cut, texture) by size, textures written on one side only, and
speed per pipeline from timing.tsv (largest moves, frame total). Out: rec_diff.txt + index.html (A | B | |A-B|).
`bash harness/rec_aa.sh <capture> <out> [every=25]` (a runq job: it uses the card) replays one capture twice with the
same exe and diffs them: the replay's own noise, to set --tol. Synthetic test: a +0.25 blue-mean change in one texture
from one cut on is found at that cut, A/A shows 0 changes.
- A/A noise mask: `rec_diff.py A B --aa A2 A3 ...` (more baseline replays) or `--mask mask.json` (written with
  `--mask-out`): a change counts only beyond 3x the largest A/A deviation of that statistic (NOISE_K), textures whose
  mean wanders > 1% between baseline replays (NOISY) are listed as noisy and skipped, and NaN counts may move by 3x
  their A/A spread. Calibration 17:50 on the gs_* A/A triples (leave-one-out): textures that move at all between
  replays of one build move 2-1000% in the next, so NOISY 25% let 21-95 false changes per golden through; at 1% it is
  10-47, and 38-102 of 1920-2830 states are skipped. The rest are textures that were identical in 2 runs and moved in
  the 3rd, so more A/A runs are the remedy. The A/A NaN counts move by up to 69 (#46306 by 15 in gs_intro, which made
  c4efd546's verdict CHANGED from 166:96; with the fix its first divergent cut is 204:80, with 15 changed instead of 40).
  Masks written before 17:50 lack the NaN spread: regenerate them with --mask-out.
- 2026-11-28 (lab): two more noise rules (see TOOLS.md "Replay gate noise"): `--noisy-from RUN ...` skips what earlier
  runs' own masks called noisy, and the moved-image rule ("pixels changed N% (same statistics)") needs more than
  max(0.5, 3 x the texture's A/A picture difference, mask key 'pix'). Masks without 'pix' keep the old 0.5% rule.

## rec_contracts.py: image-based stage contracts (TECH_PLAN 5.4), for replay_gate
`from rec_contracts import c1, c4, c9` (each takes a rec2shot dir; c9 also the capture folder) -> dict(contract, ok
True/False/None, first, items, note); CLI `python harness/rec_contracts.py <dir> [--capture <cap>] [--c1 --c4 --c9]`
exits 1 on a FAIL.
- C1: no NaN/Inf in a float target a later pass reads (replay statistics "not numbers"; later readers from
  bindings.jsonl, else "unknown" counts as read). Only true float formats (FLOAT_FORMATS, now incl. R16G16_FLOAT f34);
  typeless/depth-stencil textures (f53 shadow atlases, "depth plane twin", flags 0x2) are skipped, because 16-bit depth
  read as halves shows "not numbers" (17:30 fix; they were 90 % of the old C1 items). Items carry nan_share; the note
  counts textures >= 50 % NaN (possible sentinel bit patterns).
- C4: a HOLE is a pixel with depth (reverse Z) that is black in EVERY same-size 8-bit colour target at the cut with the
  most depth-size targets (no G-buffer target wrote it); fails above C4_MAX 0.5 % of covered pixels. Per-target black
  shares are info (17:30 fix: per target, sparse masks like skin/hair material masks failed every golden). Limit: a
  target whose clear value is not black hides holes, and C10 (check_written) is the per-pass check.
- C9: blown (channel at 255) <= C9_BLOWN 3 % and crushed (all 0) <= C9_CRUSHED 25 % on THIS replay's presented
  picture: the end cut's 8-bit target of the presented size closest to the capture's frame-0.png. Before 17:45 it read
  frame-0.png, the same file for every build, so a candidate could never fail C9; the note still gives frame-0.png's
  shares as "recorded". The replay picks match the recording: intro 69.6/71.5, cell 2.06/2.13, window 0.44/0.45.
  Exposure-like float targets (name expos/lumin/adapt/eye, when dumped) must be finite. C9_BLOWN went from 2 to 3
  because gs_cell's lamps are at 2.06%, and the A/A spread is 0.01.
- rec_contracts.py --selftest: controls per contract (C1 NaN read later FAIL / unread PASS; C4 8.3% hole FAIL / 0.42% PASS / sparse mask PASS / hole under a mask FAIL; C1 typeless depth "not numbers" PASS; C9 11% blown FAIL / 2.2% PASS / replay blown with a clean recording FAIL / recording blown with a clean replay PASS): 14/14 behave; replay_gate should run it before trusting the contracts.
- rec_diff.json (for replay_gate): verdict SAME|CHANGED, first_cut, changed[], one_side[] (a texture written by one build only counts as CHANGED), noisy[], mask_states, frame_ms_a/b, pipeline_ms[]. Gate rule agreed with laptop: contracts on both runs, FAIL only when new in the candidate, both = KNOWN, None = NOT CHECKED.

## latch_detect.py: the posterized "GIF" latch per run (2026-11-27)
`python harness/latch_detect.py <run label|shots dir> ... [--series]` prints LATCHED at fN / SMOOTH / UNDECIDED per
run (exit 1 if any UNDECIDED). Metric: unique colours per 100 px of the saved 960x540 frames (letterbox rows left
out), judged only from f2300 on (the window view), because the cutscene before it scores ~7 in either kind of run.
Latched below 5 (the runs seen sit at 0-3), smooth at 9 or more (13-19). Onset = the first frame after which the value
stays under 5: the black frame of the cutscene-to-window cut. Checked on 7 runs, all called right: latched gswarm1
f1962, gs2_cell1 f1791, psmoke_9cdef211 f1868, dlsssr1 f2077; smooth cand1, lateab1, rt11. About 7 s per run.
