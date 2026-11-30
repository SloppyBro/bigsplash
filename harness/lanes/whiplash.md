# lane whiplash (11-30, read-only review): what Whiplash-NVIDIA has that we and the upstreams lack
Source: ext/whiplash_src/Whiplash-NVIDIA (third-party copy, no exe/dll, no git history). Scope narrowed by the lead to
NVIDIA only. The launcher was reviewed only for red flags. Nothing was built or run. Paths below are relative to
ext/whiplash_src/Whiplash-NVIDIA/crates unless they say otherwise.

## Base
- Best guess: trustno1 VIctory-NVIDIA main around 2026-11-28, reworked heavily on top of that, plus CGBJ pieces.
- Evidence for that guess:
  - Exact blobs found only in trustno1 (and not in our play-rt8): victory-gpu/src/book.rs = trustno1 b88632c7 (from
    9b712a6a, 11-27) and victory-gpu/tests/replay.rs = 5817e93c (9c768170, 11-28).
  - It lacks trustno1's later 11-28 work: docs/fork-ray-tracing.md has no BVH_SIZE_ANSWER (801070ae) and no
    MEMORY_OWNED (59e7a013).
  - The 65 exact-blob matches tie across many trustno1 commits, so there is no single commit to point at.
- Diff size against the nearest candidates: 53-97k lines over the .rs files.
- CGBJ origin:
  - precompiled.rs says "Based on gear-cgbj@cdb5a1e".
  - The launcher removes the old "cgbj-block" firewall rules and watches C:\cgbj\prtest\lock.
  - The launcher's team switches (RELAY, CARD_*, JOIN_*, THIN) are CGBJ's.
