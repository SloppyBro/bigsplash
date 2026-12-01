# STATUS (lead only; short). Rewritten 2026-11-29 19:00. Older: archive/STATUS_until_11-29.md.
Read first: README.md. Plan: PRIORITIES.md. Symptoms: SCORECARD.md. Backlog: LEAD_BACKLOG.md. Upstream: HARVEST.md.

## Now (updated 11-30 13:30)
- Play build: play-rt8 a0c60baa (PLAY_GTA6_RT.cmd FG off, PLAY_GTA6_RT_FG.cmd FG on; PLAY_GTA6_RT6.cmd fallback).
- Plan: PLAN.md (areas A-H). In flight: play-rt9 bundle (5d4f8167 = play-rt8 + H5 + BVH_SIZE_ANSWER + list trail) on
  hold for a face-colour regression (magenta/green/rainbow faces), bisect running; switch-defaults lane (cg-defaults
  slower, finding which setting). Next: resolution + Series X.
- The user plays/watches at times: never kill a game you didn't start; Defender real-time scanning is off (user 11-30).

## Open known issues (by system; symptoms in SCORECARD.md)
1. RT builder headers garbage on dynamic structures (compacted size read too early): fixed by BVH_SIZE_ANSWER (in play-rt9).
2. RT walkers ~3x the console's work per traversal step (directory lookups + raw loads).
3. VRAM at 14-15 of 15 GB; the texture loader refills what eviction frees.
4. Series X: title picks its own TAA (no upscaler) unless the S check passes; RT broken there.

## Rules (all lanes)
- PROCESS: at most 3 workers; one focus; reports are verdicts/blockers, <=5 lines; hand over at ~250k tokens.
- GPU queue: p1 = a build headed to the user, or a run that unblocks the focus today; else p2. <=2 queued per lane.
- Commits local only; never push (except the user's private big-splash backup, by the lead), no PR, no comments.
  Trailer lines as in the session; provenance line for every ported commit.
- Only the firewalled ext/VIctory/target/release/victory.exe runs the game, via the harness. Never online.
- Queue ONLY via vg6_try.sh / lane scripts. Stop ONLY via `bash runq_stop.sh <label>`.
- NEVER kill the user's game: play_vg6.sh writes .slots/PLAYING; runq_stop leaves the game alone while it lives
  (incident 11-29 17:08: a stop killed the user's game).
- Laptop lane names must not equal a lock name (cpu, data, git, gpu, slot*): lap.sh renames them (11-29 deadlock).
- Replays only as exclusive runq jobs. While a game runs: no heavy CPU except Idle priority -j 2; prefer the laptop.
- Edit shared scripts atomically (temp + mv, old copy in archive/old_versions). Check a name is free before creating.
- Backslash edits via the Write tool, then grep for control characters.
- One CARGO_TARGET_DIR per worktree when comparing two builds.
- SMOKE START before any build reaches the user (play_smoke.sh with the launcher env + the feature's log lines).
- Measurement: FG counts only with the display on and the game in front; warmth = console-match score + a look,
  not R/B alone; RT runs vary 40-60% run to run (>= 2 a side, or live toggles).
- T3 is blind to host memory-path/descriptor changes: their gate is T4 + game runs.
- Evidence before claims: quote the log line or number; report each result once.
- Disk floor 40 GB free on C:. Laptop: ~/sandbox only; the lead prunes sandbox tgt/gate dirs older than 2 days when / passes 95 % (11-30 19:30: full disk blocked every lap gate; 144 stale dirs removed, 91 GB free). Never touch anything outside ~/sandbox. No ambient/gamma hacks; no decryption/protection workarounds; never touch gameos.xvd;
  never commit game data, keys or SDKs. Saves: copies only, under harness/ref.
- No OS/system settings changes without the user's OK.
- 11-30 ~20:00-23:55: user had a browser open (user FYI, no re-checks): ms/f from runs in that window are slightly approximate; verdicts stand.
- 11-30 08:19: user opened a browser for a while: ms/f from runs starting now until the user says done are approximate (picture checks fine).
- HARNESS INFLATION (12-01 02:30, xbk1): runs that capture frames (every 8th world frame) drain the queue synchronously at the present (~40 ms on 1 frame in 8, ~5 ms/f): harness ms/f, p99 and >100 ms counts are inflated vs the user launchers until async capture read-back lands (memory lane). Compare runs only against runs with the same capture setting.
- EFFICIENCY RULE (user 11-30 15:05, "re-running things 4 times is killing our progress"): judge fixes by a MECHANISM counter (the log line that counts the bug's cause) wherever one exists, not by symptom frequency. Base evidence already on disk is reused, not re-run. Symptom A/Bs only when no counter exists: 2 runs a side, more only if 2 disagree. Shorter runs (VG6_STOP_AT just past the scene) when the scene is early.
