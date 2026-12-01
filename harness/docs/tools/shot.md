# Frame shot (port lane; only port edits this file)

## On cgbase: use the recorder (VICTORY_RECORD), not VICTORY_SHOT
The frame shot below lives on the fxceless line only (local/shot-all). cgbase (CGBJ) has its own frame recorder and an
offline replay. Use those: the shot code is not ported. CGBJ's own docs are ext/vg6-cg/docs/replay.md.
- **Recording** (any diag build of cgbase; vg6_try builds diag): `VICTORY_RECORD=%USERPROFILE%/gta/ext/records/<label>`.
  - When to record:
    - `VICTORY_RECORD_AT=<seconds after the device was made>` or `f<presents>`;
    - or a file named `go` dropped into the folder;
    - unset: the `go` file only.
  - `VICTORY_RECORD_FRAMES=<n>` frames (default 1). One capture per process: `<folder>/capture-<n>/`.
    `frame.bin` = done, `failed.txt` = failed; `notes.txt` lists what could not be recorded. Read it.
  - Cost: ~9 GB per capture and a ~5.4 s stall while it is taken. Check free space; C: had 153 GB free on 26 Nov.
  - vg6_try adds `VICTORY_TITLE_WATCHDOG=0` to every run with `VICTORY_RECORD=` (as for SHOT and CAPSULE).
- **Replay** (no game, no harness queue; don't run it beside a game run):
  `ext/vg6-cg/target/diag/victory.exe replay <folder or capture>`, then:
  - `--timing detailed`: card time per command, plus sums by kind and pipeline. It replaces stamps.txt.
  - `--listing 0..9999`: every list's commands (it replaces events.txt) and the frame's resources.
  - `--images <dir> [--until <list>:<command>]`: the textures the frame's shaders wrote, as pictures with least, mean and
    greatest values, at the end of the frame or after that command (`--raw`: the values too).
  - `--pixel x,y [--of WxH]`: every command that changed that pixel of the presented picture, with its pipeline and the
    values before and after. This is shot_trace's job, done exactly.
  - `--skip-shader`, `--shaders <dir>`, `--retranslate`, `--compare`: experiments run offline in seconds.
- **Adapter**: `harness/rec2shot.py <capture> <out> [--cuts L:C,...|--each-list]`. It runs the replay offline (listing,
  flow, timing with VICTORY_REPLAY_STAMPS, images per cut) and writes:
  - for shot_diff / shot_trace: events.txt, stamps.txt, snaps.txt and the cut pictures;
  - for dataflow's rec_load.py / atlas_build.py: events.tsv, timing.tsv, bindings.jsonl and images/<list>_<command>_r<res>.png.
  Its docstring lists the columns. Status: tested on a synthetic listing and flow; the first real capture is recp.

The layer takes one frame apart: every draw, dispatch, copy and submit, the card's clock per command, and the picture each
pass left. It is upstream fxceless 79cfdd9 (`crates/victory-gpu/src/shot.rs`) plus our switches. Diagnostics builds only
(vg6_try builds diag). The branch with every switch below is `local/shot-all` (3239b3c).

## Taking a shot
- `VICTORY_SHOT=<folder>` turns shots on. Use forward slashes, e.g. `%USERPROFILE%/gta/ext/frame_shots/<label>`.
- When to shoot, by priority:
  - **Scenes** (cell, corridor, office): `VG6_SHOT_SCENE=<scene>`, look's `shot_trigger.py` (docs/tools/look.md). It drops
    `<folder>/take` once the scene is recognised. Use it for views that last minutes.
  - **Right after a loading screen** (the prologue card's veil, 1-2 frames): `VICTORY_SHOT_AFTER_LOAD=<n>` (in-layer).
    After the world has begun, 3+ frames of under 50 draws, then the first frame of 500 or more, arm a shot n frames
    later. The world's own first frame is excluded. Quick keys (`ref/vg6_keys_quick.txt`) skip the cutscene and give
    that loading screen.
  - **Fixed frame**: `VICTORY_SHOT_AT=<n,m>`, counted from the first frame of 500 draws (world-relative). Drifts between
    runs: the cell view came at world+240..1128.
  - **By hand**: drop a file named `take` into the folder.
- At most `VICTORY_SHOT_MAX` (12) shots a run.

## What a shot holds
`<folder>/shot-<frame>-<hhmmss>/`:
- `events.txt`: one line per command, `seq, list, thread, stamp slot, text`.
- `stamps.txt`: the card's clock per stamp slot (`frequency` first).
- `snap-<texture>-n<k>-s<slice>-<w>x<h>-f<format>.png` and `snaps.txt`. Columns: texture, n, slice, file, part, frame,
  width, height, format, before, after, not_black_percent, mean_rgb, line, stamp.
  - `line`/`stamp` are the SNAP line in events.txt and its stamp slot. **Order pictures by stamp**: n follows recording
    order, not the card's.
  - `frame` is the frame the picture is of (true for pictures taken in later frames too).
- `info.txt` (frames_taken_in, pictures, read_back_mb), and `done` once the shot is complete.

## Coherent and per-draw shots
- `VICTORY_SHOT_ONE_FRAME=1`: no picture cap but memory (half the free RAM above 0.7 GB, ~13 GB here), so all pictures
  are of the shot's own frame. Without it the cap is `VICTORY_SHOT_MB` (1024), and big frames spill over later frames
  (shot1: 550 pictures over frames 1435-1653).
- `VICTORY_SHOT_TEXTURE=<spec>[,<spec>...]`: a picture after **each draw** that writes a matching render target, up to
  512 per texture a frame. Specs:
  - `all`;
  - `<w>x<h>f<format>`, e.g. `2560x1440f10` (the lighting buffer);
  - a title texture address `0x...`, as snaps.txt names it, valid within one run.
  If a frame does not fit, pictures go SNAP-LATER into later frames. Then split into several filtered shots.
- Not done yet: buffer contents at pass boundaries (by va+len).

## Checking and comparing
- `vg6_run.sh` appends `SHOT_NOT_TAKEN(<at>)` to the history line when `VICTORY_SHOT` left no complete shot.
  deliverable_check.py checks `shot:<dir>[:one]`.
- `python harness/shot_diff.py <shotA> <shotB> [--tol 4] [--all]` reports:
  - the first pass whose picture differs (matched by texture and occurrence);
  - the first differing event line (addresses masked) and the counts per kind;
  - A's 10 most expensive commands by card time. Card time is the time to the next stamp of the same recording, so it
    includes waits inside a list.
- dataflow's `shot_trace.py` / atlas tools read snaps.txt by header name.

## Shots taken
- shot1 (train/6, f1435): 11k commands, 550 pictures over 3 frames. Not coherent.
- shotp (world+272 = f1375): one frame, 420 pictures, 2.1 GB, coherent. Window gameplay, not the veil.
- Queued: shotc (cell, lighting buffer per draw), shota (cell, all targets per draw: dataflow's atlas), shotv (after the
  loading screen, p3).
