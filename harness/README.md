# harness/: what is where (updated 2026-11-29)

Goal: a faithful, Xbox-like, playable port of the title's Xbox Series build on this PC (RTX 4080 SUPER), via our fork
of the translation layer on the CGBJ base (local/cgbase in ext/victory-gta6). Private use; commits stay local.

## Start here
| File | What it is | Owner |
|---|---|---|
| STATUS.md | Current state: builds, lanes, open issues, the rules every lane follows | lead |
| PLAN.md | The plan: areas A-H, next bundle, order of work (start here) | lead |
| PRIORITIES.md | Goal, how we work, builds, settled decisions | lead |
| SCORECARD.md | What the user sees: symptoms and their state (resolved as streams land) | lead |
| HARVEST.md | Upstream picks and ideas, ranked, with verdicts | lead |
| LEAD_BACKLOG.md | The lead's ranked open items | lead |
| TECH_PLAN.md | The technical plan: correctness by stage, the speed picture, the verification ladder T0-T6 | lead/arch |
| RENDER_MODEL.md | How the title renders a frame (passes, memory, RT), and our known gaps | arch/lab |
| CGBASE_PLAN.md | The CGBJ-base plan: items A1-A22, upstream intake U1-U25 (what we took, from where, why) | lead/port |

## Verification and tools
| File | What it is |
|---|---|
| GOLDEN_FRAMES.md | The recorded golden frames (gs2_intro, gs2_cell, gs2_water, gs2_window), how they were made, their baselines |
| PASS_LEDGER.md | Per-pass verdicts and sign-offs (L-numbers), e.g. the LOD-0 shortcut, 2cc4c197 |
| TOOLS.md, docs/tools/*.md | Tool docs per lane: capture.md (vrt), dataflow.md, laptop.md, look.md, ... (replay, rec_diff, contracts, slot_types, latch_detect, ab_shots) |
| TEST_QUARANTINE.md, ref/t0_known_failures.txt | Known test failures and flaky tests |
| FRAME_ATLAS.md, FACTS.md | Older frame atlas and fact sheet (still referenced by scripts) |

## Feature lanes
| File | What it is |
|---|---|
| DLSS_FG.md | DLSS SR + frame generation design, switches, measurements |
| RT_WATCH.md, RT_GAP.md | Upstream ray-tracing watch (DexNom etc.) and our RT gap analysis |
| BACKLOG.md | Interp/translator backlog items parked with reasons |
| notes_lab.md | Lab lane notes |
| lanes/<lane>.md | Active lanes (11-29): rtc (RT correctness), dlss (FG / play-rt6), live (live toggles), cpu, res, rtperf (RT speed handover), rt, vnv, harvest. Stopped lanes: lanes/archive/ |

## Upstream
UPSTREAM.md (auto log, close watch every 15 min), UPSTREAM_SLOW.md (daily). upstream_watch.sh lists the repos.
Close: Marvisak/VIctory, fxceless/victory-gta6, DexNom, trustno1-coder/VIctory-NVIDIA, Peppacodes/playablegames-peppa,
readmet3xt-lab/foxhound, stellarr-studio/kelvaroq, darkworldhm. Gone from GitHub (local backups in ext/*_backup_*.bundle):
codec-d/cool_fox (CGBJ), Belobug, avatarmanz.

## Key scripts
runq.sh (job queue daemon), runq_stop.sh (stop a job completely), vg6_try.sh (queue a game run), vg6_build.sh,
play_vg6.sh + ../PLAY_GTA6.cmd (the user's launcher), play_smoke.sh (smoke start), replay_gate.sh (T3),
offline_check.sh (T1+T3+T4 per commit), t4_check.sh, lap.sh (laptop gate), stallwatch.sh (lead's stall/idle alarm),
upstream_watch.sh, keepawake.ps1.

## archive/
Plans, reviews and status files from 11-23..11-27 that are superseded. Kept for history; don't plan from them.

## Cleanup 2026-11-27 (where things went)
- Full ref backup: ext/vg6_all_refs_backup_20261127.bundle.
- Old branches: refs/archive/<name> in ext/victory-gta6 (`git for-each-ref refs/archive`; restore with
  `git branch <name> refs/archive/<name>`). 54 live branches remain; 31 worktrees remain (the active lanes').
- Old run logs/leftovers (before 11-26 12:00): ext/_old_runs/. Script backup copies (*.old.*): harness/archive/old_versions/.
- UPSTREAM.md rotated (old log: archive/UPSTREAM_until_11-27.md).
