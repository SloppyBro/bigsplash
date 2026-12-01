# GTA VI (Xbox Series build) on PC: project docs

Curated documentation. Raw working notes (lane notes, plans, backlog) stay in `harness/`; numbers here cite the runs
they come from.

## Project

- Runs the game's Xbox Series build on Windows via our private fork of the VIctory compatibility layer (base: CGBJ),
  `ext/victory-gta6`. Game x86-64 code runs natively; Xbox OS/library calls are emulated (HLE); RDNA2 shaders are
  translated to DXIL on D3D12; FSR calls are served by DLSS (Streamline).
- Target: correctness first, then the Series X profile at a stable 30 fps with console frame pacing.
- Machine: i7-14700K, 64 GB, RTX 4080 SUPER 16 GB, 4K monitor.

## State (1 Dec 2026)

| | Series S (play-rt12) | Series X (play-rt11x) |
|---|---|---|
| ms/f, user save, RT on | 36.0-41.8 | ~52 |
| p50 / p99 | 33.4-35.0 / 74-215 | 40-46 / 149-163 |
| floor | CPU prep ~23 ms/f (memory emulation ~21) | GPU busy ~43 ms/f (walkers ~10) + CPU prep |

Open: walker blow-ups (main stutter), office GI flicker (~40 % of runs), boat-load streaming hitch, one intermittent
dark face, late textures at cuts (title-side). Details: [state.md](state.md).

## Index

| Page | Content |
|---|---|
| [state.md](state.md) | builds, launchers, measured numbers, shipped vs built-not-shipped |
| [architecture/overview.md](architecture/overview.md) | pipeline from game code to screen |
| [architecture/memory.md](architecture/memory.md) | unified-memory emulation: copies, refresh, write tracking, page mapping, costs |
| [architecture/gpu-submission.md](architecture/gpu-submission.md) | lists, flights, waits, descriptor pool, frame pacing |
| [architecture/shaders.md](architecture/shaders.md) | RDNA2 -> DXIL translation, limits, early depth, float modes |
| [architecture/ray-tracing.md](architecture/ray-tracing.md) | the title's own BVH builder and walkers on our side |
| [architecture/upscaling.md](architecture/upscaling.md) | FSR -> DLSS, frame generation, output resolution |
| [performance/frame-budget.md](performance/frame-budget.md) | stage times, card time per pass, ceilings, spike sources |
| [performance/road-to-30.md](performance/road-to-30.md) | what blocks stable 30 fps, levers ranked |
| [efforts/](efforts/) | per effort: what was tried, what worked, what is open |
| [band-aids.md](band-aids.md) | workarounds and approximations in play builds, with their root fixes |
| [visual-issues.md](visual-issues.md) | open and fixed differences vs the console |
| [blockers.md](blockers.md) | technical and process incidents, and the rules they produced |
| [decisions.md](decisions.md) | settled decisions |
| [upstream.md](upstream.md) | related projects, what we took or rejected |
| [tooling.md](tooling.md) | harness, gates, counters, measurement traps, the `RUN_GTA6.cmd` launcher |
| [replay.md](replay.md) | recording one frame's D3D12 work and running it again (upstream tool doc) |
| [asset-policy.md](asset-policy.md) | rule #1: nothing from the game is stored in the repository (upstream policy, enforced in code) |

## Terms

ms/f: milliseconds per frame (33.3 = 30 fps). p50/p99: median/99th-percentile frame time. 1 % low: frame rate of the
slowest 1 % of frames. Prep: submitting-thread CPU time per frame. Card copy: GPU-side copy of game memory. Flight:
a submitted, unfinished command list. Settle: waiting for flights so the CPU sees GPU writes. Walker: the title's
ray-traversal shader. Run: one automated session via the harness queue.
