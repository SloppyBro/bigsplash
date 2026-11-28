# UMA_PLAN: how we stop copying title memory (lab, 2026-11-28; one page, design only)

**Goal.** On the console the CPU and GPU share one memory. cgbase keeps two copies and syncs them every frame: it guards
pages, refreshes and sends changed ranges up, then compares and fetches what shaders wrote. Use direct access where the
contract allows it, and keep copies where it does not. VRAM fit (memXL0/2, local/cg-slotevict) comes first: moving buffers
into a card that is already over budget makes things worse.

## Where the time and memory go (measured, our PC: RTX 4080 SUPER, ReBAR on)
- Series S rl1 (11-26): prep 34.6 of 45 ms/f (watch 16.7, of which guards 14.1; moves 12.0), copy-back 14.3, fetch 4.4.
  GPU ~31 ms busy.
- Series X memXL11 (11-28): 98.6 ms/f, gpu 52.4, settle 52.1, ded 15,545 MB + shared 10,232 MB, PCIe rx 5.0 GB/s.
  The card is over its 14.9 GB budget and spills to PC memory.
- locum trace (memXL1): the whole VRAM segment is `local_bar_vram` (16,045 MiB, all CPU-visible). 15.4 GB of our
  allocations live there and 8.1 GB in non-local host memory. GPU upload heaps are supported
  (OPTIONS16.GPUUploadHeapSupported, resident.md probe).

## What others built (read, not run here)
- **Neptune** (ext/neptune_v102_src, docs/unified-memory*.md, crates/victory-memory-model):
  - **Contract.** Visibility only at guest edges: submission, signal->wait, observed completion, queue order.
    Safety: one execution must explain the whole trace.
  - **Machine.** A cpu_epoch per range and versions per queue, with twins only for units both sides store.
    Faults request bytes and never wait on gated work (W2). Delivery is of whole commands (W4).
  - **Placements.** Read-only VRAM replica when the CPU publishes and the GPU reads repeatedly. VRAM home plus readback
    on inspection when the GPU owns. Shared backing only where probes pass. Explicit copies stay as the control.
  - **2080 Ti measurements.** Opened heaps (OpenExistingHeapFromAddress*) work but are "diagnostic" heaps, each under
    4 GiB, and they lock pages (VirtualFree/Protect fail). A CPU write-back custom heap is not coherent inside a
    dispatch. Bus traffic runs at 13 GB/s, so a VRAM copy pays for itself after 1.1 passes.
  - **Model crate.** An offline model with witnesses W1-W12, a schedule explorer and a fake backend: a checker with no
    GPU.
- **kelvaroq 0063-uma.patch** (~2k lines: host/uma.rs, inplace/pool.rs, memory/pool.rs):
  - A pool of opened heaps over title memory. Constant fills up to 64 KiB are bound as CBVs straight into the pool
    (no copy) when the submission has no GPU writer.
  - Direct reads are tracked as spans per list, so a landing never lands under them.
  - README claims, not verified: copied bytes per frame fall from over 100 MB to under 8 MB; 22 ms of GPU work per
    open-world frame with the data in VRAM.
- **vilocity compat engine:**
  - One UMA region (default 2 GB; up to 16 GB as 4 GiB windows) opened as a heap. A console address's low 32 bits are
    the offset, so the recompiler's flat `mem` reads title memory with no copies.
  - Scattered or remapped pages are refused. Their GTA engine does not use it.
- **VIctory #3102 / #3118** (resident.md):
  - #3102: read-only buffers in GPU upload heaps. 256 MiB read in 0.38 vs 11.7 ms; refresh 32.8 vs 42.1 ms.
  - #3118: lazy copy-back. GPU-written pages land at the CPU's first touch.

## Buffer classes and where each could go
| Class (cgbase today) | Direct-access option | Cost / risk | Expected win |
|---|---|---|---|
| Read-only title buffers: VB/IB, read-only structured, no UAV (card copy + CPU side + send-up) | Home in a **GPU_UPLOAD heap**: the refresh writes straight into VRAM over BAR; drop the CPU side and the send-up | Write-combined memory, so never read on the CPU: the diff/compare must work from title memory and a dirty-page journal, not from the copy. A copy the GPU reads while the CPU writes needs a ring or version per submission (Neptune rule 5). Uses VRAM | "moves" and the send-up step; PC memory of the CPU sides |
| Small constant fills, up to 64 KiB a fill | Bind the CBV over title memory (kelvaroq) or a GPU_UPLOAD ring | Opened heaps: <4 GiB, pages locked (Neptune census: the title remapped 947 of 1,204 windows), "diagnostic" status. Ring: one upload a fill | prep time on S; nothing on the GPU bound |
| GPU-written buffers: UAV targets, counters, indirect args | VRAM home; lazy copy-back (land a page only on the CPU's first touch: a "landing owed" bit per block plus land-on-fault) | The fault path is the guards lock (24 ms/f of waits on S). Needs a T4 scenario: CPU reads N frames later, and CPU writes before reading | most of copy-back (14.3 ms/f on S) |
| 4 MiB windows / streaming pools (3.4-5.5 GB read over the bus) | VRAM (VICTORY_CARD_WINDOWS_MB, exists) or GPU_UPLOAD | Only once VRAM fits; it adds pressure on X | GPU time on X |
| Textures (host images, tiled layout differs) | None: they stay derived copies | Fit through eviction (cg-slotevict), not UMA | |
| Title memory in place as the home for GPU-heavy data | No: on a discrete card the bus runs at 13 GB/s, and VIctory measured it slower than VRAM copies | | |

## How we would verify (lesson: T3 replays cannot see host memory paths)
1. **Census first** (one Series X run, a switch): bytes per frame per class (who writes, how often), remaps per range,
   CPU reads of GPU-written pages. This decides the order of the rows above.
2. **Offline T0/T4:**
   - Port Neptune's witnesses W1-W12 as T4 coherence scenarios (WARP), one family per placement. The
     victory-memory-model crate is the oracle for each witness's required result.
   - Card matrix: `card_matrix`-style probes of GPU_UPLOAD (legal + cost), on our 4080. Neptune's 2080 Ti could not
     test this.
3. **Live:**
   - Each placement behind its own switch, off by default.
   - Checks in the style of Neptune's VICTORY_UPCOPY_CHECK / FETCH_CHECK (stale up-copies, torn fetches) must
     read 0.
   - The memory minute line covers card/shared/private memory.
   - A/B inside one run, since a run holds its own level: ms/f, prep/moves/back, PCIe rx. Then a smoke.

**Order:** fit (slot eviction / VRAM_TARGET per memXL2) -> census -> GPU_UPLOAD for read-only buffers -> lazy copy-back
-> direct CBVs only if prep is still the bound.
