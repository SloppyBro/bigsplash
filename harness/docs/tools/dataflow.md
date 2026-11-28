# dataflow lane tools (only the dataflow lane edits this file)

Static shader dataflow, capsule joins, frame-shot tracing, and the frame atlas. Built from branch `local/dataflow`
(worktree `ext/vg6-dataflow`; commits 16edbf3 7754449 d34fb92 bfe62b1 865183a a258edf on local/main ba452b7).
Binary: `ext/vg6-dataflow/target/release/victory.exe` (build: `cd ext/vg6-dataflow && bash harness/buildlock.sh
cargo build --release -p victory -j 6`; on the laptop it comes with local/linux-tools). Index: `--index <dir>`, else
`VICTORY_DATAFLOW`, else `<cache_dir>/dataflow`; the current one is `ext/dataflow`
(`export VICTORY_DATAFLOW=%USERPROFILE%/gta/ext/dataflow`). Outputs with game imagery stay local; never publish them.

## victory dataflow (static reads/writes from the translator's IR)
Analysis in `crates/victory-shader/src/dataflow.rs`, built on `spill::build` and `resource::track` (no new decoder).
Each memory access becomes: direction (r / w / rw), target, offset expression, and bytes per lane.
- Targets: `t<slot>+<dword>` is a descriptor-table entry (root slot, dword in the table; `+i` means a computed index).
  Its detail gives the register, e.g. `u41 uav`. Others: `view<slot>` (root view), `heap` (SM6.6 dynamic), `mem` (raw
  address; detail `lo : hi`), `lds`, `gds`, `scratch`, `code`, `other`.
- Offsets are expressions over `rc<slot>[dword]` (root constants), `tid.x`, `tgid.x`, `lane`, `ld<k>[addr]` (loaded
  values) and `t<s>+<d>.d<k>` (descriptor words); `?op` means not followed.
- `victory dataflow index <paths...> [--jobs N]`: all containers (`.cdxil`, DLLs; translated `.dxil` skipped), about
  30 s for 2,717 programs. Writes `dataflow.tsv` (one line per access), `dataflow.jsonl` (per program: name, layout,
  used ranges, accesses) and `files.tsv` (hash, file, offset, size, shader name). Hash = the 16 hex digits that logs
  and capsules use. The shader name is the container's own string, e.g. `CS_IrradianceCache_Schedule_ad0ae265_Wrapped`.
- `victory dataflow reads <hash> [--writes]`: every access of one program.
- `victory dataflow who-writes <q> [--stage compute]` / `who-reads <q>`, where q is `t1+8`, `t1` (any entry), `u41`,
  `u41@1` (register in table slot 1), `view2`, `mem`, `lds`, or text in the detail/offset (`rc0[3]`, `0x1e0`).
- `victory dataflow frame <capsule> [--args h1,h2] [--va <hex>] [--verbose]`: each captured dispatch with the title
  ranges it may write. Table entries are resolved through the capsule's heap_slot events, then root views, then raw
  addresses evaluated from user data. `--args`: for each indirect dispatch of those pipelines, the dispatches whose
  writes cover its arguments (`[exact]` / `[may]`), plus merges and title copies over them. If nothing writes them,
  it lists the 12-byte stores at that offset from the index. Flags dispatches whose `table-at-submit` label says
  DIFFERS.
- `victory dataflow graph <capsule> [--seq a,b] [--dot f.dot] [--verbose]`: pass graph. Per dispatch, each title
  range it reads and the last earlier step writing it (exact / may / title), and its writes. Title copies
  (`title_copies.jsonl`, the "ran" lines) join the order at their label seq.
