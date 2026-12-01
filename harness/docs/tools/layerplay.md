# Layer recorder and player (layerplay lane; only layerplay edits this file)

Design and reasons: harness/LAYER_REPLAY.md. Branch local/layerreplay (worktree ext/vg6-layer). Both are in
diagnostics builds only (the diag run exe has them), x86-64 Windows.

## Record (one game run)
- `VICTORY_LAYER_RECORD=<dir>`: on. Off (unset), objects keep their static tables and nothing runs.
- `VICTORY_LAYER_RECORD_WINDOW=world+<s>:<n>` (default `world+30:4`) or `<present>:<n>`: the window opens at the first
  present that many seconds after `capture::world_started` (the first frame of 500 draws or more, which is NOT the
  judge's anchor) or at that present count, and lasts n presents. For a scene, open on the judge's anchor
  (later present count), not on world.
- `VICTORY_LAYER_RECORD_MIN_FREE_GB` (default 8): below that much free RAM the recorder stops for good.
- `<dir>/closed` is written when the window closes ("window closed") or recording stops (the reason). Use it as the
  done marker for VG6_UNTIL.
- What it writes: `stream.bin` (calls with their arguments and pointed-to bytes, handouts, allocations; page,
  frame, window, layout, mapping, block, fence and owned-memory records), `pages.bin` + `pages.idx` (64 KiB pages
  and shader code by blake3, each kept once; all-zero pages not kept), `meta.json` (the run's VICTORY_* switches).
- Before the window: creations and lifetimes, and each list's calls since its last reset (kept in memory, written
  when the window opens for lists open then). At the opening: all committed title memory (lrec1: 19.3 GB raw,
  7.2 GB kept, 8 s). Inside: every call, and each title page when the layer asks about it or reads it.
- Cost: the window itself is slow (lrec1: 4 presents in 73 s). Timing of a recording run is void.
- Example: `VG6_PRIO=2 bash harness/vg6_try.sh local/layerreplay lrec 1 'VICTORY_LAYER_RECORD=%USERPROFILE%\gta\ext\layerrec\<name>' VICTORY_LAYER_RECORD_WINDOW=world+90:4`
  (add the purposes.txt line, VG6_UNTIL on `<dir>/closed`, VG6_STALL=180, VG6_UNTIL_CAP=1800, VG6_TIMING=1).
- Recordings live in ext/layerrec/<name>. Never commit them (title memory).

## Play (no title; the card, so through `gamelock.sh --heavy`)
- `victory layer-play <dir> [--frames n] [--settle] [--skip-draws] [--hashes-out <file>] [--limit <calls>]`
- `victory layer-play <dir> --list <n>`: record counts per kind (calls, payload KiB, calls inside the window), and the
  first n calls. No GPU.
- Sets the recording run's VICTORY_* switches from meta.json unless given (not the recorder's, keys, captures, audio).
- `--frames n`: stop after n frames of the window. `--settle`: settle the layer's flights before each set of pages
  (deterministic copy-back). `--hashes-out`: final page hashes, to compare two replays.
- Report (stdout and `<dir>/play_report.txt`): calls made / left out / failed, per-page verdict for pages the
  recorded layer wrote (equal here or not), final image against the recording's, per frame wall ms and the layer's
  own counters (submit, preparing, card waits, copies, copy-back, recording, texture refresh, guard faults), time
  by call kind.
- A crash prints `layer player: access violation ... during call seq <n> (<kind> slot <s>)` first.
- Exe: build in ext/vg6-layer (`cargo build --profile diag -p victory --features diagnostics`), copy to
  ext/layerrec/victory_play.exe (the run exe gets replaced by other lanes' builds).

## Test without the game (software adapter, two processes)
`VICTORY_D3D12_WARP=1 VICTORY_LAYER_RECORD=<dir> VICTORY_LAYER_RECORD_WINDOW=1:2 cargo test -p victory-gpu --features diagnostics --lib layerplay::tests::warp_record -- --exact`
then `VICTORY_D3D12_WARP=1 VICTORY_LAYER_PLAY=<dir> cargo test ... layerplay::tests::warp_play -- --exact`.

## Known limits
- Mapping changes the title makes inside the window (xmem streaming) are not replayed; the layer's own page mapper is.
- A layer read of title memory that neither asks watch.rs nor goes through copy_mapped/read_into/copy_memory is not
  captured (replays the opening's bytes). Each found one needs a hook.
- Draw-path pipelines from streams with nested pointers in subobjects are recorded without those nested blocks.
