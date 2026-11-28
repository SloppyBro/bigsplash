# Run tools (owner: look since 2026-11-26, cpuwatch before; only the owner edits this file)

Run guards (pre-flight, anchor watch, pinned refs), save checks, recorded-input replay, the CPU write watch, the
Ghidra query helpers, and title pokes. Every harness script edit is atomic: write `X.tmp`, check it with `bash -n`,
`mv X X.old.$(date +%s)`, then `mv X.tmp X` (STATUS.md).

## Pinned refs (vg6_try.sh)
- When a job is QUEUED, vg6_try.sh resolves `<ref>` to its commit and the job runs `--job <sha>`. A branch that moves
  while the job waits cannot change what it builds (cap3f was refused because local/capture moved during its build).
- The label keeps the name, e.g. `vg6try x x1 (local/shot @b546f8de9)`. The name goes to the build as
  `VG6_REF_NAME`; vg6_build.sh writes it into release/victory.ref, so log headers and history show the branch.
- `-` (keep the current exe) is not pinned. A plain vg6_try line run from inside a job (`RUNQ_INSIDE`) is parsed
  (`<ref> <label> [N]`) and pinned the same way when it starts.

## Pre-flight: preflight.sh + preflight_rules.txt (ARCH_V2 P2)
- Called by vg6_try.sh's job after the build and before the game: `preflight.sh <ref|-> [VAR=value ...]` (the run's
  switches, defaults included). Its lines go to test_out/try_<label>.txt.
- REFUSE (exit 3; the job ends "TRY <label>: refused by pre-flight", no game):
  - there is no run exe;
  - the exe's commit is unknown (no release/victory.exe.commit);
  - the exe was not built from the pinned commit (release/victory.exe.commit);
  - the exe is of another build kind than the job wants (release/victory.ref's kind vs `VG6_BUILD`, default diag);
  - a rule in `preflight_rules.txt` matches.
- WARN: `harness/.gate/<full sha>` says FAIL or is missing. `lap.sh gate <ref>` writes `PASS|FAIL <ref> <time>` there.
- Rules: tab-separated `<env regex>`, `<safe if>`, `<reason>`. A line without three tab-separated fields (a tab
  turned into spaces) is reported as a WARN and not applied. "Safe if" is one condition or several:
  - `code:<text>`: the built commit's crates/ or apps/ contain <text>;
  - `env:<regex>`: the switches also match <regex>;
  - `!env:<regex>`: the switches do not match <regex>;
  - combined: `a && b` (both), `a || b && c` (either a, or b and c).
  The switches are the job's plus any `VICTORY_*`/`VG6_*` variables inherited from the environment.
  Current rules: the builder on (`VICTORY_BVH_BUILDER=[^0 ]`, so `=rehydrate` too) is refused unless thread-limit is
  on: default-on code (`is_none_or`, train/6b and later) or, where the switch is opt-in (local/lab-rt), the job sets
  `VICTORY_THREAD_LIMIT=1`; and always with `VICTORY_THREAD_LIMIT=0` (capb1 rc=139, irrTL 5-9 s/frame).
- `VG6_PREFLIGHT=warn` turns refusals into warnings.

## Anchor or abort: anchor_watch.py (ARCH_V2 P3)
- vg6_run.sh starts it for every run except warm-ups, once the game has started (after the gamelock wait), and on an
  abort stops that run's own game by its pid. `VG6_ANCHOR=0` turns it off; use that for runs whose point is to be
  slow (rton, long diagnostics such as labexec1).
- It reads the run log with the log's own timestamps and frame numbers (whole fields `frame=N`, `frame-N.png`; values
  over 10,000,000 are sentinels and ignored; the world's saved frames come every 8). When it decides, it writes the reason to a file. vg6_run.sh then stops the game, appends
  `vg6run-abort <reason>` to the log and `ENDED: ABORT <reason>` to the history line.
- Rules:
  - **stalled**: no frame progress for max(`VG6_STALL_MIN`=120 s, 20 x ms/frame). An fps line with frames in it
    counts as progress. Before the first frame number the limit is `VG6_STALL_FIRST`=300 s.
  - **no world**: no "first frame of 500 draws" by frame `VG6_WORLD_MAX`=3200. Only for runs that log that line
    (`VICTORY_CAPTURE_WORLD` set; vg6_try sets it, a hand-queued vg6_run.sh may not).
  - **no anchor (SLOW)**: checked only from world+`VG6_SLOW_AFTER`=120 s. It takes the ms/frame of a trailing
    `VG6_SLOW_WINDOW`=60 s, and aborts when the anchor (world+`VG6_ANCHOR_AFTER`=200 frames; the judge's window
    anchor came 208-464 frames after the world in scored runs) is projected past `VG6_ANCHOR_SLACK`=2.5 x the run
    length.
  - Quick runs (VG6_QUICK_KILL) get the stall and no-world rules only. Capture runs (VICTORY_CAPSULE) get the anchor
    rule only with `VG6_ANCHOR_FRAME=<n>`.
- Test on a finished log: `python harness/anchor_watch.py --replay ext/vg6_<label>.log <run secs>` prints what it
  would have decided and when. The replay takes the run's switches (VG6_QUICK_KILL, VICTORY_CAPSULE,
  VG6_ANCHOR_FRAME, VICTORY_CAPTURE_WORLD) from the log's header line, as the live watcher has them in its environment.
