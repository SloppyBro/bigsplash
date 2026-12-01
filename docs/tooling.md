# Test harness, checks, measurement traps

## Running the game

- Only through the queue: `harness/runq.sh` (daemon), jobs added by `harness/vg6_try.sh <ref> <label> [N] [VAR=v ...]`
  (build + N runs + judge) or `harness/switches_smoke.sh <ref> <label> [VAR=v ...]` (only the switches given, the
  launcher env). Priority `VG6_PRIO` 0-9; stop with `harness/runq_stop.sh <label>`; park by moving the job file to
  `.runq/parked/`. History: `harness/runq_history.txt`, `harness/vg6_history.txt`, outputs `harness/.runq/done/`.
- Saves: copies under `harness/ref/` (`save_user_1128`, `save_menu_v1`); `VG6_STOP_AT=world+280` or `fNNNN`.
- The user's play launchers write `.slots/PLAYING`; the queue never kills a game it didn't start.
- In-run A/B: `VICTORY_LIVE_AT="f1900:VAR=0;f2600:VAR=1"` switches live switches inside one run.

## Checks before a build reaches the user

| Gate | What | Blind to |
|---|---|---|
| T1 | translate the shader corpus, validate ("0 lost") (laptop) | runtime behaviour |
| T3 | replay recorded golden frames, compare textures (`replay_gate.sh`; noise from an A/A run) | host memory path, uploads, descriptors (replays play recorded memory) |
| T4 | GPU coherence scenarios on WARP (`t4_check.sh`) | the game |
| smoke | user-save and menu runs with the launcher env; check the feature's log lines | |

## Measuring

- Judge (`vg6_judge.py`): ms/f over the judge window, 5-s-window w90/worst, stage times (prep, gpu, settle, back,
  watch, moves, guards, fetch), and since play-rt12 the frame-time line: avg fps, p50, p99, worst, 1 % low, >50/>100 ms.
- Profiler (`VICTORY_PROFILE=1`, ~0.4 ms/f): card time by pass and kind, card memory by holder; CPU sampler (fixed).
- Mechanism counters (examples): slot census, `VICTORY_LIMIT_COUNT`, fill check, GI watch, settle split by caller,
  flip/cap waits, packed-structure counts, builder fault pages.
- Capsules: capture one dispatch's inputs; replay on the card and on the CPU interpreter (`wave_interp`, laptop);
  register taps to bisect. Defaults: `CAPSULE_AFTER_DECLARED=0`, `READ_TEXTURE_EVERY=1`.
- Picture tools (`harness/tools/`): `match_sheet.py` (console stills vs run), `facesheet.py`, `rtc_matchluma.py`
  (office luma vs console), `rtc_flips.py` / `rtc_popluma.py` / `rtc_sawtooth.py` (flicker), `rt_limit.py`,
  `pace_*.py`, `xmem_*.py`.

## Traps (each cost us at least one wrong verdict)

1. Frame generation counts only with the display on and the window in front.
2. Harness screenshots drained the GPU every 8th frame before play-rt12: compare only runs with the same capture mode.
3. The judge's `gpu` stage is the submit thread's wait, not card busy time.
4. RT runs vary 40-60 % run to run: 2 runs per side, or in-run toggles; n=1 is not a verdict.
5. A cold shader cache after a translator change inflates the first run.
6. A run without RT structures looks fast and bright: check packed counts.
7. Diagnostics change timing (node sampling slows walkers 5x; the sampler inflated a mapping call to 944 ms).
8. The CPU interpreter must use the title's float mode.
9. User input or other apps (browser) during a run.
10. Face and flicker symptoms are intermittent (~40-50 %): judge by mechanism counters, not by eye on 2 runs.

## Playing other builds: `RUN_GTA6.cmd`

A small window (`harness/run_menu.ps1`): build (mine, VIctory-NVIDIA, Foxhound, Whiplash, DexNom, Kelvaroq, mandy),
console, output size, DLSS mode, ray tracing, frame generation. Options a build has no switch for are greyed out (table
at the top of the script). Upstream sources: `ext/up/<name>` (latest `origin/main`, refresh with
`bash harness/up_build.sh --fetch`), built by `harness/up_build.sh`. Every build except mandy runs from the firewalled
exe path, so it stays offline; the harness rebuilds ours when it next needs it (`victory.ref`).
