# Resident lane tools (drops/resident; only this lane edits this file)

Branch `local/resident-6b` (worktree ext/vg6-res, on train/6b). All switches off by default.

## Offline scripts
- `python -I harness/tools/declared_vs_merged.py ext/caps/<capsule>`: per host copy, bytes captured compute dispatches declared written (`dispatch.declared_writes`: copy, offset, bytes) against bytes the copy-back merged into title memory inside them (`merge` events). Needs a capsule with declared_writes (vrt e8c77b2; cap3f has them). Capsules hold compute only: copies written by draws show as merged-but-undeclared.
- `python -I harness/tools/declared_vs_written.py ext/caps/<capsule>`: the same per pipeline from `before`/`after` piece hashes (capsules with per-dispatch read-backs).
- Sub-piece sparsity (4 KiB inside changed 64 KiB pieces, from `after` blobs): `python -I harness/tools/subpiece.py ext/caps/<capsule>` (cap3d: 68.5% of sub-pieces changed).

## Offline tests (victory-shader, ignored, run with --ignored --nocapture)
- `VICTORY_PROBE=<dir> ... probe_refused_compute`: translate every *.compute.cdxil on a 32-lane host, print outcome (+ VICTORY_WAVE_WHY=1).
- `VICTORY_PROBE_PAIRED=<file> [VICTORY_PROBE_OUT=<dxil>] ... probe_paired_form`: force the paired wave64 form on one container.
- `VICTORY_PROBE_WRITES=<dir> ... probe_precise_writes`: per program, root UAVs / by-address memory declared written with and without VICTORY_PRECISE_WRITES.

## Game switches
- `VICTORY_MEMORY_DIRTY=1` (41e2980): by-address stores mark a 64 KiB-page bitmap (root UAV u252, card memory); the bitmap is read back per list; log "pages shaders stored to (read back per list), against pages declared written". Without it the marks are made and never read.
- `VICTORY_PRECISE_WRITES=1` (b7cb7df): by-address readers that write no buffers stop declaring every numbered copy; only root UAVs a shader writes are declared. Corpus: 4 of 2,665 programs declare less.
- `VICTORY_FILL_WAIT_PIECES=1` (8bc27e9): after a wrong fill read-ahead, only fills of that 64 KiB piece wait (instead of all fills for the rest of the run). Only meaningful with read-ahead on (train/6c: VICTORY_FILL_WAIT=0).
- Fill logs (d591ccc, d563e0a; always on): "fill_ahead: a fill read bytes a flight then changed" (piece, fill, frames, first changed byte, bytes); "a fill reads title memory flights declared written" (fill, joined declared range and size, host copy; once per distinct range, first 200).
- `VICTORY_BACK_READS=2` (upstream backreads.rs, diagnostics builds): trims 1 in 8 copied-back pages from the working set and counts which the title touches before the next store; summary line + table every 8th line ("untouched ... touched by something else"). Unit test a_trimmed_piece_shows_exactly_the_pages_read_after. Skews timing: not on timing runs.
- `python -I harness/tools/bet3.py <label>...`: BET 3 table per run (ms/f, prep, settle, fetch, gpu from JUDGE; submissions and settles per frame, settle wait, relay fetch wait, card idle from the log).
- `tools/faultbook.py <prefix>`: reads the fault books a diagnostics run writes with `VICTORY_FAULT_BOOK=<prefix>` (40 frames from 150, 210, 270 s, or `VICTORY_FAULT_BOOK_AT`): per thread, write faults per frame and the guards-lock wait (sum, mean, max). Pair with the locks line's "guards by line" part (439f736 on): who holds the lock, who waits.
- T4 coherence scenarios: `cargo test --release --features diagnostics -p victory-gpu --lib coherence -- --test-threads=1` (production defaults; `VICTORY_T4_TEST_DEFAULTS=1` crate-test defaults; export ref/cgbase_env.txt for the shipping set; `VICTORY_D3D12_WARP=1` while a game runs). Plan and status: lanes/t4.md.
