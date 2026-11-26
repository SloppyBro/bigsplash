# Capture-and-replay toolkit for RDNA2-on-D3D12 — report

## What was built
A Rust workspace (edition 2024, 4 crates, no async). Its only dependencies are serde, serde_json, blake3, zstd and windows, and arguments are parsed by hand.

| crate | binaries | purpose |
|---|---|---|
| `capsule` | `capsule` | capture format: streaming writer (thread-safe, dedup), reader, `State`, CLI tools, `synth` generator |
| `wave_interp` | `wave_interp` | exact CPU interpreter for GFX10.3 wave64 compute programs, census/coverage, trace writer |
| `trace_view` | `trace_diff`, `trace_html` | first divergence between two traces; one self-contained HTML viewer |
| `replayer` | `replayer` | runs capsule dispatches on D3D12 hardware or WARP (`windows` 0.62) |

End-to-end check (passes): `capsule synth` → `wave_interp run` (console code) → `capsule first-diff --against after-events` (no differences) → `replayer --warp --strict` (dxc-compiled DXIL) → `capsule first-diff --idx interp\writes.idx --against warp\writes.idx`: no differences in 3 dispatches, so the interpreter and WARP agree bit for bit.

## Build and test
A system Rust toolchain (1.100, MSVC) was present, so nothing was installed under `.toolchain\`. `xcargo.ps1` / `xcargo.cmd` run cargo with the MSVC and Windows SDK paths set explicitly, for shells where rustc cannot auto-detect Visual Studio. `LAYER_VS_ROOT` overrides the Build Tools location.
```
cargo test --release                      # or: .\xcargo.cmd test --release   (all crates; 63 tests)
cargo test --release -p replayer --features require-dxc   # fail instead of skip if dxc is missing
cargo build --release                     # binaries in target\release
```
- The replayer WARP tests compile the synth HLSL with `dxc`, found via `LAYER_DXC` or `PATH`. Without dxc they print `skipped: no dxc` and pass unless `require-dxc` is set. Here they ran with the Vulkan SDK's dxc.
- `llvm-mc` is not installed. The round trip uses rustc's built-in LLVM AMDGPU assembler instead: `rustc --target amdgcn-amd-amdhsa -C target-cpu=gfx1030 -C target-feature=+wavefrontsize64` on a `#![no_core]` crate with `global_asm!` (`tools/amdgpu_asm.py`, `RUSTC_BOOTSTRAP=1`).
- Test `wave_interp/tests/vectors.rs::llvm_round_trip` assembles every vector, compares the words with the stored ones, and compares the decoded mnemonics. It is skipped if rustc cannot target amdgcn; `LAYER_RUSTC` selects the rustc.
- `python tools/fill_vectors.py` regenerates the `words:` lines of `vectors.txt`.

## Capsule format (as implemented)
**Layout.** `events.jsonl` (one object per line, `seq` strictly ascending, tag field `type`); `blobs/<blake3>.zst` (zstd); `index.json` written at close: `{format:1, events, last_seq, kinds:{type:count}, blobs, blob_raw_bytes, blob_stored_bytes}`.

**Chunks.** Memory is cut into 64 KiB pieces aligned to the copy start. A chunk reference is the blake3 hex of the piece, `"0"` (all zero, no file), `"-"` (dropped by `shrink`, read as 0) or `""` (empty blob). Shaders and root signatures use the same store.

**Event fields.** Names are as requested, with these deviations:
- The tag is `type`, because `page_map` already has a `kind` field.
- `copy.phys` has one `[section, offset]` entry per 64 KiB page of the copy.
- `cpu_write` has an extra `len`; `resource` has an optional `len`.
- `pipeline` has an optional `launch`: `{threads[3], user_sgprs, tgid[3], tg_size, tid_dims, lds, ieee, dx10_clamp, denorm_f32, denorm_f64_f16}`. This is the RSRC/launch state the interpreter needs, which the console binary does not carry.
- `dispatch` has exactly one of `groups` or `indirect` (a 12-byte blob). A dispatch's id is its `seq`.
- Pseudo ids: copy `u64::MAX` = the guest-address directory buffer (one u64 per 64 KiB of the 40-bit space); heap `u32::MAX` = the replayer's per-copy raw-view table.

