# Capsules: capture in game, replay and check offline (vrt; only vrt edits this file)

Branches: `local/capture` (tools + capture), `local/capture-tl` (= capture + thread-limit, builder captures only).
Captures are local only, under `ext/caps/<name>`; never publish a capsule or its view.html (title data).

## Capture (one run through the queue)
Queue with vg6_try like any run, pinned to a gated commit (`lap.sh gate <ref>` first), with these switches:
- `VICTORY_CAPSULE=%USERPROFILE%\gta\ext\caps\<name>`: on. Diagnostics builds only (feature `capsule`; play builds
  link none of it and every call is a no-op).
- `VICTORY_CAPSULE_WHEN=builder|always|frame:N|file:<path>` (default builder): from when. Only a dispatch of a wanted
  pipeline opens the capture (cap3e opened from the frame tick on three empty frames). `file:` waits for the file:
  for a scene, run with `VICTORY_SHOT=<dir> VG6_SHOT_SCENE=cell VICTORY_CAPTURE_WORLD_EVERY=8` and
  `VICTORY_CAPSULE_WHEN=file:<dir>/take` (look's shot_trigger.py drops `take`; capture builds take no frame shot).
- `_FRAMES=<n>` (default 2) frames from the opening dispatch; `_MAX_GB` (8) of blob files.
- What is captured (narrow by default since 543a93a; cap3h's wide scope spilled read-backs into shared memory): the
  `_ALSO=<name parts>` pipelines and `_WINDOW` ranges only; `_BY_ADDRESS=1` adds every program that reaches title memory
  by address (builder captures). `_ALSO` and
  `_WINDOW=<A>..<B>,...` (every dispatch after a dispatch of A and before the next of B in the same list; A = `start`:
  from the list's start; B ends its window before itself).
- Read-backs (`after` events, card state after each captured dispatch; `before` events, just before it; textures both
  ways): `_AFTER=0` none, `_BEFORE=0` no before-states, `_AFTER_DECLARED=0` whole copies (default: only the 64 KiB
  pieces its list declared written for the copies it reaches; card copies too), `_AFTER_ONLY=<name parts>` only for
  those pipelines. Textures: written ones before and after each dispatch (up to `_TEXTURE_MB`, 256); read-only ones
  once a frame up to `_READ_TEXTURE_MB` (4), the replay taking the latest earlier read-back of the resource.
  Reads (6e8d915): the pieces of the buffers a dispatch's table views name and of its indirect arguments go into its
  before-state, for copies shaders write (the title's bytes can be behind the card's: cgcap1 58 ran thousands of
  groups from arguments the title still held as 16,1,1). `_READS=0` off, `=all` every copy read; `_READ_MB` (64) per
  dispatch, the rest counted as `reads_left=N` in `closed` (not a skip).
- Guards: `_AFTER_MB` (2048) of read-back staging at once (a skip = `skipped=N` in `closed`, job fails CAPTURE PARTIAL); `_FREE_GB` (8): under that much free memory the capsule stops
  reading back and closes ("closed: memory guard"). Any skipped read-back is labelled NOT VALID FOR VERDICTS.
- Always add `VICTORY_TITLE_WATCHDOG=0` (local/watchdog 4d61755, merged): the title ends itself after 30 s without a
  main-loop heartbeat (exe+23cf683 null write), which a heavy captured frame reaches (cap3f, capb2).
- `VG6_UNTIL=capture`: the run ends when the capsule closes (`<dir>/closed`), at `VG6_MAX_FRAME=<n>`, after
  `VG6_STALL` s without frame progress (`<dir>.progress` every 10 frames; default 180), or at `VG6_UNTIL_CAP` (3600 s).
  With slow captured frames raise `VG6_STALL` and `VG6_STALL_MIN` (anchor watch, 120 s). The history line ends
  `ENDED: capture done | max frame N reached | stalled at frame N | cap | game exit rc=N`; the job fails with
  `CAPTURED NOTHING` (no events.jsonl or no dispatch event) or `CAPTURE INCOMPLETE` (never closed: no index.json).
  Warm-up runs drop the capture switches.
- `_TRACE=<va:len,...>`: trace mode, no capsule: per frame for `_FRAMES` (400) frames, each range as title memory
  and as our host copy hold it (`trace/<va>.{title,gpu}.bin`, `trace.txt`).

## What a capsule holds (tools/capture_replay format)
events.jsonl + blobs/<blake3>.zst (64 KiB pieces): `pipeline` (title container, our DXIL, root signature, launch from
RSRC2), `copy` (title + host bytes per piece; also title ranges with id 1<<59|va: descriptor tables behind user SGPRs,
copy-less root views, table constant buffers), `dispatch` (groups or indirect args, console user-SGPR image, root views,
declared_writes), `heap_slot` (each table descriptor read, again when it changes), `cpu_write`, `merge`, `after`,
`before`, `texture`, labels (frames, `title-copy recorded|ran`, `table-at-submit ... same|DIFFERS`). Sidecars:
host_bindings.jsonl (host root bindings, DispatchX raw x/y/z + flags, indirect address), textures.jsonl (layouts),
views.jsonl (our view records: kind, va, bytes, stride, elements, DXGI format, raw), title_copies.jsonl.

## Check (one command)
`bash harness/capsule_check.sh <capsule> [out] [from-to]`:
1. interp on the laptop (`lap.sh` lane "capture"): `wave_interp diff --dispatch S` against the after events, 16 in
   parallel (~1.5 min for 102 dispatches); `LOCAL_INTERP=1` runs it here.
2. card replay (victory-shader test `capsule_replay_dispatch`), chained in capture order (`CHAIN=0`: each from the
   captured state), the only step under `gamelock --heavy`; `NOCARD=1` skips it. Each piece that differs is wrong
   (both changed it), missed (only the game did) or extra (only the replay did). Since 05e945b it gives tables
   their byte bases (before: every table-bound dispatch read the wrong descriptors, all "missed") and cgbase's host
   words; indirect groups come from the card's arguments in the before-state when the capture has them.
   `VICTORY_CAPSULE_GROUPS=x,y,z` forces groups, `VICTORY_CAPSULE_REPLAY_DEBUG=1` prints user words and UAV changes.
3. `<out>/summary.txt`, `<out>/view.html` (harness/capsule_view.py), and the first divergent dispatch.
Card alone: `VICTORY_CAPSULE_REPLAY='<cap>;<seq or a-b>;<out>'` + that test. Tools: `capsule verify|ls|who-wrote|
who-read|first-diff|blob|aliases|coherence`, `wave_interp run|diff|regress|disasm` (build: `cd ext/vg6-capture/tools/
capture_replay && cargo build --release --target-dir ../../target-cr`). Captures before the before/texture kinds
(cap3d) are read as those kinds.

## On cgbase (local/capture-cg, 2026-11-26)
The tooling is ported onto local/cgbase (CGBJ) as `local/capture-cg` (worktree ext/vg6-capcg), from local/capture
543a93a: same switches, same capsule format, same replay test and check. Off by default (feature `capsule`, on with
diagnostics). Differences from local/capture:
- the host root bindings are not noted (`host_bindings.jsonl` holds DispatchX, indirect address and read_backs, no
  params); the consistency tooling (VICTORY_CONSIST) is not there;
- DispatchX: cgbase runs thread-count dispatches itself (`State::dispatch(.., flags)`); the capture notes x/y/z/flags
  around it;
- title copies: also the copies cgbase does in place (`place_copy`).
Gate: `LAP_LANE=vrtcg bash harness/lap.sh gate local/capture-cg` (PASS on 310ecb2 vs cgbase 2822e34: validate same,
regress same). victory-gpu tests: all pass but indirect::tests::host_list_budget_starts_empty_at_each_submission and
warp_batch_charges_every_execution, which fail the same way on plain cgbase 2822e34.

## Capsules vs CGBJ's frame recorder (VICTORY_RECORD, `victory replay`; ext/cgbj/docs/replay.md)
Both run on cgbase. They answer different questions:
- CGBJ's recorder: one whole frame of HOST work (our D3D12 lists, PSOs with our DXIL, the card's memory drained and
  copied, CPU-written pages per submission), replayed on the card without the title. Strong where ours is not: card
  timing per command, experiments (--skip-shader, --retranslate, --buffers), pixel history, --diverge, --images,
  --upcopies (undeclared shader writes). Whole frame: ~9 GB, the title stands still ~5 s (needs
  VICTORY_TITLE_WATCHDOG=0).
- Capsules: CONSOLE-level inputs of chosen dispatches: the title container (console code), the console user-SGPR image,
  title memory by title address (copies with VAs, title tables behind user SGPRs, views.jsonl for our view records),
  DispatchX raw counts, and per-dispatch before/after states from the live run. That is what wave_interp (the RDNA2
  interpreter: console semantics, independent of our translation) needs; CGBJ's capture keeps our DXIL and host-side
  resources, not the console code's inputs (no title VAs per buffer, no SGPR image, descriptors as host views).
Unique to ours, kept: wave_interp + capsule tools (verify, who-wrote, regress, first-diff), the narrow per-pipeline
capture with console inputs and live after-states (capture-cg). Retired (lead, 26 Nov): our card replay test
(capsule_replay) for card-side questions: use `victory replay` (timing, experiments, pixel history, diverge). The card
replay stays only as capsule_check's card column until the bridge below exists (and while `victory replay` hangs on
the card it is the only card column T2 has).
Which tool: card cost, a pass's timing, what draws a pixel, run-to-run divergence -> `victory replay`. Is our
translation of a console program right (console semantics vs the card), what were a dispatch's console inputs ->
capsules + wave_interp. Bridge (LATER, only once interp-vs-card on cgbase has produced a finding): record per by-address buffer its title
VA and per dispatch the console root parameters in CGBJ's capture, then feed wave_interp from it, so one recorder
serves both and capsule_cap shrinks to what CGBJ's lacks.

## The bridge: recorder + capsule in one run, then `victory replay --capsule` (cgbase, 8a062b6+)
Record: `VICTORY_RECORD=<ext>\rec\<name>` (no `VICTORY_RECORD_AT`: the capsule writes the recorder's `go` when it
opens) with the capsule in console-inputs mode: `VICTORY_CAPSULE=<ext>\caps\<name>` (beside, not inside, the record),
`VICTORY_CAPSULE_ALSO=compute` (every compute dispatch), `VICTORY_CAPSULE_AFTER=0`, `VICTORY_CAPSULE_FRAMES=8`,
`VICTORY_CAPSULE_MAX_GB=4`, a scene trigger (`VICTORY_SHOT=<dir> VG6_SHOT_SCENE=<scene>
VICTORY_CAPSULE_WHEN=file:<dir>/take`), `VICTORY_TITLE_WATCHDOG=0`, `VG6_UNTIL=capture VG6_STALL=300
VG6_STALL_MIN=300`. Each captured dispatch is preceded by `WriteBufferImmediate(seq)` into our "capsule tag" buffer,
which the recorder keeps; the capsule closes only after the recorder has written its frame.
Replay: `victory replay <ext>\rec\<name> --capsule <ext>\caps\<name>` adds before/after events (buffers the dispatch
declares written, read on the card around it) to the capsule; then `capsule_check.sh` as usual. Limits (v1): buffers
only (no texture states); replays that hang the device (recdiag) must use the replay switches recdiag finds.
Controls: (a) tagged vs untagged frame identical; (b) on a run with live read-backs too (cgbr1), the replay's
before/after equal the live capsule's.
