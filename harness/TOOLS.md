# Harness tools

> 2026-11-26 02:45: concurrent whole-file edits of this file lost several sections (dataflow, frame shot,
> scene scoring, shot trigger, pre-flight/anchor, deliverable check, VG6_UNTIL). From now on each lane documents its
> tools in ITS OWN file, harness/docs/tools/<lane>.md (only that lane edits it); this file is just the index plus the
> general sections below. Index: dataflow.md, shot.md (port), look.md (scene scoring, shot trigger, deliverable
> check), runs.md (cpuwatch: pre-flight, anchor watch, pinned SHAs, input2keys), capture.md (vrt), lab.md
> (wave_interp, capsule check), laptop.md (lap.sh, gate, Wine replay), resident.md (drops), layerplay.md.

Checked against the scripts on 25 Nov 13:40. **active** = victory-gta6 workflow; **parked** = Leonida-only (engine parked since 24 Nov 21:43), kept for a resume. Dead scripts are in `archive/` (not deleted). Rules: LANES.md.

## Run path (victory-gta6)
| Script | Usage / flags | Status |
|---|---|---|
| vg6_try.sh | `vg6_try.sh <ref\|-> <label> [N=3] [VAR=value ...]`: one runq job = build + N runs from `ref/save_menu_v1` with `ref/vg6_keys.txt`, then vg6_judge.py. Env: `VG6_SECS` (default `ref/vg6_secs.txt`), `VG6_BUILD=release`, `VG6_NO_DEFAULTS=1` (skip `ref/vg6_default_env.txt`), `VG6_PRIO=0-9`. Keep N <= 5 | active |
| deliverable_check.py | `deliverable_check.py <label> <expect...>`: did a run deliver? `capsule:<dir>` (closed + >=1 dispatch + >=1 after event), `shot:<dir>[:one]` (a shot-*/snaps.txt with pictures; `:one` = all from one frame), `scene:<name>[:<n>]` (the JUDGE line's scn has >= n, default 8, frames of it), `frames:<n>` (a saved frame >= n). vg6_try.sh --job runs it after the judge with `VG6_EXPECT=<list>` (env or VAR=value) plus defaults from the switches (VICTORY_CAPSULE, VICTORY_SHOT [+ONE_FRAME], VG6_SCENES_UPTO); a miss writes `DELIVERABLE MISSING <kind> <why> (<label>)` to vg6_history.txt and the job exits rc 4 | active |
| vg6_run.sh | `vg6_run.sh <label> [secs=240] [VAR=value ...]`: one exclusive judged run, line in vg6_history.txt. Env: `VG6_REF`, `VG6_SAVE`, `VG6_BUILD`, `VG6_WARM`, `VG6_WARM_SECS`, `VG6_WRAP`, `VG6_LOG_W` | active |
| stop_watch.py | `VG6_STOP_AT=f<frame>\|world+<s>` (any vg6_try/vg6_run run; lead 11-28): ends the run cleanly once its verdict has what it needs (history line "ENDED: stop at ..."); judged as a capped run. Use: latch runs `f2900` (latch_detect needs ~20 shots from f2300), smokes `world+150` (play_smoke.sh default), scene checks ~60 s into the scene. Port. | active |
| run_vg6.sh | Thin wrapper kept for old job lines; = vg6_run.sh with `VG6_SAVE` defaulting to the reference save | active (compat) |
| preflight.sh | Called by vg6_try.sh's job after the build (ARCH_V2 P2): refuses the run (exit 3, "TRY <label>: refused by pre-flight") if the exe is not the ref's build or a known-crash rule matches (`preflight_rules.txt`: env regex, safe-if `code:`/`env:`/`!env:`, reason; e.g. VICTORY_BVH_BUILDER=1 needs thread-limit code); warns when `.gate/<sha>` (written by `lap.sh gate`) is FAIL or missing. `VG6_PREFLIGHT=warn` runs anyway. Lines go to test_out/try_<label>.txt | active |
| anchor_watch.py | Started by vg6_run.sh for every run (ARCH_V2 P3; `VG6_ANCHOR=0` off, warm-ups off). Uses the log's own timestamps and frame numbers. Stops a run that stalls (no progress for max(VG6_STALL_MIN=120 s, 20 x ms/frame)), has no world by f=VG6_WORLD_MAX (3200), or, from world+VG6_SLOW_AFTER (120 s) on, at the ms/frame of a trailing VG6_SLOW_WINDOW (60 s) window projects the anchor (world+VG6_ANCHOR_AFTER=200) past VG6_ANCHOR_SLACK (2.5) x the run's length. Log `vg6run-abort ...`, history `ENDED: ABORT ...`. `anchor_watch.py --replay <log> <secs>` tests the rules on a finished log (replayed over all 233 judged logs: 0 false aborts of OK/QOK, 1 DIFF diag at 11 s/frame). Capture runs: anchor only with VG6_ANCHOR_FRAME=<n>; quick runs: stall/world only | active |
| vg6_build.sh | `[VG6_BUILD=diag\|release] vg6_build.sh <ref>` builds into the firewalled run exe `ext/VIctory/target/release/victory.exe` | active |
| vg6_judge.py | Verdict per run (alive, fps, TDR, image diff); LIVE side A/B lines for in-run A/B runs (section below) | active |
| runq.sh | `add [-p 0-9] <label> <cmd...>` (0 first, default 5), `daemon`, `ls`; one line per job in runq_history.txt | active |
| stall_watch.sh | Exits (wakes the lead) when jobs wait with no game and no EXCLUSIVE for 5 min, or victory.exe lives > 15 min | active |
| runwatch.sh | ALERT every 5 min if no game while jobs wait, or no run for 20 min | active (overlaps stall_watch.sh) |
| buildlock.sh | `buildlock.sh <cmd...>`: one heavy build at a time, priorities, preemption | active |
| gamelock.sh | Game-run slots with RAM gate (`--heavy` = 2 slots); used by play_vg6.sh and the Leonida scripts | active |
| play_vg6.sh | User play: rebuilds `local/play` if needed, then plays (called by `../PLAY_GTA6.cmd`) | active |
| res_sampler.sh / .ps1 | `start\|stop <label>`: 1 s memory timeline `ext/res_<label>.csv` (called by vg6_run.sh) | active |
| res_plot.py | `res_plot.py <label...>`: PNG timeline `ext/shots/vg6_<label>/resources.png` | active |
| memwatch.ps1 | `-MinFreeGB 4 -IntervalSec 20`: exits when free RAM drops below the threshold | active |

## In-run A/B: live switches (tooling lane 11-29, local/cg-live; notes lanes/live.md)
RT runs vary 40-60 % run to run; flipping a switch INSIDE one run compares both sides in the same save and scene.
- Build: local/cg-live (victory-gpu `live.rs`; any build kind). Without the two variables below nothing changes.
- `VICTORY_LIVE_AT="f1900:VICTORY_PLACED_FILLS=0;f2600:VICTORY_PLACED_FILLS=1"`: changes at presented frame numbers
  (`f` optional; `;` between items). Harness: `VG6_LIVE_AT=... bash vg6_try.sh <ref> <label> 1 ...` (or the same
  as a `VICTORY_LIVE_AT=...` argument).
- `VICTORY_LIVE_FILE=<path>`: lines `VICTORY_X=value` (`#` comments), read again once a second; only an edited value
  counts (so the file and LIVE_AT do not fight). For the player: set it in the launcher, edit the file while playing.
  `live_set.sh VICTORY_X=v | --toggle VICTORY_X | --show` writes it atomically (default ext/live_settings.txt; a hotkey can run it).
- Log: `live: start VICTORY_PLACED_ORDER=1 VICTORY_PLACED_FILLS=1 (...)` once, then one line per change
  `live: frame=N VICTORY_X old->new (VICTORY_LIVE_AT|VICTORY_LIVE_FILE)`; a name that is not live is warned and left out.
- Live now: VICTORY_PLACED_ORDER, VICTORY_PLACED_FILLS (both decided per use; mixing values inside a submission
  only refuses more). Joining: one `LIVE` entry (name + start rule) and `live::on/value` first in the reader; ready
  for VICTORY_FAULTS_SAFE / VICTORY_FAULTS_ALL (memory.rs, cg-rtsafe/rtsafenotes: per-fault decisions).
- Start-up only (do not join without a settle point): VICTORY_LATE_WAIT / VICTORY_RELAY (relay thread, flights in the
  air carry their stage, present path), VICTORY_CARD_STEPS (flight bookkeeping), VICTORY_FAULT_NOTES_WAVE (baked into
  translated programs and the cache), VICTORY_ARENAS_MB (reserved at start), VICTORY_FRAMEGEN / VICTORY_DLSS
  (Streamline setup; FG has Ctrl+Alt+G), VICTORY_BVH_BUILDER, VICTORY_GPU_TIMING, VICTORY_D3D12_* (device creation).
- Judge: vg6_judge.py prints `LIVE <label> seg<i> <side> ...`, `LIVE <label> side A|B [values] ...` and
  `LIVE <label> B-A: ...` after the JUDGE/SCORE lines (also in vg6_history.txt). Side A = start values. Per side:
  ms/f from the saved frames' times (every 8th frame, exact frame numbers) with med/p90 of 8-frame steps, card busy
  (ms/f minus the 1-s "nothing of ours queued"), waits (1-s "waiting for flights"), prep/gpu/back/settle/watch of
  5-s lines wholly inside, black %, luma, best real-scene scores. Left out: before world+60 s (`--live-warm S`) and
  the first 60 frames after each change (`--live-settle N`), and segment 0 if shorter than 20 s (world load).
  Also `refused/f` (card-steps "submissions refused and waited": shows a PLACED_* switch really flipped).
  cpu lane 11-30: per side also `1-s prep` / `refreshes` (1-s preparing line: works for short segments) and, with
  the frame-time lines' times (local/cpu10 63b355de+), p99 / 1% low / >50 / >100 ms per side. VICTORY_PASSES_HOT is live (cpu10).
- Read the MEDIAN first: A/A on old runs (fake changes, nothing switched; rtpfill1-3, rtppo1-2) gives B-A
  ms/f mean +1.2..+6.6 / median +0.9..+2.6 with one A-B-A at f1900/f2600 (scene drift: cutscene, hint, fades);
  alternating every 96 frames mean -2.2..+5.0 / median +0.2..+0.5 (every 48: median -1.1..+0.5). Card busy
  is only usable with segments >= ~10 s (1-s lines).
- Proof (lanes/live.md): livealt1, PLACED_FILLS alternating every 120 frames: B-A +1.7..+2.3 ms/f, waits +4 ms;
  livefill1 (one B block f1900-2600) hid it (-0.4 ms/f). Prefer alternating schedules (every 96-160 frames, settle 16-32).
- Offline A/A check of the split: fake live lines injected into an old run log (the lane's scratch live_judge_test.py).

## Capture and analysis
| Script | Usage | Status |
|---|---|---|
| rdc_capture.sh / .py | `VG6_WRAP="bash harness/rdc_capture.sh <out.rdc> <frame> --"`: one-frame RenderDoc capture of the host D3D12 stream | active |
| rdc_report.sh / .py | Report for a capture: top-50 event durations, draws per pass, targets as PNG, into `<rdc>_report/` | active |
| rdc.sh | rdc-cli with the venv and RenderDoc 1.47 Python module | active |
| nsys_wrap.sh | VG6_WRAP target: Nsight Systems, `NSYS_DELAY`/`NSYS_DUR`, output `ext/caps/nsys_<time>.nsys-rep` | active |
| nsys_pcie.sh (+ _metrics, _nometrics) | VG6_WRAP targets: PCIe/SM metrics at 10 kHz; `_nometrics` needs no counter permission | active |
| sym.py | Symbolize `module+0xOFF` with a PDB | active |
| ghidra_strings.sh | `ghidra_strings.sh <out> <max refs> <regex...>`: defined strings of the exe matching (case-insensitive) with the code referencing them (ghidra/StringXrefs.java, ghidra_deep, ~10 s). Output outside any repo (e.g. `scratch_q/`) | active |
| ghidra_refs.sh | `ghidra_refs.sh <out> <rva...>`: who reads/writes/calls each RVA (a global flag, a table; ghidra/DataRefs.java). Decompile a hit with ghidra_q.sh | active |
| save_versions.sh | `save_versions.sh <data dir> [<ref save dir>]`: one line of save container versions/sizes/mtimes, `ck=1` when the title wrote a new version (`(was vN,KBdiff)`); vg6_run.sh logs it after every run (`vg6run-saves`, history `ck=`) | active |
| input2keys.py | `input2keys.py <playrec>/input.log [--from S --to S] [--world-ms MS] [--thr 0.5] [--out f]`: a recorded session (VICTORY_INPUT_LOG) as a VICTORY_KEYS script (buttons, triggers and sticks as digital keys; summary of what is lost). The prologue session = 377 entries, 6.3 KB | active |
| cpuwatch_sym.py | `cpuwatch_sym.py <run log>` or `--rva <hex...>`: title RVAs of a VICTORY_CPU_WATCH log to Ghidra functions (ghidra_deep, read-only); see "CPU write watch" below | active |
| bcpack_tables_diff.py | Compare BCPack tables with VIctory's layout | active (local analysis) |
| gamectl.sh | `start [--victory]`, pad input, screenshots of a running game | active (vg6), parked (Leonida) |
| upstream_watch.sh | Every 15 min `git fetch` the upstreams; news appended to UPSTREAM.md | active |
| xr.sh / xr_scrub.py | `xr.sh <name> <prompt-file>`: Copilot research in a scrubbed sandbox `%USERPROFILE%\xresearch\<name>` | active |
| board.sh | One-screen machine and lane state | active |
| scene_score.py | `scene_score.py <run label or frames folder> <all\|prologue\|intro\|video:T0-T1[@fps]\|stills dir> [--mode story\|seq\|pool] [--top K] [--hints F]`: our frames vs the user's video. story (default for all/prologue): every frame labelled with a scene of the library `ref/scenes.tsv` in story order (structure + colour histogram, monotone; 21-22/23 hand-labelled session frames right), per scene the luma/shadow/highlight/colour gaps vs the scene's reference median (pose-independent) plus side-by-sides; seq: cutscenes aligned by content (intro); pool: best match anywhere, `--hints` windows per frame. Out: test_out/scene_<ref>_<ours>/index.html. The judge calls `story_scores` for every run: history `scn <scene>:n/s/dL/da/db/k` and scorecard `g_<scene>` (dE gap, corr, n>=8) / `s_<scene>` (structure, info); a run's reachable scenes = `VG6_SCENES_UPTO=<scene>` on its env line (default cell). `intro_score.py <label>` = the intro preset. Video frames and library features cached in ext/intro_ref | active (look lane) |

## Leonida (parked)
run_env.sh (shared env), smoke.sh, checkpoints.sh/.py, ctest_gate.sh (quarantine: TEST_QUARANTINE.md), gate3.sh, merge_batch.sh, combined_dump.sh + screen_watch.py, ab_lazy.sh, bisect.sh / bisect2.sh (results in bisect*_results.txt), soak.sh, ghidra_q.sh.

## Archived (`archive/`, 25 Nov)
run.sh (superseded by smoke.sh), play.sh/play.cmd/play_victory.cmd (superseded by PLAY_GTA6.cmd), vg6_matrix_report.sh (24 Nov matrix only), watch_prs.py + seen_*.json/txt, meshfault_scan.py (cause fixed), fixnl.py (one-off), empty bisect2.log/soak.log. Leonida-era reviews and designs: `archive/leonida/`.

## Moved to per-lane files
Frame shot and triggers: docs/tools/shot.md + look.md. Defect-to-pass, frame atlas, dataflow: docs/tools/dataflow.md. CPU write watch, pre-flight, anchor watch, pokes: docs/tools/runs.md. Scene scoring, deliverable check: docs/tools/look.md. Memory tools: docs/tools/resident.md. Layer replay: docs/tools/layerplay.md.

## Data, not scripts
`pipeline_cache*.bin`: Leonida corpora, 1.8 GB total (v1 161 MB, v2 174, v3 494 = default there, v3a 634, v4 353). `missing_shaders.txt` 12 MB. `__pycache__/` is generated. Cleanup candidates (test_out 2.8 GB, ext/shots ~400 MB stale): HYGIENE.md.
`harness/dash.py`: read-only queue/run/build dashboard for a narrow tmux pane (`python harness/dash.py`, `--once` prints once).
- `xr_iter.sh <name> <feedback.md>`: next iteration of a sandboxed Copilot job (xresearch/<name>). Feedback must be generic (same word check as prompts); Copilot answers in CHANGES_<n>.md. Integrators copy the deliverable out to their own worktree before building or running it.

## Capsules (vrt): docs/tools/capture.md
Capture switches (VICTORY_CAPSULE*, VG6_UNTIL=capture, VICTORY_TITLE_WATCHDOG=0), capsule contents, the one-command
check (harness/capsule_check.sh: interp on the laptop, card replay), replay and inspect tools.
`VG6_UNTIL=frame` (look lane, 26 Nov): the VG6_UNTIL=capture watcher (docs/tools/capture.md) without a capsule: `VG6_MAX_FRAME`, `VG6_STALL`, `VG6_UNTIL_CAP` only. Frame progress also comes from saved `frame-N.png` lines, so with sparse saves at low fps raise `VG6_STALL`.

## Replay gate noise (T3, lab 2026-11-28; replay_gate_verdict.py + rec_diff.py, details docs/tools/look.md)
- The noise mask is the A/A of the baseline (base + RG_AA-1 replays, aa/mask.json). Two more rules on top of it:
- **Earlier gates' noise:** the verdict passes the `RG_NOISE_RUNS` (default 8; 0 = off) latest other gate runs of the
  frame (runs/<sha9> with diff/rec_diff.json, by its mtime) as `rec_diff.py --noisy-from`. A texture that one of
  their OWN masks called noisy is skipped as "noisy in an earlier A/A" (json `noisy_earlier`). It does not chain,
  because only their `noisy` list is read. Why: gs2_intro #42680 at 225:796 was noisy in 8 earlier gates and
  CHANGED under one 3-replay mask.
- **Moved image:** "pixels changed N% (same statistics)" counts only above max(0.5, 3 x the texture's A/A picture
  difference). That difference is the mask's `pix`: % of pixels moved by more than 8 levels between baseline replays.
  Why: the final gs2_intro image moved 1.3-5.5% in every gate and 3.2% in A/A itself (pix 6.0%).
- Still catches a real change: cg-mouths ee2d532f2 on gs_intro, re-judged under both rules, is CHANGED from the same
  cut 204:80 (9 textures; was 12). The 3 it drops were moved images within A/A noise: #46308, final, 0.87% vs pix 0.94%;
  #1661/#1662 1.21% vs pix 0.98%.
- **Timing against this gate's own baseline replay:** after each frame's candidate run, `replay_gate.sh`'s
  `base_timing` makes one timing replay of the BASELINE shaders with the same tool, into `runs/<sha9>.basenow`
  (`RG_BASE_NOW=0` skips it; about 1 min a frame). The verdict moves the A/A window by that replay's distance from
  the A/A mean, then applies the old rule (WORSE above the moved max plus the A/A spread). Why: gs2_intro was +1.7%
  for two unrelated commits (PF 41.46, u27 41.42) against an A/A of 40.64-40.86 measured hours earlier. Its candidates
  ran 40.44-41.94 over a day, and the replay tool is rebuilt with cgbase. Finished gates re-timed with
  `lab_retime.sh <run>...` (the original timing kept as timing.gate.tsv).
- **`RG_ACCEPT_TIMING=1`** (with `--save` and `RG_SIGNOFF`): a verdict whose only failures are "FAIL (timing)"
  frames saves as CHANGED. It is for a base whose cost was decided (PF default, +1.7% on gs2_intro). A frame with any
  other failure still blocks the save.
- **Frames with no translation change are not replayed** (plain gates only, not --save/--control; `RG_SKIP_SAME=0`
  replays them anyway): `same_translations` retranslates the frame with the candidate (shaders/<sha9>, as before).
  If `diff -rq` finds that directory byte-identical to the baseline's shaders/<base9>, the frame gets
  runs/<sha9>/same_translations.txt and the verdict "PASS / SAME (no translation change), not replayed". It is skipped
  because T3 replays the candidate's translations with the cgbase replay tool, so identical DXIL means identical
  input. Frames with at least one changed program are replayed as before, with the fresh baseline timing. Check
  11-28: u27 34b8afc88 is NOT all-same (a06ef09446bd6e70 differs in all 4 frames: its e895effe v_exp_f16 rounding),
  so it replays; PF differs in 13-19 programs a frame.
- A mask without `pix` (written before this) keeps the 0.5% rule: regenerate it from the same replays with
  `rec_diff.py <base> <aa2> --aa <aa2> <aa3> --mask-out aa/mask.json` (done for gs2_* on 11-28).

- **No T3 for test-only or docs-only commits** (lead 11-28): T3 replays the frame with the candidate's translations
  and cannot see a test file or a doc, so such a gate is ~20 min of GPU a frame for nothing (rgate-c84731ca0,
  2a823ca61, a44e9f963 parked). offline_check.sh skips T3 by itself when a commit's own change is only tests/,
  benches/, docs/, *_test(s).rs, *.md or harness/ (T3 state "SKIPPED test/docs-only ..."). Not caught: a
  #[cfg(test)] module inside a code file (as 2a823ca6): park that rgate by hand. The next real merge's gate covers the tip.
## Linux worker (laptop): docs/tools/laptop.md
`bash harness/lap.sh gate <ref>` (offline gate, PASS marker in harness/.gate/<sha>), `test`, `sync-src`, `replay`
(GPU replay under Wine on the laptop's 4070), `sync-cap`, `run`, `get`, `status`.

## Frame shot additions (port; belongs in docs/tools/shot.md)
- Per-draw pictures: `VICTORY_SHOT_TEXTURE=<w>x<h>f<format>` (e.g. `2560x1440f10`) takes a picture of every texture of that size and format
  after each draw that writes it as a render target, up to 512 a frame. Use it with `VICTORY_SHOT_ONE_FRAME=1` (all pictures of one frame;
  the cap is then half the free memory). It is on local/shot (b546f8d).
- snaps.txt now ends with `line` and `stamp`: the SNAP line in events.txt and its timestamp place. Order pictures by stamp
  (snap n numbers follow recording order, not the card's).
## shot_trigger additions (verify lane 11-30; notes lanes/goldens.md)
- `--ref` / env `VG6_SHOT_REF` (default all = video 380-940 s): `video:940-1240` recognises the user-save scenes added to
  ref/scenes.tsv after `alley` (arrest, station, lucia, counselor, montage, bridge, montage2, boat). `--lead` / env
  `VG6_SHOT_LEAD` (default 0.02): how far the target must lead the next scene (0.15 for counselor/bridge).
- Latency: it now waits only for frames younger than 0.3 s and polls every 0.25 s (it was 0.3 s per frame plus a 1 s poll,
  which put it 5 s behind the game).
- pace_win.py / pace_table.py / pace_calm.py / pace_hitch.py (12-01, memory lane): per-5-s window stats, 2-per-side table, calm-window filter (walkers < 15 ms/f), hitch finder; see lanes/xmem.md frame pacing.
- rt_named.py / rt_wsheet.py (12-01, RT lane): no-copy page classes per window; walker picture sheet. See lanes/hwrt.md.
- rt_rlo.py (12-01, RT lane): LIMIT_COUNT / land-order windows parser. See lanes/hwrt.md.
- xmem_slots.py / xmem_boatdiff.py (12-01, memory lane): slot census windows; boat-vs-calm periodic-line diff. See lanes/xmem.md.