**State semantics.** `State` applies events up to a seq: `cpu_write` updates the GPU copy and guest memory, `merge` guest memory only, and `after` (the reference) is not applied unless requested. "Bytes at guest address A" goes through `page_map` and then the copy covering A. VAs whose `page_map` entries resolve to the same (section, offset) are reported as aliases (`State::guest_aliases`, `capsule aliases`).

**`writes.idx`** (binary, little endian; defined in `capsule/src/idx.rs`):
```
magic "LWIDX\0\0\x01" | u32 version=1 | u32 0
per dispatch run: u64 seq | u32 n | n x {u64 copy, u64 off, u64 len, [32] before blake3, [32] after blake3}
```
32 zero bytes stand for chunk `"0"`. One record per changed 64 KiB piece; dispatches that changed nothing still get a record (n = 0). The bytes of every `after` piece go to `blobs/` next to the idx. The interpreter (`wave_interp run`) and the replayer (`--strict`) both write this format, so they can be compared directly.

**CLI** (exit codes: 0 ok, 1 differences, 2 error):
```
capsule ls | verify | coherence <dir> [--at seq]
capsule shrink <dir> <out> --keep-pages <file>
capsule diff <a> <b> [--at seq]
capsule aliases <dir>
capsule who-wrote <dir> <va>[+len] [--idx f]
capsule first-diff <dir> --against <idx | after-events> [--idx f]
capsule synth <out> [--dxc exe | --no-dxil]
```
- `coherence` (GPU copy vs guest memory, bug class 3) is an addition.
- `first-diff` prints the first dispatch whose pieces differ, with per-copy byte ranges and guest VAs.
- `synth` builds a fixed scenario: 5 copies (one aliasing), three dispatches with known results (fill; combine through raw addresses + directory; a 4-wave LDS prefix scan), a `cpu_write` between dispatches, `merge`, `submit`, `fence` and `after` events. It ships GFX10.3 code and matching HLSL; DXIL and root signatures are compiled with dxc when available.

## wave_interp
**Model:** a thread group is N threads in wave64 waves; each wave has SGPRs, VGPRs, EXEC, VCC, SCC and MODE. LDS is shared by the group, and the scheduler runs each wave to its next `s_barrier`. Memory goes through the `Memory` trait (`read`, `write`, `descriptor`), implemented by `VecMemory` and by `CapsuleMemory`, which resolves 40-bit addresses through `State`'s directory exactly as translated shaders do. Anything not modelled returns `Unsupported{mnemonic, pc, reason}`; unknown encodings return `Decode`.

**CLI:**
```
wave_interp census <code files>          # opcodes used vs implemented
wave_interp coverage [--all]
wave_interp disasm <file>
wave_interp run <capsule> [--dispatch S | --from S --to S] [--trace F] [--out DIR] [--approx]
```
`LAYER_INTERP_MAX_STEPS` limits runaway loops.

**Trace format** (full layout in `wave_interp/src/trace.rs`): header `LTRACE01`, version, wave size, name, code words, disassembly listing; then one length-prefixed record per executed instruction: group xyz, wave, pc, visit, EXEC; register writes (file, index, 64 lane values for VGPRs or 1 value for SGPR/SCC); memory accesses (op, space, lane, size, address, value).

