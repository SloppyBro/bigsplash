# Linux worker: the laptop for the offline loop (laptop lane; only this lane edits this file)

`ssh laptop`: Ubuntu 24.04, 22 cores, 62 GB, RTX 4070 Laptop 8 GB plus an Intel iGPU.

Everything lives in `~/sandbox` there:
- `env.sh`: own rustup/cargo, the mold linker, `TMPDIR`/`TMP`/`TEMP` = `~/sandbox/tmp`, `VICTORY_DXIL`.
- `git` (bare), the worktrees `wt/<lane>` and the build dirs `tgt/<lane>`.
- `data/`: shaders_v1, `rtb/cont`, `caps/`, `golden.txt`, `gate_corpus.txt`.
- `baseline/`, `gate/<lane>/`, `replay/<lane>/<cap>/`.
- `wine/`: the Wine prefix, vkd3d-proton (master build in `wine/vkd3d-master`), DXVK, `replay.sh`, run dirs.
- `dxc/`: DXC 1.9.2602 Linux, the same build as the SDK's dxil.dll.
- `build/`: dxil-spirv, built standalone, and vkd3d-proton master.
- `farm/`: the differential farm.

Rules:
- Nothing outside ~/sandbox and no sudo. Temp files go to ~/sandbox/tmp.
- Never copy game binaries, keys, xvd files or the dumps there, and never run the game there.
- Edit `lap.sh` atomically. Write `lap.sh.tmp`, check it with `bash -n`, then `mv lap.sh lap.sh.old.<t>`, then `mv lap.sh.tmp lap.sh`.

## Lanes, slots, locks
- `LAP_LANE=<name>` picks the lane. For sync-src/test/gate it defaults to the ref's name with `local/` dropped (e.g. `train-6b`); for `run`/`replay`/`status` it defaults to `linux-tools`.
- Each lane has its own worktree, target dir and lock. `run` takes the lane lock shared.
- Builds and tests take one of `LAP_SLOTS` (2) machine-wide slots, at `-j LAP_JOBS` (10) each, so concurrent lanes cannot starve each other.
- Gate steps take `locks/cpu.lock`; replays take `locks/gpu.lock`.
- The farm runs at nice 19 and only while nothing else holds a slot or a lock.

