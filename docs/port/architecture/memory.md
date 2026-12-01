# Memory: emulating the console's unified memory

On the console, CPU and GPU read and write one shared memory. On the PC the game's memory lives in our process
(system RAM) and the GPU works on **card copies** in its own 16 GB. Everything below exists to keep the two consistent.
It is the biggest cost in the frame and the cause of several bug classes.

## The moving parts

| Part | What it does | Where |
|---|---|---|
| Write tracking ("write watch", "guards") | finds which pages the game's CPU code changed: Windows write-watch queries plus page protection (VirtualProtect) traps on hot ranges | `watch.rs` |
| Refresh | before a command list runs, compares and re-uploads changed parts of the memory it reads (hashing, detiling textures, copying to staging) | `shadow.rs`, `upload.rs`, `texture/` |
| Card copies | GPU-side copies of buffers and textures, in pool blocks; textures that don't fit are placed in free space or kept in PC memory | `pool.rs`, `resource.rs` |
| Landing (copy-back) | when the game may read what the GPU wrote, waits for that GPU work ("settle") and copies the bytes back | `land.rs`, `memory.rs` |
| Page mapping | the game remaps memory pages (XMem, `CopyPageMappings`); we follow it on the CPU side and in the card copies | `xmem.rs`, `remapland.rs` |
| By-address reads | some shaders (the ray walkers) read game memory by raw address; a page directory maps addresses to card copies, filling missing pages on demand (capped at 2048 pages per frame) | `faultbook.rs`, `memory.rs` |
| Arenas | card memory reserved for ray-tracing structures (`VICTORY_ARENAS_MB=2048`) | `memory.rs` |
| Sweep | about every 1.5 s frees card copies nothing used recently; they are made again on next use | `pool.rs` |

## What it costs (play-rt11, Series S user save, about 43 ms/f)

From the memory lane's class breakdown (`harness/lanes/xmem.md`, runs p11ua1/ub1, xmt1). About **21 of the ~24 ms**
the submitting thread spends preparing each frame is memory work, and that thread is on the critical path.

| Class | Cost per frame | Idea that would remove it | Max gain |
|---|---|---|---|
| Copying game buffers to the card (refresh + card-side copies) | ~6.0 + 3.9 ms | map game buffers in place for the GPU | ~10 ms |
| Write tracking (queries, protection changes, kernel calls) | ~3.3 + 3.1 + 2.5 ms | track only where the card holds copies; batch protection changes | 3-6 ms |
| GPU-written data (merging, waits, read-backs) | ~2.8 ms merge + ~5 ms settle + 3.5 ms read-backs | keep GPU-written data on the card until the game really reads it | 5-8 ms |
| Following page aliases | 0.3-1 ms (10x in montages) | key card copies by physical page | mostly correctness |
| Texture refresh (all threads) | 6.6-7 ms | send only changed parts of streaming textures | a share of it |

None of the big three ideas is built yet; they are the main remaining speed lever
([../performance/road-to-30.md](../performance/road-to-30.md)).

## Known limits and decisions

- **2^37 address reach.** Our page directory reaches addresses below 2^37 (128 GiB). The game reserves big heaps for
  render targets and ray-tracing data; if they land above 2^37 the GPU can't see them. Before 30 Nov that silently
  dropped all ray-tracing structures in some runs (overbright pictures). The fix reserves one block below 2^37 at
  startup (40 GiB for S, 60 GiB for X) and places every large request inside it. Reaching 2^40 would be the
  long-term fix ([../band-aids.md](../band-aids.md)).
- **The 2048-page fault cap.** Pages a walker reads that have no card copy are filled on demand, at most 2048 per
  frame. Raising the cap for every page was tried and breaks the picture (stale CPU copies overwrite GPU-written
  data), so it stays ([../decisions.md](../decisions.md)).
- **Page mapping order.** The console applies page remaps in GPU queue order; we apply them when the game calls.
  Measured as not causing the bugs we chased, but it is a known deviation.
- **Sweep and remade copies.** A copy freed by the sweep and made again must be refilled completely before anything
  reads it. The face bugs and the `PRELUDE_UPLOADS=again` rule live here
  ([../efforts/faces.md](../efforts/faces.md)).
- **Boat-scene burst.** When the game streams heavily (2,300-4,200 page mappings per second), our protection changes
  and the game's mapping calls contend for the same Windows address-space lock: mapping calls get about 10x slower
  ([../efforts/boat-load.md](../efforts/boat-load.md)).

## Prior art we compared against

Xenia (GPU-written ranges tracked, lazy read-back), Dolphin, RPCS3 (write-colour buffers), the Ryujinx/yuzu family
(buffer caches with software tracking), Cemu, PCSX2's texture cache, and in our own family VIctory-NVIDIA (#2776
in-place windows, #4173 written-page marks, #3838 copy-back by memory class, reverted for broken faces), VKtory's
unified memory on Vulkan, mandy, Kelvaroq, Whiplash (GPU-resident buffers; reported to crash about 2 minutes in).
Full table: `harness/lanes/xmem.md`. Copilot research reports on this topic: `%USERPROFILE%\xresearch\`
(`dirty_tracking_win`, `vk_guestmem_win`).