- `victory dataflow gaps <capsule> [--log <run log>] [--max 40]`: what the capture missed. Lists ranges a captured
  dispatch reads that nothing in the capsule writes and no cpu_write uploaded, with readers, the window (after the
  last captured dispatch before the first reader) and nearby captured outputs that nothing reads. Ends with
  `VICTORY_CAPSULE_ALSO=` (captured pipelines + static candidates, a weak ranking) and `VICTORY_CAPSULE_WINDOW=A..B`
  (exact; vrt's switch, local/capture 288bd35). Run it before each capture.

## Frame shot tools (Python, harness/)
- `shot_trace.py <shot> [--rect x,y,w,h] [--texture 0x.. --n K] [--depth 4] [--fanout 8] [--finals] [--out dir]`:
  defect to pass. It starts from the frame's final picture: the last full-size, mostly lit picture at least half as
  sharp as the sharpest (Laplacian variance), which skips blur/DOF/UI-background buffers (`--finals` lists them with
  scores). It walks back, in card order (stamps), through the commands that wrote that texture since its previous
  picture. A scissor must meet the region, and depth writes count. It then follows the textures those commands read,
  keeping only table entries the index says each program reads and UAVs it writes. The region follows screen space
  (same aspect ratio); other inputs are taken whole. Writes `trace.txt` and `index.html` with region crops (mean,
  lit %).
  Traps: snap `n` numbers are recording order, not card order (the report prints the card order). Pictures from
  multi-frame shots can show other camera framings, so compare regions within one texture, or check framing by eye.
  "Written only by X" holds for the span between the previous picture in card order and this one.
- `atlas_build.py <shot> --name <frame> [--index ext/dataflow] [--out ext/atlas/<frame>]` (about 10 s): the frame
  atlas. Passes are runs of commands writing the same set, in card order. It records which write each read sees, the
  indirect chains (argument writer to consumer), resources (role, lifetime, writers/readers, aliases) and pictures per
  pass. Output: `atlas.json`, `index.html`, `pass/<k>.html`, `res/<id>.html`, `summary.txt`.
- `atlas_roles.py`: names every program from its container string and infers a role by keyword rules (ALL-CAPS
  permutation flags are ignored), falling back to static facts. Writes `harness/atlas_names.json` (`programs`:
  name/role/confidence; `manual` entries win, so add findings there).
- `atlas_cost.py <shot> [--out dir]`: GPU cost map. Card time per command runs from its stamp to the next stamp in
  the same list (waits inside a list count). Per role and per program, with our layer work (SYNC/CHECK/PRELUDE/SNAP)
  apart. Shots inflate times about 1.5x against normal frames, so rank, don't read absolutes. Translation form per
  program: `VICTORY_HOST_WAVE=32 VICTORY_WAVE_WHY=1 victory translate <dir with one .cdxil>`.

## On cgbase (CGBJ base, 2026-11-26)
- `victory dataflow` is on local/cgdataflow (cgbase + the 8 dataflow commits). Build it in ext/vg6-cgdf.
- Frames come from CGBJ's recorder, not our frame shot. Port's `rec2shot.py <capture> <out>` writes events.tsv,
  timing.tsv, bindings.jsonl, listing.txt and images/. `atlas_build.py <out>` reads them through rec_load.py when
  events.tsv is there. Resources are the capture's ids (`r<id>`, named in listing.txt), and buffer ranges are offsets
  inside the resource. Only when a binding slot carries `param`/`dword` does the dataflow index decide read vs write;
  otherwise SRV counts as a read, UAV as read+write, RTV as a write and DSV as read+write.
- Pass ledger (TECH_PLAN step 2): add `--ledger --forms test_out/forms_cgbase_w32.tsv --refused
  test_out/cgbase_wave32_refusals.tsv [--reference <other atlas.json>]` to atlas_build.py. It writes ledger.tsv, .json
  and .txt in the atlas folder (pass_ledger.py). Each pass gets its origin (title or layer), its RENDER_MODEL stage,
  its programs with their cgbase form, and flags (APPROX, WIDE, REFUSED, LEFT-OUT). Each read is tagged with the pass
  that wrote it this frame, or HISTORY, RMW or STATIC. For an indirect command it names the generator, or NONE (C3).
  The frame sections are the history buffers (C5's named list), RMW resources, static inputs, C3 misses, the flagged
  programs, and the reference programs absent from this frame.
- Forms for the whole title on cgbase: `VICTORY_SHADER_CENSUS=<file> VICTORY_HOST_WAVE=32 victory translate <corpus>`
  (local/cgdataflow f29e357 adds `form=`), saved as test_out/forms_cgbase_w32.tsv.
- replay_gate's ledger diff: `python harness/rec_ledger.py <baseline rec2shot dir> <candidate dir>` (≤12 lines; exit 1
  on FAIL). For each title program that ran, it joins the form (`<dir>/census.tsv` from VICTORY_SHADER_CENSUS at host
  wave 32, else forms_cgbase_w32.tsv), refusals (retranslate.txt), drops (dropped.txt) and the left-out names. FAIL
  means a missing program, a new refusal or drop, or a new APPROXIMATE/wave-wide form in stages 4-6, unless
  harness/ledger_waivers.txt waives it.
- Program to pass group / role / stage for all 25,892 programs: harness/lanes/dataflow_roles.tsv (hash, group, role,
  stage, name, confidence). It's for the farm's per-group verdicts.
- Defect to pass on cgbase: `victory replay <capture> --pixel x,y [--of WxH]` names every command that changed the
  texel, with values before and after. Use it instead of shot_trace.py.

## Capsule and log helpers (Python, harness/)
- `capsule_afterval.py <capsule> <seq,...> <va:dwords> ...`: values at title addresses from a capsule's after events
  (copy id, dwords). After-snapshots are not always the state right after their dispatch; read a few dispatches later.
- `logscan_range.py <lo> <hi> <logs...>`: title buffer copies, xmem page copies, page aliases and merges over a
  title range in run logs.

## Summaries
- harness/FRAME_ATLAS.md: how a frame renders (main frame shotp-1375), the GPU cost map, and the APPROXIMATE-form
  programs on paths into the lighting buffer.
- harness/lanes/dataflow.md: lane state and findings.