- Calibration: `python harness/anchor_calib.py [anchor_watch.py [candidate.py]]` replays every judged log (run length
  from the header: VG6_UNTIL_CAP, 3600 with VG6_UNTIL, 340 quick, else 290) and counts aborts per verdict; with two
  files it lists every label whose decision differs. Result on 2026-11-26 (221 logs): OK 1/21, QOK 0/8, DIFF 2/87,
  NOANCHOR 13/34, NOFRAMES 2/5, DEAD 0/43, GLITCH 0/20. The aborted OK/DIFF runs are rton1 (the 0.38 fps builder-on
  run, slow by design: such runs need VG6_ANCHOR=0), labexec1 and labthrnw1 (900 s diagnostics: their header does
  not record the run length, so the calibration's 290 s is wrong for them; at 1800 s neither aborts). The earlier
  figure (233 logs, 0 false aborts) counted labels differently and no longer reproduces with either version.
  Scored runs projected at most 2.07x at world+120 s (cf1); the hopeless ones 2.6-25x.
- History: the first version judged from world+30 s at the instant rate and falsely aborted t111 (2.3 s/frame in
  the streaming phase).

## Did we checkpoint: save_versions.sh
- `save_versions.sh <data dir holding 7952987A/> [<reference save dir>]` prints one line:
  `saves Player=v7/2012B/11-24_21:44 SARC0015=v1/... Settings=v1/... ck=0|1`.
- `ck=1`: a container has a version the reference lacks. `(was vN,KBdiff)`: bytes of its data blob that changed.
  7 B means only the write time (0x20) and a checksum (0x160) changed.
- vg6_run.sh logs it after every run (`vg6run-saves ...`) and puts `ck=` on the history line. It only reads the
  data folder, never writes it.
- Known so far (lanes/progress.md):
  - SARC0015 has stayed v1 in every save, including the user's play to the outdoor run.
  - Player v7 -> v15 -> v16 were timestamp rewrites plus a flag (key 0x460 0->1).

## Recorded input to key script: input2keys.py
- `python harness/input2keys.py <playrec>/input.log [--from S] [--to S] [--world-ms MS] [--thr 0.5] [--min-hold 0.05] [--gap 0.08] [--out f]`
- Input: VICTORY_INPUT_LOG lines (`<ms> <device> pad b=.. lt rt lx ly rx ry` or `<ms> 5 keys [vk..]`).
- Output: VICTORY_KEYS `t+hold:KEY` entries.
- Mapping:
  - pad buttons: A=Enter, B=Back, X, Y, Menu=Esc, View=Tab, D-pad=arrows, LB, RB, L3=F, R3=H;
  - triggers: LT, RT;
  - sticks: LS_*/RS_* at full deflection beyond --thr (the key player has no analog);
  - keyboard: letters and digits only.
- `--world-ms MS` writes `w<s>` times from the world start at MS ms of the log. Find it in the session's run.log:
  the burst of "first bind" pipelines (85.7 s for 20261126_0111).
- The stderr summary lists entries, characters (VICTORY_KEYS must stay under 32,767), what was lost (half-tilted
  stick time) and the dropped keys.
- Session 20261126_0111 gives 377 entries (6.3 KB). Legs a-b and a-d are in ref/keys_user/.

## CPU write watch (VICTORY_CPU_WATCH; victory-gpu cpuwatch.rs, branch local/cpuwatch)
- Switches:
  - `VICTORY_CPU_WATCH=<addr>[:len],...`: hex addresses, len 1-4096, default 16. Keep ranges <= 64 B, since an
    event shows 64 B.
  - `VICTORY_CPU_WATCH_LOG=<file>`: also write the lines there.
  - `VICTORY_CPU_WATCH_SWEEP_MS` (default 10).
  - `VICTORY_CPU_WATCH_SAME=1`: also log write-backs that left the bytes as they were.
  - Off by default (one relaxed load per hook).
- Log lines: `cpuwatch <kind> t= frame= range= tid=(name) rip=<module>+0x<rva> at= bytes[a..b] old= new=`, then
  `cpuwatch   stack ...`. Kinds:
  - cpu: a store by title or host code;
  - host-writeback: our write_mapped;
  - kernel-read, kernel-read-done;
  - physical;
  - remapped;
  - unseen: the bytes changed with no event (GPU writes, or a write inside another thread's single-step window).
- A counters line (at most 1/s) gives dropped, neighbour-writes, rearmed, unfollowed and same-writebacks. Each write
  to a watched 4 KiB page costs two exceptions.
- First use, cw1: the irradiance-cache args are written only by our write-back (0->1, then 1->0 per frame), never by
  title CPU code.

## Ghidra helpers (project ghidra_deep, read-only, one Ghidra process at a time: harness/.ghidra_lock)
- `python harness/cpuwatch_sym.py <run log>` (or `--rva <hex...>`) appends `[FUN_x+0xoff @exe+0xentry]` to each
  `game_scarlett_master.exe+0x<rva>`.
  - It runs ghidra/CpuWatchSym.java in about 9 s.
  - Answers are cached in harness/.cpuwatch_symcache.tsv.
  - Title images load as `victory-image-<hash>.dll`; builds with `cpu_watch_module` (local/cpuwatch) print the
    original name.
- `bash harness/ghidra_strings.sh <out> <max refs> <regex...>`: defined strings matching any regex (Java syntax,
  case-insensitive), with each referencing instruction and its function (ghidra/StringXrefs.java, about 10 s). The
  regexes travel in a file, since cmd.exe eats `^` and splits at commas.
- `bash harness/ghidra_refs.sh <out> <rva...>`: who reads, writes or calls each RVA (ghidra/DataRefs.java).
- `bash harness/ghidra_q.sh <out> <rva...>`: the containing function, its callers and the decompiled C (project
  ghidra_proj).
- Output holds game code or strings: keep it outside any repo (`%USERPROFILE%\gta\scratch_q`).

## Title pokes and the hang watchdog (victory-hle runtime::poke_title, branch local/watchdog 4d61755)
- `VICTORY_TITLE_WATCHDOG=0` stops the title's hang watchdog. Build b99f876b74d4a77f only.
- `VICTORY_TITLE_POKE=<rva>=<hex bytes>[,...]` writes bytes into the title image before its code runs. Bounds are
  checked, and each write is logged with the bytes before and after. The RVAs belong to the build.
- How the watchdog works:
  - Thread exe+2215a60 wakes every second, timing each Sleep(1000) with QPC (a sleep measured over 2.0 s counts as a
    suspend and resets).
  - After 30 s with an unchanged heartbeat (the frame loop stores QPC at exe+71b6338 via exe+22159f0), it calls
    exe+23cf620, which writes 0x4d8bd421 to address 0. That shows up as "write 0x0 at exe+23cf683" in cap3f, capb2,
    capb1, nc1, rt16n1 and amb06: each was a stall of ours of 26-31 s.
  - The title's shutdown stops it with exe+71b6340 = 1 (exe+22161b0); the switch sets that byte.
- With the watchdog stopped, a real hang is caught by anchor_watch's stall rule.

## Title command line (VICTORY_TITLE_ARGS; branch local/titleargs 88e62a1)
- The title takes argc/argv from the host CRT (`__p___argc` and `__p___argv`, now overridden in victory-hle
  kernel.rs).
- `VICTORY_TITLE_ARGS="-skipToIIS ..."` gives it `[argv0, args...]`. Unset, it sees the host's argv, as before.
- main() tests argv[1] == "-skipToIIS" (exe+2216220). `-name[=value]` options are looked up over all of argv
  (exe+540ea60).
