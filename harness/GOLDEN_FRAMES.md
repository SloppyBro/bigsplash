# GOLDEN FRAMES: T4 of the offline ladder (port lane; 2026-11-26)

T4 reruns a small, fixed set of recorded frames (CGBJ's recorder, `VICTORY_RECORD`) for every commit, without the game.
For each frame it reports per-pass picture diffs and per-command card time against the baseline commit.
- Owners: port (the recorder set, this document, rec2shot), laptop (the runner), look (diff scoring).
- The purple-pixel trace is the first consumer, not the goal.

## What T4 can and cannot judge
- A capture holds the D3D12 work our host layer produced for one frame, plus the memory it read.
- **It judges:**
  - translator changes (`--retranslate`, then `--shaders`);
  - pipeline/shader experiments (`--skip-shader`, `--shaders-b`);
  - card time of those shaders.
- **It cannot judge host-layer changes.** Copies, residency, barriers, descriptors and views are made at runtime, and the replay re-sends the recorded ones.
  - pic1's two fixes are an example: they need T5 (a game run), or a re-record with the changed build.
  - So host-layer commits re-record the set: one game run per frame, about 6 minutes each.
- Not recorded, and listed in each capture's notes.txt:
  - lists of other queues (the relay's copies; 5,765 in recp);
  - `Barrier` (enhanced barriers, 52 calls in recp);
  - waits of the drawing queue.
  - Atomics-driven work (culling) differs between runs: `--diverge`. Compare with a tolerance, not bit-exact.

## The set (Series S, the play profile, unless noted)
| Frame | How it is taken | Folder | Status |
|---|---|---|---|
| intro: the prologue cutscene | VG6_SHOT_SCENE=intro, VG6_SHOT_FRAMES=30, default keys | ext/records/golden/intro | gfintro queued p1 (01e44d3) |
| window: the gameplay window view (the notes) | VG6_SHOT_SCENE=window, 10 frames in | ext/records/golden/window | gfwindow queued p1 (01e44d3) |
| cell: the cell view | ref/vg6_keys_cell.txt, VG6_SHOT_SCENE=cell, 10 frames in | ext/records/golden/cell | gfcell queued p1, 01e44d3 (cgbase runs have not reached `cell` yet: may need other keys) |
| window, Series X | recp (2822e34) | ext/records/recp | taken 10:55: 13.2 GB (11.7 GB contents, 1.5 GB deltas) |
| outdoor | later | - | - |

- The record build is 01e44d3 (cgbase + dataflow + capture-cg + replay stamps + the 0x218 probe + pic1's #1210/#1170). Series S first; Series X (intro, window, cell) after the S sizes are known (TECH_PLAN 6.1 wants both). Every frame folder gets a `golden.txt`: commit, switches, profile, trigger frame, date.
- Re-record the set when a host-layer change lands on cgbase, or when replays start reporting missing pipelines.

## Storage (C: 131 GB free, 97 % used, on 26 Nov)
- About 10-13 GB a frame. Keep **at most 4 frames (≤ 55 GB)** on the PC, in ext/records/golden/. **Never on the laptop.**
- A re-record replaces a frame's capture-1 only after the new one replays clean (its old folder is renamed, then deleted).
- One-off records (recp, look's) live in ext/records/<label>/. Delete them when their consumer is done; recp stays until the window S frame replays.
- Outputs (pictures, tsv) are small: ext/records/golden/<frame>/runs/<commit>/.

## Baseline per frame (TECH_PLAN 6.1, once recorded)
- 5 replays of the baseline: the A/A mask (texels or tolerance that vary between runs) and the timing spread.
- `--check-written` (everything the frame changes is put back) and `--upcopies` (which CPU-side copies carry words the card wrote).
- A frame whose noisy share is too high is rejected as a golden.
- D3D12 debug layer: inbox d3d12SDKLayers.dll 10.0.26100.9818 is present and D3D12GetDebugInterface returns S_OK, so `--debug-layer` needs no install.

## Runner (per commit; spec for the laptop lane's runner, all on the PC card)
1. `victory replay <cap> --retranslate <cache>/<commit>`: the capture's shaders, translated by this build. CPU only.
2. Reference: `VICTORY_REPLAY_STAMPS=<out>/timing.tsv victory replay <cap> --shaders <cache>/<commit> --timing detailed --loops 5`.
   This gives the frame time, per-command card ms and replay.png against the presented picture.
3. Pictures: `--images <out>/cut-<L>-<C> --until L:C` at the frame's fixed cut list, plus `end`.
   The cut list is `cuts.txt` in the frame folder, from `python harness/golden_cuts.py <listing> --out cuts.txt`: each named chain's last command, render-target changes, and gap fill (recp: 21 cuts).
   `control.txt` names one lighting pipeline hash for the T3 control `--skip-shader` (recp: FinalGather 2dc364df5d3278b8).
   replay_gate (laptop lane) reads both.
4. Diff against the baseline commit's run:
   - the first cut whose pictures differ (per texture: PSNR, % of pixels changed);
   - frame ms, then the 20 commands that changed most in ms;
   - pipelines that became missing or refused.
   look's scoring turns that into PASS / DIFF / FAIL.
5. Exclusive card: run it under `GAMELOCK_EXCLUSIVE=1 bash harness/gamelock.sh --heavy ...` (no game, no other replay).
- Cost per frame: to be measured on recp (load, translate, timing, each cut); the numbers go here.
- Tools: `harness/rec2shot.py` (listing, flow, timing, cuts in shot and dataflow formats) and `harness/rec_first.sh` (the first consumer: rec2shot + look's pixel trace).

## Recording check (replay_gate, laptop lane)
`--retranslate` ends with "N the same, M differ" against the recording's own DXIL. The gate reads it three ways:
- **FAIL** (settings mismatch): M>0 while victory-shader AND victory-gpu host.rs + descriptor/host.rs equal the recording commit's.
- **CHANGED** ("host settings code changed since the recording"): M>0 with only those settings files changed.
- **Printed only**: the translator itself differs.
The goldens are at 01e44d3, from before the b7e8c8e settings refactor, so b7e8c8e+ candidates land in CHANGED.
**Re-record the set on b7e8c8e+ once a golden replays (recdiag)**, so the strict rule binds.

## Re-record plan (lead, 12:15): ONE re-record of the set, then the old captures go
- **When:** after recdiag finds a mode that replays a capture, and after any recorder fix that the hang needs.
- **Build:** a cgbase tip with:
  - b7e8c8e (retranslate settings);
  - d5d1efd (THIN default);
  - 27141e3 (the bridge: capture-cg fcadffa merged, incl. 520477e);
  - 329afba (the 0x1c8 probe);
  - the hang fix, if one is needed.
  Windows-built and laptop-gated first.
- **Switches** (vrt, docs/tools/capture.md "The bridge"; diag build), Series S; frames intro, window, cell; Series X after that if room allows:
  - recorder: `VICTORY_RECORD=%USERPROFILE%/gta/ext/rec/<name>`, with no VICTORY_RECORD_AT (the capsule writes the recorder's `go` when it opens);
  - capsule (console inputs only): `VICTORY_CAPSULE=%USERPROFILE%/gta/ext/caps/<name> VICTORY_CAPSULE_ALSO=compute VICTORY_CAPSULE_AFTER=0 VICTORY_CAPSULE_FRAMES=8 VICTORY_CAPSULE_MAX_GB=4`;
  - when, window/cell: `VICTORY_SHOT=%USERPROFILE%/gta/ext/caps/<name>_take VG6_SHOT_SCENE=window|cell VICTORY_CAPTURE_WORLD_EVERY=8 VICTORY_CAPSULE_WHEN=file:%USERPROFILE%/gta/ext/caps/<name>_take/take`;
  - when, intro: `VG6_SHOT_EVENT=loading-end` with the same pair, or `VICTORY_CAPSULE_WHEN=frame:<n>`;
  - run control: `VICTORY_TITLE_WATCHDOG=0 VG6_UNTIL=capture VG6_STALL=300 VG6_STALL_MIN=300 VG6_ANCHOR=0 VG6_MAX_FRAME=<guard>`.
  The capsule is a few hundred MB. With AFTER=0 it has no texture states (bridge v1 reads buffers only).
- **Then delete** (ours, not the user's data): ext/records/recp and the three 01e44d3 goldens. ~48 GB back.

## Replay hang notes (T3 blocker, 26 Nov)
- recp on the card loses the device (0x887A0006) 6-9 s in, in every mode (recdiag).
- **On WARP** (warp1: debug layer + GBV), every load step completes: resources 1.0 s, pipelines 1.9 s, descriptors 2.2 s, contents 13.0 s, restore copies 7.7 s. The frame then runs until the 30-min cap. So the capture and its load are valid; the card hang sits in the card-side contents copies or late pipeline creation.
- **WARP feature gaps:** 226 pipelines "could not be made again" on WARP (first [compute 9bdd33d77fb8ca0f], DXIL 516aa87df731639a: 0x80070057). They should all build on the card; a WARP replay leaves those passes out.
- Card attempt 1 (cardrep1): load only (--until 0:0), --breadcrumbs + --debug-layer.

## Re-record status (26 Nov 14:40)
- Queued (p1, cgbase 4be5a3d, vrt's switch set, Series S): gs_intro, gs_window, gs_cell (cell keys work since 074b126). Recordings in ext/rec/gs_<name>, capsules in ext/caps/gs_<name>.
- **4th golden, gs_water, queued:** the texback-writer moment (water read-backs). drops: same point after world entry in every run, w+68 s, a ~2 s burst on Series S (14 s on X). Trigger: vg6_run.sh's new VG6_TAKE_ON_LOG='texture readback: a new title address' drops the capsule's take file at the first such log line (aeb85de+). Risk: capsule + recorder start a few frames later, inside a 2 s burst.
- **Deleting old captures:** recp's 13 GB capture-1 and the three 01e44d3 goldens go only after (a) the new set replays clean, and (b) dataflow's atlas extraction from recp (out_dfw) has finished (DONE 14:45: dataflow no longer needs capture-1), and (c) the queued rec2shot recp2 job (cut pictures + look's pixel traces) has run.
  Kept: recp's small derived folders (out*, card2/cmd_ms.tsv, trace/, warp/, diag/, check_contents.txt).

## The set (16:20, cgbase 4be5a3d, Series S, record + console-inputs capsule)
| Frame | Folder | Trigger | Frame no. | Size |
|---|---|---|---|---|
| intro | ext/rec/gs_intro | scene intro, 30 frames in | f1900 | 12 GB |
| window | ext/rec/gs_window | scene window, 10 frames in | f1786 | 12 GB |
| cell | ext/rec/gs_cell | cell keys (w200 turn), scene cell, 10 frames in | f4968 | 11 GB |
| water (texback) | ext/rec/gs_water | VG6_TAKE_ON_LOG 'texture readback: a new title address' (w+~68 s) | f1982 | 12 GB |
- Each folder: capture-1/, out/listing.txt, cuts_min.txt, cuts_full.txt, control.txt (FinalGather 2dc364df5d3278b8), golden.txt. Capsules: ext/caps/gs_<name> (~320 MB).
- T3 (laptop) reads them from ext/rec (harness/ref/t3_frames.txt). The strict recording check binds: they're recorded at 4be5a3d.
- Old captures (recp's capture-1, ext/records/golden/*) are deleted after laptop's first save reports "baseline advanced".
- **17:20: old captures deleted** after replay_gate's first saves ("baseline advanced to 4be5a3df2 for gs_intro gs_window gs_cell", 16:49; gs_water 16:59): recp/capture-1 (13 GB) and ext/records/golden/{intro,window,cell}/capture-1 (12+12 GB + a 73 MB partial). Their derived folders are kept (out*, card2, warp, diag, runs, aa, shaders, baselines). C: 56 -> 93 GB free.
- **First T3 baselines (laptop, replay_gate at 4be5a3d, 3 A/A runs, cuts_min).** Recording check, 0 differ on every frame:

  | Frame | Same | Differ | Not compared | Frame ms over 3 A/A runs |
  |---|---|---|---|---|
  | intro | 991 | 0 | 20 | 39.3-41.6 |
  | window | 1,225 | 0 | 20 | 93.0-99.3 |
  | cell | 1,405 | 0 | 20 | 53.8-55.4 |
  | water | 1,318 | 0 | 22 | 58.2-66.4 (wide: 2 more A/A runs asked) |

## Re-record of all four (lead 17:45; after the c4efd54 sign-off)
- **Why:** recordings carry the command stream, so goldens recorded on 4be5a3d can never exercise passes that build refused (DefragHeap, TransmissionVolumetrics x2). gs_intro (and gs_water) also came out blown by the 77 s capture stall.
- **Tip:** cgbase 21ed568 or later. That has c4efd54 (paired form) + 1d7a50f (restore copies to PC memory) + 21ed568 (title clock), built, unit-tested and gated first.
- **Names:** gs2_intro, gs2_cell, gs2_water, gs2_window (ext/rec/gs2_<name>, capsules ext/caps/gs2_<name>). Same triggers and switch set as the gs_* set.
- **Order and disk** (keep C: above ~40 GB free; bridgegw's cap is 25 GB):
  1. Record gs2_intro, then laptop baselines it (with a 1d7a50f+ replay tool), then delete gs_intro/capture-1.
  2. The same for gs2_cell, then gs2_water.
  3. gs2_window LAST, after bridgegw (which runs on the old gs_window) has finished.
- **Check (b):** each record log must show "title clock: frame delta inside the window ms=33.3" across the window, and frame-0.png must not be blown.
- **Status 11-27 20:00:** gs2_intro = the 609331b5 re-record (lists from their reset; the 09082fe5 take missed a 323-texture streaming upload, its derived files in gs2_intro_flawed): baseline advanced 0 differ (1197 same) -> gs_intro/capture-1 retired (runq gsret_intro). gs2_cell (f83892e3): baseline advanced 15:36 -> gs_cell/capture-1 deleted. gs2_water (609331b5, frame-0 is a full-screen fade at the cut): first baseline queued on the laptop. gs2_window: after bridgegw and C: > 40 GB.
- **23:10:** gs2_water baseline advanced (21:34) -> gs_water/capture-1 deleted. Left of the old set: gs_window (until gs2_window). gs2_window held: C: 43 GB, the take needs ~12 GB.
- **Run settings for the rest (lead 11-27):** VG6_STALL=900 VG6_STALL_MIN=900 (capsule frames after the recording take up to ~5 min each; gs2_cell hit the 300 s limit and its capsule did not close; no new capsule for gs2_cell). Record runs get VICTORY_RECORD_ALWAYS=1 from vg6_try (cgbase 609331b5 default).
- **gs2_intro recorded (11-27 14:10, 09082fe5, presents 1369, 12 GB):** check (b) passed: 33.3 ms on all 7 presents in the window (the first logged delta, 441782575 ms, is a log artifact: last_present starts at 0); frame-0.png is the intro face shot, not blown. cuts_min 189:96,205:131,228:80,228:780,end (gs_intro: 166:..., +23 lists from the restored passes); cuts_full 20. New recorder warning: one list "was not recorded whole: its work is missing" (LEAD; not in gs_intro). Laptop pinged for the baseline.