- GitHub: ldx-007/Whiplash-NVIDIA is one import commit made 11-30 (no history).
- The copy is PARTIAL: only top-level src files. emit/, gfx10/, lower.rs, the hle modules and the
  host/descriptor/list subfolders are missing, so translator-side halves (for example the NaN meter's emit part)
  cannot be read.

## Ranked: Whiplash-only (absent from trustno1 main, VIctory main, foxhound, fxceless, cgbj, cool_fox, our play-rt8)
| # | Item | Area | Helps our open problem | Ref |
|---|---|---|---|---|
| 1 | Priority readbacks: GetBVHCompactedSize-style tiny readbacks (<=64 KiB) fetched on a separate FastCopy queue ahead of bulk relay. Default ON (`VICTORY_PRIORITY_READBACK=0` turns it off) | RT/BVH, sync | Builder lane: stale compacted sizes, garbage headers, clones overrunning their target. Also: we lack trustno1 801070ae `VICTORY_BVH_SIZE_ANSWER`, the upstream fix for the same thing | victory-gpu/src/host.rs:13206, :13453, :3712, :10017 |
| 2 | Residency manager: one 4-tier (Green..Red) VRAM/commit state machine; cheapest reclaim first; stage 2 unmaps the top mips of sparse textures (`D3D12_TILE_RANGE_FLAG_NULL`) before any whole-texture eviction; `VICTORY_VRAM_BUDGET_MB` ceiling | VRAM, streaming | Over VRAM budget (13.7-14.9/15 GB); Series X needs to fit in VRAM; texture refills | victory-gpu/src/residency.rs:1-40 (1301 L; ours 201 L), tiles.rs:147 (`SPARSE_ALL_2D`), host.rs:13180 |
| 3 | GPU-resident ownership (`VICTORY_GPU_RESIDENT=1`): GPU-written 64 KiB pieces of card buffers stay in VRAM with no hashing, readback or land; a PAGE_NOACCESS trap pulls a piece back on CPU touch and demotes it; circuit breakers per 4 MiB chunk and per arena | coherence, CPU | Prep-thread cost (hash, land, relay); maybe the office flicker / warm light (overlap/coherence). High risk: a VEH on title memory | victory-gpu/src/gpu_owned.rs:1-60 |
| 4 | NaN meter (`VICTORY_NAN_METER=1`, `VICTORY_NAN_ORIGIN=<hash>`): per-pipeline counts of NaN/Inf exported to float targets or stored through typed views; per-instruction counts for named programs. The picture is unchanged | diag, translator | Rainbow face, black heads, speckles: finds the program making the NaNs. Also: `VICTORY_LIVE_QUADS` notes that killed lanes can inject NaNs into quad ops / bloom | victory-gpu/src/nanmeter.rs:1; victory-shader/src/structure.rs:663 |
| 5 | Sparse LOOSE windows (`VICTORY_SPARSE_WINDOWS[_MB]`): 4-12 MiB root/mesh windows become reserved buffers whose 64 KiB tiles map on first use; the CPU mirror commits on first touch; recycled tiles are fence-quarantined. Claims 4-5 GiB of shared-memory spill removed | memory, VRAM | VRAM, system commit, Series X fit | victory-gpu/src/sparse_buf.rs:1-35 |
| 6 | No-store rule: the translator records which used resources a program can write; the host skips post-submission compares for ranges no shader in the submission can write | CPU overhead | Prep thread (compares after lists) | victory-shader/src/written.rs:1, :114 |
| 7 | GPU read-only split (`VICTORY_GPU_READONLY_SPLIT`, on): ranges the title allocated GPU-read-only are cut out of gpu_writes and land. Extends trustno1's `GPU_READONLY` list (trustno1 shadow.rs:3614, = HARVEST #1014), which play-rt8 also lacks | CPU, coherence | Prep thread; fewer wrong landings over descriptor heaps | victory-gpu/src/gpu_ro.rs:1; shadow.rs:4320, :5639 |
| 8 | Translator recursion guard: analyses note their depth and fall back before the pipeline workers overflow their stack ("victory-pipelines-7 has overflowed its stack" during the world load) | stability | Crashes on large programs; check our logs for that line | victory-shader/src/depth.rs:1, :79 |
| 9 | Precompiled pipeline methods 0x1c8/0x218 built from an offline index (`victory shaders`, cache folder `precompiled/`) | startup, PSO | Low: PASS_LEDGER L5/L6 says the title falls back. Saves startup work only | victory-gpu/src/precompiled.rs:1; device.rs:402-405; pipeline.rs:1421, :1463 (ours: device.rs:354 unknown_pipeline) |
| 10 | Diagnostics: `VICTORY_CAPTURE_FREEZE` (title clock clamp so its 30 s GPU watchdog survives PIX/RenderDoc captures), `VICTORY_TITLE_EVENTS` / `PASS_EVENTS` (title markers on host lists), `VICTORY_PC_VIEWS=<hash>`, `VICTORY_ACCESS_CENSUS`, Aftermath | tooling | Capture lane / RenderDoc of the rainbow and flicker frames | victory-hle/src/clock.rs:1; victory-gpu/src/title_events.rs:1, pc_views.rs:1, access.rs:1, aftermath.rs |

Also unique, not ranked:
- `VICTORY_PLANE_NOW`: the depth plane is resolved before the same list reads it (host.rs:2885). Same idea as
  HARVEST #5 / trustno1 #1541.
- `VICTORY_ALIAS_CAST` (resource.rs:1857) and the RGB9E5 cast fix (docs/findings.md:112).
- `VICTORY_SPLIT_DISPATCH` (indirect.rs:34). We already run the wide path, so it is not needed.
- `VICTORY_RECHECK_TAIL` (draw.rs:1290), `VICTORY_HOLES_ONCE` (watch.rs:3875).
- mimalloc switch allocator (victory-gpu/src/lib.rs:31).

Not worth taking:
- ambient.rs (228 KB ambient-light stand-in: an ambient hack we reject).
- docs/external-rd-roadmap.md (AI-written proposals, nothing measured).

## Launcher (Whiplash-Launcher, red flags only)
- Set-WhiplashContainment.ps1 needs admin. It removes the earlier "whiplash-block *" / "cgbj-block *" rules for the
  same exe path, adds two Windows Firewall rules (inbound and outbound Block, Profile Any, program = that exe) and
  prints the profiles' firewall state (lines 32-45). It changes nothing else. The UI starts it elevated through
  RunAs (lib/Ui.ps1:1287).
- Other changes it makes to the machine:
  - HKCU AppCompatFlags\Layers HIGHDPIAWARE value for the exe (lib/Machine.ps1:221-229).
  - Start Menu and Desktop shortcuts that run with `-ExecutionPolicy Bypass` (Install-Whiplash.ps1).
  - Save backups before each launch.
  - Optional full-screen screenshots every 30 s while the game runs (lib/Run.ps1:125-166, off by default).
  - Log bundles redact the user profile, user name and PC name.
- No downloads, git or network calls found. data/known-good.json holds SHA-256s of the title's files (1.0.2.1).
- Verdict: no red flags.
- Useful defaults:
  - The team preset: `TEXTURE_NO_WAIT=1 RELAY=2 WIDE_BACK=1 CARD_REHASH_RUNS=1 JOIN_COPIES=1 INDIRECT_WINDOW=1
    RELAY_COPY=1 CARD_STEPS=2 INDIRECT_BATCH=2 MAP_THREADS=1 TITLE_PRIORITIES=0 CARD_AWAKE=1 SHOW_AFTER=1
    AMBIENT=0.8`, plus `THIN=1 JOIN_PARTS=8 UPLOAD_AHEAD=1` (lib/Core.ps1:215-227).
  - Resolution modes use `VICTORY_OUTPUT` / `VICTORY_RENDER_SCALE` (lib/Core.ps1:261-271).

## Next (for the lead)
- Builder lane: read #1 together with trustno1 801070ae (BVH_SIZE_ANSWER). Both target the stale compacted-size slot
  behind the garbage headers.
- Res/VRAM lane: #2 + #5 are the best candidates for the Series X VRAM fit.
- The rainbow item: #4. The meter's emit half is not in this copy; trustno1/VIctory have no equivalent.