## Commands (`bash harness/lap.sh ...`)
- **`gate [--save] <ref>`: the offline gate. Run it before queuing a game run.** It syncs and builds the ref, then runs over the gate corpus (`data/gate_corpus.txt`: shaders_v1 plus the 52 builder DLL containers that store and do atomics by address):
  - `translate --validate --list` at host wave 32;
  - `wave_interp regress` over the golden capsules (`data/golden.txt`: cap3d, cap3f);
  - `dataflow index`.

  It prints `GATE <ref>: PASS|FAIL` (exit 0/1) against `~/sandbox/baseline`, which `gate --save local/main` makes (now local/main 1d37dfc: 2704 of 2717 validate, cap3d regress ok 20 / DIFF 6 / no-after 16 / FAILED 60).
  - FAIL: a shader that validated in the baseline no longer does (listed by hash), or regress verdicts got worse, or a regress error is new.
  - Also reported: shaders gained, translations changed (output hash `~`), dataflow accesses changed.
  - Exactly the marked commit (REVIEW_CODE2 #13): the sync, the build and the gate run in ONE remote session under the lane lock.
    - The bundle is named by SHA. The fetched ref and HEAD are checked against the SHA.
    - Gate commits the ref lacks are committed on the laptop as `lap gate <sha>` and checked to be the only commits on top (`gate/<lane>/tested.txt`).
    - Every local step stops the run on failure.
  - Verdict per commit: `harness/.gate/<full sha>`, read by vg6_try's pre-flight (cpuwatch).
    - First line: `PASS|FAIL <ref> <time> <sha> baseline=<ref@sha>`, then the summary lines.
    - Written only for rc 0 (PASS), 1 (FAIL) and 4 (build FAIL). ssh or transport failures write nothing.
  - Takes 60-80 s. Results in `~/sandbox/gate/<lane>/` (`lap.sh get gate/<lane>`).
  - wave_interp and dataflow come from the ref if it has them, else from the linux-tools lane. Regress verdicts move only with wave_interp itself, since it is the CPU reference. For trains, the gate's teeth are validate, plus the GPU replay once capsule_replay is on main.
- **`gate-full [--save] <ref>`**: the full-title stage, run on demand. It runs `translate --validate --list --jobs 20` over `data/shaders_all`: 25,889 title containers that dataflow extracted from shaders.rpf, with no rpf and no exe in it. The comparison is against `~/sandbox/baseline_full`, and results go to `gate/<lane>-full/`. The farm also runs it daily with the victory of the lane named in `data/full_lane.txt` (tools6c), writing `farm/full_nightly.txt`.
  - First run on tools6c 78d68a1 (7 min): 25,420 of 25,694 emittable programs validate.
  - Failures: 195 geometry-only (expected); 56 emit (40 "descriptor chosen by control flow"); 218 validator (71 MS output > 32768, 70 interpolation packing, 39 + 33 signature mismatch, 3 OOB coord, 2 TGSM > 32 KiB).
  - 0e247e3b and the exe-embedded programs are not in this set; the run dumps cover them.
- **`test <ref> [cargo test args]`**: syncs the ref (no build) and runs `cargo test` in the lane's worktree. The default is `--release -p victory-shader -p victory-core -p victory-formats -p victory-pipeline` (the crates that test on Linux: 174 + 11 + 25 + 4). The log goes to `~/sandbox/tgt/<lane>.test.log`. victory-gpu/hle/loader tests and the D3D12 shader tests are Windows-only; victory-pe's tests parse a PE test binary.
- **`sync-src [ref]`**: bundles the ref (default local/linux-tools), checks it out detached in the lane's worktree, applies the Linux gate commits it lacks (uncommitted), and builds `victory` plus capsule/wave_interp/trace_view when the ref has `tools/capture_replay`. `LAP_NOBUILD=1` skips the build.
  - Gate commits (`LAP_GATES`, in order):
    - 4d57209: the cfg(windows) gates on local/main, standalone, now in trains.
    - 392e22e: parallel validate.
    - 44be099 + 0630513: the capsule-branch gates.
    - 6e75f61: thread-limit's `impl Translated`.
  - New Windows-only code without a gate fails the build: add a one-line cfg(windows) commit to the list.
- **`replay <cap> [seq...]`**: card replay on the 4070 with the lane's translator. Each dispatch runs alone from the captured state (CHAIN=0), 6 at a time, 300 s each. Details below.
- **`corpus`**: refreshes `data/shaders_v2` = shaders_v1 (hard-linked) + the title programs v1 lacks. Sources are the run dumps (`VICTORY_SHADER_SAVE=<dir>` writes `<hash16>.<stage>.cdxil` on each program's first use; only the new ones are sent, from `LAP_DUMPS`, default `ext/shader_dumps`) and the golden capsules' pipeline containers. What came from where is logged in `MERGED.txt`. The script is `harness/lap/corpus_merge.py`. Then point `data/gate_corpus.txt` at shaders_v2 and re-save the baseline. shaders_v1 itself was dumped on 11-25 00:41 with `VICTORY_SHADER_SAVE`.
- **`farm start|stop|status`**: the differential farm (`harness/lap/farm.py`, details below).
- **`sync-cap ext/caps/<name>`**: copies a capsule to `data/caps/<name>` (250 MB in about 6 s). It refuses exe/dll/xvd/key files, victory_game, and dirs over `LAP_MAX_MB` (2048).
- **`run <cmd...>`**: runs in the lane's worktree with env.sh. The lane's `victory`, `wave_interp` and `capsule` are on PATH, with `$CAPS` and `$CARGO_TARGET_DIR` set. One quoted argument is run as a shell line there; several are passed as argv. Write outputs under ~/sandbox.
- **`get <path under ~/sandbox> [dir]`**, **`status`**.

## GPU replay under Wine (laptop 4070)
- Stack: Wine 9.0 (system) + vkd3d-proton **master** (71cae091, cross-built in `~/sandbox/build/vkd3d-master` with mingw + meson, `widl` from wine64-tools, `-DPATHCCH_NONE=0` for Ubuntu's older mingw headers) + DXVK **2.7.1** (dxgi). DXVK 3.x needs VK_KHR_load_store_op_none, which Wine 9.0's winevulkan lacks.
- Why master: the 3.1 release pins dxil-spirv 8b48f0e, which crashes (null post-dominator) or runs for minutes on our big shaders. dxil-spirv master b540c8a converts them in 0.03 s. On cap3f this took 3.1's 216 crashes + 33 timeouts down to 0; 325 of 329 dispatches now give verdicts.
- Wine's Vulkan needs an X driver, so each replay starts a private `Xvfb -displayfd -nolock -nolisten unix` and leaves no files.
- The prefix is `~/sandbox/wine/pfx`; the DLLs sit next to the exe (`WINEDLLOVERRIDES=d3d12,d3d12core,dxgi=n,b`).
- The NVIDIA ICD is the only one loaded (`VK_DRIVER_FILES`).
- The exe is the lane's victory-shader test binary (`--features host`), built on the laptop with mingw for x86_64-pc-windows-gnu with 256 MB stacks. The lane must hold the capsule_replay test, which only capture branches have today (linux-tools, capture, capture-lab).
- Scripts: `harness/lap/replay.sh` (one replay) and `harness/lap/replay_all.sh` (build plus a parallel census), output in `~/sandbox/replay/<lane>/<cap>/`.
- `summary.txt` has one line per seq:
  - `verdict: ...`;
  - `CRASH vkd3d`;
  - `TIMEOUT`;
  - `FAILED <panic>`.
- Windows reference for the same commit: `harness/lap/win_replay_ref.sh <cap> <out> <seq...>` (one process per seq, under gamelock --heavy). Compare with `python harness/lap/replay_cmp.py <laptop dir> <windows dir>`.
- Deterministic across runs.
- cap3d (old tools): 37 verdicts; seq 546 matches lab's Windows card run piece for piece.
- Remaining failures on cap3f: 3 panics with "DXIL part" and 1 `dispatch: "Invalid parameter."` (seq 55).
- Windows reference for cap3f: queued at p2 (`lapref-cap3f`, output `harness/test_out/lap_winref/c3f`, exe from linux-tools f8667e6).

## Differential farm (`lap.sh farm start|stop|status`)
- Runs `harness/lap/farm.py` as a daemon on the laptop (setsid, nice 19), for every dispatch of the capsules in `data/farm_caps.txt` (cap3h, cap3f, cap3d). Programs listed in `data/farm_first.txt` go first; it now holds the 75 bet-1 producers. Per dispatch:
  - card: replays it on the 4070 (Wine) with the linux-tools translator, saving its writes as a `writes.idx` (`VICTORY_CAPSULE_WRITES`, linux-tools cbbbf61);
  - interp: runs `wave_interp diff` against the captured after-state and against the card's writes (`--against card/writes.idx`). That diff gives the first divergent dispatch, the words, and the interpreter's last store to each (the instruction).
- It waits while a gate step (`cpu.lock`) or a replay (`gpu.lock`) runs, or while the load is at or above 48 (`lap.sh farm start` sets it). Lane builds and tests keep running beside it at normal priority.
- Results go to `~/sandbox/farm/<tools key>/<cap>/<seq>/result.json`; the ranked summary is `~/sandbox/farm/summary.md` (`lap.sh get farm/summary.md`). A new exe or wave_interp build starts a new key.
- A divergence is a lead, not a bug: re-check it on the PC's card via the queue before calling it a translator bug, since vkd3d-proton's DXIL-to-SPIR-V path can differ.
- The exe is `~/sandbox/wine/run-linux-tools/victory_shader.exe`; `lap.sh replay` refreshes it.

- **a/b/c/d passes** (`lap/xlate1_run.sh`, report `farm_report.py <root>`): rows without a full before/after pair are "unknown"; programs listed in `<root>/incomplete.txt` (`<pipeline hash> <reason>`) are "capture-incomplete", never diverge or agree (cgcap3f: f133e35e, SkyProbe b7953a05, HairOnly 0a5ecfee, Tiling 2cc4c197 lack CB copies until cgcap3g). `dl/stopbatch.sh` stops the xlate1_run drivers and their farm_batch runs. `lap/switch_3f.sh`: cgcap3e first set, then cgcap3f.

## Measured
- `translate --validate` shaders_v1: 2652 / CS 1021/1021, with the failure list identical to Windows. With 392e22e it takes 20 s on the laptop and 30 s on Windows at -j 8 (was 158 / 169 s).
- The dataflow index is byte-identical to ext/dataflow.
- mold brings no gain at this binary size.

## Gate: what "translations changed" means, switches, control, baselines (2026-11-26 10:20)
- **Translations changed** compares OUR emitted code per program. The source is the tree's own `--list` line `emitted <hash>` (cgbase lineage: blake3 of the whole HostShader), else `VICTORY_EMIT_DUMP` files hashed with sha256 (tools6c lineage). With neither, the gate FAILs as BLIND. The `~xxxxxxxx` in --list is the title's INPUT code hash: never use it for this.
- **Switches**: the caller's `VICTORY_*` variables are forwarded to the laptop translate (host wave and paths excluded) and shown on the `switches` line, e.g. `VICTORY_SHADER_OPT=0 bash harness/lap.sh gate <ref>`. A switched verdict goes to `.gate/<sha>.sw-<hash>`, never to the plain marker.
- **Host wave**: both spellings are exported, `VICTORY_HOST_MAX_WAVE=32` and `VICTORY_HOST_WAVE=32`.
- **Control**: every fast gate also translates the corpus at host wave 64, and that must change translations, or the gate FAILs as BLIND. It changes 162 programs on cgbase and 165 on tools6c. Switch check: `VICTORY_SHADER_OPT=0` on cgbase changes 2717 of 2717.
- **Windows builds compile** (2026-11-26 18:40): every fast gate also runs `cargo check --release --target x86_64-pc-windows-gnu -p victory` twice in the lane worktree (target `tgt/<lane>/wincheck`, ~1 min warm): the play build (default features: capsule off, so the `capsule_off.rs` stubs) and `--features diagnostics`. Either failing FAILs T1 ("the Windows play build does not compile"); lines `windows   play|diagnostics PASS|FAIL rc=.. <first error>` in the summary, logs `gate/<lane>/wincheck_<name>.log`. This is the cfg(windows) code the Linux build skips. Control: vrt's e5d6798 FAILs (draw.rs: no `capsule_cap::reads` in the stubs); cgbase 21ed568 PASSes both.
- **Baselines**: `~/sandbox/baseline` is local/cgbase 2822e34 (fast 2714/2717; full 25,544/25,694 = 99.4%). `LAP_BASELINE=tools6c` uses `baseline-tools6c` (2704/2717; full 25,420 = 98.9%). The full stage uses `baseline_full[-<name>]` the same way.
- **cgbase Linux gates**: 737b0d0 on local/linux-gates-cg, first in the gate list. cgbase has no capsule replay or capture tools yet, so the farm still runs on linux-tools.

## Per-base baselines and the farm on cgbase (2026-11-26 10:45)
- **Gate baselines per base line, picked by ancestry.** A ref containing CGBJ f4b48ad uses `~/sandbox/baseline-cgbase` and golden capsules `data/golden-cgbase.txt` (cap3d until cgcap1 lands). Any other ref (the fxceless/tools6c line) uses `baseline-tools6c` and `data/golden-tools6c.txt` (cap3d, cap3f). `LAP_BASELINE=<name>` overrides. The full stage uses `baseline_full-<base>`.
- The marker's `baseline=` field reads `<base>:<ref>@<sha>`.
- **Farm on cgbase.** Lane `linux-tools-cg` (branch local/linux-tools-cg, worktree ext/vg6-cgtools) = vrt's local/capture-cg 310ecb2 + linux-gates-cg + cbbbf61 (card writes) + 445c3ae (NO_BEFORE switch). Its Windows test exe runs from `~/sandbox/wine/run-linux-tools-cg`; cap3d 546 matches lab's card run.
- **wave_interp** is taken from the `linux-tools` lane (`data/farm_interp_lane.txt`), which has the capture-lab tip incl. 2dd34ca: before events applied, like the card. The card therefore runs without NO_BEFORE (`FARM_NO_BEFORE=1` for an older wave_interp).
- **Compared pieces**: only the copies the interpreter also wrote (its `--access` log). Card writes elsewhere are counted as `card_only` (lab: readback artifacts of copies bound whole).
- **Classes**: `interp failed` and `nothing to compare` are reported apart from `diverges`.
- **Capsules**: `data/farm_caps.txt` = cgcap1 (old-base capsules paused); the farm waits until it is synced. The nightly full stage uses lane `data/full_lane.txt` = cgbase.

## T3 replay gate on the PC card: `replay_gate.sh` (TECH_PLAN 5.3 step 2; laptop lane = runner)
- `bash harness/replay_gate.sh queue <ref> [--save|--control]`: queues the run at p2 (a purposes line plus runq). The run itself is `replay_gate.sh run ...`, under `GAMELOCK_EXCLUSIVE=1 gamelock --heavy`, with no game.
  - Builds the ref's diag exe in worktree `ext/vg6-rgate`, kept in `ext/records/gate_exe/<sha9>/`.
  - Per golden frame (`RG_GOLD`, default `ext/records/golden`; `RG_FRAMES` picks frames): `--retranslate` into `shaders/<sha9>`, then `rec2shot.py` over the frame's `cuts.txt` with `--replay-arg=--shaders`, plus `--check-written`, `--upcopies` and `rec_contracts.py`.
- `--save` makes the ref the baseline: one run plus `RG_AA` (3) A/A runs give `aa/mask.json` (rec_diff `--mask-out`) and `aa/aa_ms.txt` (frame ms spread), and `baseline.txt` records the sha.
- **Verdict** (`replay_gate_verdict.py`) goes to `harness/.gate/<sha>.t3`, beside the T1 marker:
  - FAIL: a new refusal, a contract FAIL (C1/C4/C9, C10 = new `--check-written`/`--upcopies` lines), the ledger (dataflow's `rec_ledger.py`, when present), or frame ms above the A/A max plus the A/A spread;
  - CHANGED: rec_diff found a first divergent cut outside the A/A mask; the report names the pipelines writing those textures in that cut window;
  - otherwise PASS.
- **Control** (`--control`): the baseline commit with `--skip-shader <control.txt>` must not PASS and must name that pipeline, else `.gate/control.t3` says BLIND.
- **Per-frame files**: `capture-1/`, `cuts.txt` (one line, `L:C,...`), `control.txt`, optional `retranslate_args.txt`.
- **Development frame**: `RG_GOLD=ext/records RG_FRAMES=recp` (11 cuts, every 25th list's end). Its first save (cgbase 01e44d3, 3 A/A runs) is queued as `rgate-01e44d3e1save`.

## Baseline policy (2026-11-26 11:30, both gates)
- A baseline advances only AFTER the commit has passed against the previous one, and the chain is recorded.
- **T1** (`lap.sh gate --save <ref>`):
  - The gate compares against `baseline-<base>` first and saves only on PASS (or when there is no baseline yet).
  - `baseline-<base>/chain.txt` records "N gated against N-1".
  - The marker reads `baseline=<base>:<compared ref@sha>,<-<its predecessor>`.
- **T3** (`replay_gate.sh run <ref> --save`):
  - The ref is replayed and judged against the current baseline. Its A/A runs and the new baseline follow only on PASS; CHANGED needs `RG_SIGNOFF="<why>"`.
  - `baseline.txt` is "<sha> <previous sha|first>", and `baseline_chain.txt` keeps the history.
- Current links:
  - cgbase: 2822e34 -> b00417d (per the lead; b00417d's own re-save was a self-comparison) -> 01e44d3 (PASS against b00417d, 11:25).
  - tools6c: 78d68a1 is the first baseline.

## replay_gate details added 11:30
- **Debug layer**: replays run with `--debug-layer` (`RG_DEBUG_LAYER=0` turns it off; port: the layer is on the PC). New D3D12 ERROR/CORRUPTION messages -> FAIL; shared ones are KNOWN.
- **Contracts on both runs** (look's rule): a NEW fail blocks; both fail = KNOWN; NOT CHECKED is printed. `rec_contracts.py --selftest` runs once per verdict; if it fails, the contracts are BLIND (FAIL).
- **Pictures** from `rec_diff.json` (verdict, first_cut, changed, one_side, noisy, frame_ms_b), never from the text. A texture written by one build only counts as CHANGED.
- The capture's notes.txt lines are printed in the verdict (arch3).
- **Cost**: until `victory replay` dumps several cuts in one pass (asked of port), each cut is a full replay, so cuts.txt stays at about 4 (recp: 83:530, 156:0, 222:0, end).

## replay_gate: candidate vs replay tool, recording check (2026-11-26 11:40)
- **Timing rule** (lead, 2026-11-26 18:50): the candidate's frame time FAILs when above the A/A maximum plus the A/A spread (`aa/aa_ms.txt`). NOT JUDGED when the replay prints "over the budget" and is over by more than 2 % of the card budget or the frame's A/A spread is 2 % or more; otherwise an over-budget replay is judged and the line shows the overage and spread. Within budget, a frame with an A/A spread over 8 % is NOT JUDGED (noisy). The 4 gs timing baselines were re-saved at 4be5a3d with replay tool cgbase 21ed568 (contains port's 1d7a50f budget fix) for the spreads.
- **Two exes.** The CANDIDATE's diag build only runs `--retranslate`: its translations are what is judged. Everything else (rec2shot replays, timing, pictures, `--check-written`, `--upcopies`) runs on the replay TOOL, `RG_TOOL` (default local/cgbase).
  - Both are kept in `ext/records/gate_exe/<sha9>/`.
  - The candidate must contain cgbase b7e8c8e (`--retranslate` as a run on this machine: host wave and RDNA, view limit and raw views). The tool must contain b7e8c8e and 38cace1 (`--cuts`).
- **Recording check.** `--retranslate` reports "against the recording: N the same, M differ, K not compared". On the recording's own commit (the frame's `golden.txt`), M > 0 is a FAIL (settings mismatch). A missing line is a FAIL too (a pre-b7e8c8e build).
- **Cuts.** `cuts_min.txt` (port's at most 5 stage ends) is preferred over `cuts.txt`. The cuts used are kept in `runs/<sha9>/cuts_used.txt`, and the tool's sha in `tool.txt`.
- **Pass ledger.** dataflow's `rec_ledger.py` is called automatically. Without a census in the run dirs, the forms fall back to `test_out/forms_cgbase_w32.tsv`.
- **Farm.** `summary.md` has "Verdicts by pass group" (from `data/dataflow_roles.tsv`, dataflow's `harness/lanes/dataflow_roles.tsv`).

## The whole offline ladder per commit: `offline_check.sh` (2026-11-26 16:30)
- **Running a check:** `bash harness/offline_check.sh run <ref>` covers three tiers, and each one refreshes the combined verdict when it ends:
  - T1: `lap.sh gate`, on the laptop;
  - T4: drops' `t4_check.sh`, on the PC (WARP, Idle);
  - T3: `replay_gate.sh` on the T3 frames, queued as an exclusive runq job. It runs only on frames that are recorded, have cuts and have a baseline; with none, it is NONE.
- **Combined verdict:** `harness/.gate/<sha>.all`.
  - First line: `PASS|CHANGED|FAIL|PENDING <sha> <time>`.
  - Then lines `T1/T3/T4 <verdict> <file>` (`.gate/<sha>`, `.t3`, `.t4`).
  - A tier that ends without its verdict file is ERROR (rerun it) and keeps the whole verdict PENDING.
  - `combine <sha>` rewrites the file.
- **Watcher:** `bash harness/offline_check.sh watch`, started detached; the pid is in `harness/.offline_watch.pid`, the log in `harness/offline_watch.log`.
  - Every 300 s, each ref in `harness/ref/offline_watch.txt` (local/cgbase; lanes may ask to be added) whose commit has no `.all` gets `run`.
  - A frame in `harness/ref/t3_frames.txt` (gs_intro gs_window gs_cell) that lands without a baseline gets its first T3 baseline queued at `harness/ref/t3_baseline_ref.txt` (cgbase 4be5a3d).
- **T3 history:**
  - The first end-to-end T3 run, `rgate-4be5a3df2save` (15:20-15:34, 13 min), saved the baseline on the 01e44d3 intro/window goldens.
  - Those goldens are superseded by the gs_* set.
