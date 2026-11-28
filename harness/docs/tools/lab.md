# lab tools: wave_interp, capsule inspect, capsule check (owner: lab; only lab edits this file)

All live in `tools/capture_replay` (branch local/capture; lab works on local/capture-lab and vrt merges).
Build on the PC: `cd tools/capture_replay && ./xcargo.cmd build --release -p capsule -p wave_interp`
(binaries in `target/release`). On the laptop the lane build has them on PATH: `LAP_LANE=lab lap.sh run '...'`.

## wave_interp: CPU reference interpreter (RDNA2 GFX10.3, wave64 and wave32)

```
wave_interp run <capsule> [--dispatch S | --from A --to B] [--out DIR] [--trace FILE] [--approx]
                [--keep-going] [--access] [--chain] [--max-steps N]
wave_interp diff <capsule> [--dispatch S | --from A --to B] [--against after-events | <writes.idx>] [--words N]
wave_interp regress <capsule...> [--save FILE] [--baseline FILE] [run options]
wave_interp disasm <code file | DXBC container>     census / coverage: opcode support
```

- `run`: each selected dispatch runs from the captured state just before it. After events of dispatches not
  run are adopted, those of run ones are the reference for the verdict (ok / DIFF / no-after / FAILED);
  `--chain` adopts none (pure interpreter chain). Writes `DIR/writes.idx` (+ blobs) for `capsule who-wrote` /
  `first-diff`; `--access` writes `DIR/access.jsonl` (guest ranges read/written per dispatch, for `who-read`).
- `diff`: run, then explain the first divergent dispatch: the differing words (interp vs reference) and the
  last interpreter store to each (pc, disassembly, group, wave, lane, thread). `--against <replay writes.idx>`
  compares with a GPU replay instead of the after events.
- `regress`: verdict table per capsule (seconds), `--save` a baseline (tsv: capsule, seq, pipeline, verdict),
  `--baseline` lists verdicts that got worse (exit 1) or better. cap3d: 18 s, cap3f: 46 s on the laptop.
- `--approx`: transcendental ops with correctly rounded host math (the hardware is ~1 ulp).
- What it models: SALU/VALU (incl. DPP, SDWA, packed), SMEM, LDS, cross-lane ops, wave32 (single-SGPR
  masks), raw/structured/typed MUBUF (`buffer_load/store_format_*`, OOB_SELECT range checks), atomics,
  DispatchX thread counts (`host_bindings.jsonl`), console code from title DXBC containers (DXIL or ACCC
  part), our view records in title tables turned into console V#s from `views.jsonl`, title-range copies read
  as title bytes, reads the directory cannot place taken from the smallest copy holding them.
- Image ops (MIMG): load/store (+_mip), get_resinfo, atomics on R32 uint/sint, sample_l/_lz and gather4
  (+_l/_lz, _c compare, _o offsets), A16/D16, NSA. Each texture of a dispatch comes from `textures.jsonl`
  (footprints), its state from the `texture` event before the dispatch (else the last captured state of the
  same resource, noted in the table), its view from the `heap_slot` event (root slot, dword); the table record
  at (root slot's table pointer + dword*4, RootParam layout of the console program) reads as a synthesized
  T#. Views of one resource share bytes; texture `after` events are compared like copies, with a texel note
  (count, max |d|, first texel ours vs card). Texels by the view's DXGI format and component mapping;
  bilinear weights 8 fractional bits; S# decoded from the program's immediate samplers.
  `WAVE_INTERP_DEBUG_IMAGES=1` prints the root layout, each texture's record address and, for wave 0, every
  image op's first-lane addresses and data.
- Not modelled (dispatch reported FAILED with the reason): implicit-derivative sampling (image_sample, _b,
  _d), BC formats, MTBUF, GDS, scratch.

## capsule: inspect a capsule (exit 1 = differences found)

```
capsule ls | verify <dir>
capsule write-index <dir> [--out F]          frame-wide writes from the after events (captured.idx)
capsule who-wrote <dir> <va>[+len] [--idx F] dispatches that changed those bytes (writes.idx, else captured.idx)
capsule who-read <dir> <va>[+len] [--access F]   from wave_interp's access.jsonl
capsule first-diff <dir> --against <writes.idx | after-events> [--idx F]
capsule indirect <dir> [--seq S]             per indirect dispatch: card args vs title vs directory vs every
                                             host copy holding indirect_at, with its last captured writer
capsule coherence | aliases <dir> [--at S]
capsule blob <dir> <hash> <out>              decompress one blob (e.g. a pipeline's console container)
```

## capsule check (one command, vrt's harness/capsule_check.sh)

`bash harness/capsule_check.sh <capsule> [out] [from-to]`: card replay (GPU, under gamelock --heavy;
`CHAIN=0` = each dispatch from its captured state, else chained) and `wave_interp diff` per dispatch (laptop),
`summary.txt` and `view.html`. The card replay is the victory-shader test
`emit::capsule_replay::capsule_replay_dispatch` (`VICTORY_CAPSULE_REPLAY=<cap>;<from-to>;<out>`): it writes
`<out>/<seq>.txt` (bound table descriptors, small-UAV before/replay/game values, per-piece verdict:
wrong / missed / extra) and `report.txt`. A "missed" verdict on a capsule without card before-states (cap3d)
means the game changed it, not that the replay is wrong.

Caveats: capsules recorded before card before-states (cap3d) hold title bytes at record time as the
before-state; after events are not always the state right after the dispatch (dataflow's caveat).