**Sources:**
- Opcode numbers: Mesa `aco_opcodes.py`, generated into `opcodes.rs` by `tools/gen_opcodes.py`.
- Encodings and operand codes: LLVM AMDGPU `*Instructions.td`, `SIDefines.h`, `AMDGPUOperandSyntax.rst`, `AMDGPUModifierSyntax.rst`.
- Semantics: AMD "RDNA 2 Instruction Set Architecture" (GPUOpen), plus:
  - LLVM `GCNSubtarget::zeroesHigh16BitsOfDest` (16-bit ops preserve bits [31:16] on GFX10);
  - LLVM `SIFoldOperands::tryFoldOMod` (omod is ignored when IEEE=1);
  - Mesa `sid.h` (V# fields).
- FMA rounding: Boldo–Melquiond round-to-odd.

### Opcode coverage
Measured by `wave_interp coverage`: every GFX10 opcode in the Mesa tables is encoded, decoded and stepped. "Implemented" means it executes without `Unsupported` for at least one operand form.

| table | impl/total | notable gaps |
|---|---|---|
| SOP1 | 51/66 | wave32 `*_saveexec_b32`, `s_rfe`, `s_movrelsd_2`, `s_mov_fed` |
| SOP2 | 51/51 | |
| SOPK | 25/27 | `s_subvector_loop_*`; getreg/setreg: only HW_REG_MODE |
| SOPP | 21/37 | `s_sendmsg`, `s_trap`, `s_sethalt`, debug/perf ops |
| SOPC | 18/18 | |
| SMEM | 13/84 | loads only (no stores, atomics, memtime, scratch) |
| VOP1 | 59/81 | transcendentals (need `--approx`), `v_sat_pk_u8_i16`, `v_cvt_norm_*`, `v_swaprel` |
| VOP2 | 43/50 | legacy mul/mac/madmk/madak, `dot2c`/`dot4c` |
| VOPC | 190/190 | |
| VOP3 | 86/116 | `div_scale`/`fmas`/`fixup`, cube, `msad`/`qsad`, `trig_preop`, `v_mad_f32`/legacy, `cvt_pk[norm]`, `v_mad_i64_i32` with sdst ≠ null |
| VOP3P | 19/29 | dot*, `fma_mix*` |
| DS | 92/154 | float LDS atomics, `src2`, gws, `append`/`consume`, `wrxchg2`, `addtid` |
| MUBUF | 50/75 | `*_format_*`, float/csub atomics |
| FLAT / GLOBAL | 48/54, 48/57 | float/csub atomics, `addtid` |
| MTBUF, SCRATCH, MIMG, EXP, VINTRP | 0 | not modelled (image sampling may stay unsupported) |
| **all** | **814/1234** | |

Implemented areas: SALU (incl. `s_movrel*`); control flow (SCC/VCCZ/EXECZ branches, `s_*_saveexec_b64`); VALU integer and f16/f32/f64 with modifiers, omod, clamp, 16/64-bit forms and SDWA; DPP16, DPP8, `permlane16`/`x16`, `readlane`/`readfirstlane`/`writelane`, `ds_swizzle`/`permute`/`bpermute`; LDS incl. atomics; buffer (raw V#, OOB), global/flat (raw 40-bit address), `s_load`/`s_buffer_load`.

**Tests:**
- 13 unit tests.
- `tests/vectors.txt`: 56 cases, 362 checks, each naming its source (ISA section, LLVM, IEEE 754); 4 assert `Unsupported` (`v_rcp_f32`, `v_mul_legacy_f32`, `image_load`, `s_trap`). All are round-tripped through the LLVM assembler.
- `tests/crosslane.rs`: property tests with random data, EXEC and control fields against independent models: DPP16 (all GFX10 controls, row/bank mask, bound_ctrl, fi), DPP8, `ds_swizzle` (both modes), `ds_permute`/`bpermute`, readlane/readfirstlane/writelane, ballot + `s_bcnt1` + `s_ff1`.
- `tests/synth.rs`: capsule replay vs `after` events, `who-wrote`, traces; a skipped producer is reported at the consumer; the multi-wave LDS prefix sum with barriers.

## trace_view
- `trace_diff a b` aligns records by (group, wave, k-th instruction) and prints the first differing (pc, visit, lane, register), or a memory/EXEC/control-flow divergence. Exit code 1 if they differ.
- `trace_html t [other] -o view.html [--max-records N]` writes one HTML file (inline CSS, JS and data; no external URLs): disassembly listing, 64-lane grid for the selected register and visit, lanes differing from the other trace highlighted, stepping by instruction and by visit (←/→, ↑/↓), memory accesses with addresses. Checked by tests only; not opened in a real browser here.

## replayer
```
replayer <capsule> [--warp] [--adapter N] [--strict] [--from S] [--to S]
         [--override HASH=FILE.dxil]... [--twice] [--out DIR] [--debug-layer]
```
- **Creates** one UAV buffer per copy, the directory buffer (128 MiB, raw u64 entries), root signatures from `rootsig` blobs (DXBC-serialized; mismatching DXIL fails at PSO creation), and compute PSOs from `dxil` blobs.
- **Binds** `root_views` as root UAV/SRV views (slot = root parameter index); `user_data` fills the first root-constant parameter; `tables` index a shader-visible heap built from `heap_slot` events. `cpu_write` events are applied in order.
- `--strict`: UAV barrier, full readback and compare with `after` after every dispatch, plus `writes.idx`. Without it, dispatches are batched and only the final state is compared.
- `--from/--to`: start state from the capsule, with earlier results taken from `after` events. `--override` swaps one pipeline's DXIL. `--twice` runs the range twice from the same start and reports dispatches whose pieces differ (races); it implies `--strict`.
- **Tests:** 7 unit tests and 6 WARP integration tests (strict, batched, override, twice, range, missing DXIL).

## Unsupported or unverified
**Unsupported** (each returns `Unsupported`, never a guess): transcendentals unless `--approx` (hardware's ~1 ulp error is not modelled); legacy mul/mad and `v_mad_f32` (unfused); div_scale/fmas/fixup; format and typed buffers; swizzled or structured (`idxen`) buffers and OOB_SELECT ≠ 3; scratch, image, export, GDS/GWS; `s_sendmsg`/`s_trap`; wave32 programs; non-default float rounding modes; DPP on 64-bit operands; the TG_SIZE SGPR; `v_cvt_pk_u16_u32`/`i16_i32` (saturation not confirmed).

**Unverified.** No RDNA2 GPU was available; everything is checked only against public documentation, LLVM's assembler, and WARP running the HLSL equivalents. Specifically: NaN payload propagation; `v_cmp_class` with denormal inputs under flush; VOP3P inline-constant replication into both halves; ascending-lane order of same-address atomics; `s_movrel*` bounds; buffer `soffset` not range-checked; FLAT always treated as global (no LDS/scratch aperture). `replayer --twice` has only been tested on a race-free capsule.

## Three most likely ways the interpreter is wrong
1. **Float edge semantics.** Exactness is claimed for finite values. Weak points: which NaN payload is returned and whether it is quieted; min/max with signed zero and sNaN under IEEE=0/1; denormal flushing on inputs vs outputs for compares, `class`, min/max and conversions; when omod/clamp apply. These come from the ISA prose and LLVM folding rules, not from silicon.
2. **Memory addressing rules**, a likely source of false "no bug" results in bug classes 2 and 3: buffer bounds (`offset + size > num_records` per access; soffset and inst_offset not checked separately; partially out-of-bounds dwords); per-lane atomic ordering; FLAT apertures; raw 40-bit accesses straddling two 64 KiB directory entries (split and resolved per entry, which may not match the translator's lowering).
3. **Cross-lane and inactive-lane corner cases.** DPP16/DPP8 with inactive source lanes (`fi`, `bound_ctrl`, row/bank masks); `ds_swizzle`/`bpermute` reading disabled lanes (returns 0); `permlane` with `fi`/`bc`; `ds_permute` collision order; VOP3P `op_sel_hi` with inline constants. The property tests check these against my own reading of the ISA, so a shared misreading would not be caught.
