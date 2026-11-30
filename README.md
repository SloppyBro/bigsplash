# Big Splash

A private working fork of the community compatibility layer that runs the **Xbox Series (Scarlett) build of
Grand Theft Auto VI** natively on a Windows PC, from a dump the owner supplies. The title's x86-64 code runs
directly on the host CPU. The layer stands in for the console's system libraries and translates the console's
RDNA2 GPU programs and command streams to Direct3D 12.

> **No game files are in this repository**: no code, assets, shaders, saves, keys or anything derived from them.
> You need your own legally obtained copy of the title. This project is not affiliated with or endorsed by the
> title's developer or publisher. It builds on GPL-3.0-or-later work (see *Lineage*), and so is GPL-3.0-or-later.

**Goal:** an Xbox-accurate picture that is playable, not a faster picture with work cut out. Correctness first
(the title's own ray tracing, its own lighting and grading), then speed.

## Where it stands (30 Nov 2026)

Measured on one PC: Intel i7-14700K, 64 GB RAM, NVIDIA RTX 4080 SUPER 16 GB, 4K monitor, Series S profile
(the title renders 1280x720, DLSS Quality outputs 1920x1080).

| Build | Frame time (rendered) | Shown with frame generation |
|---|---|---|
| Base, ray tracing off | ~33-35 ms (the title's 30 fps cap) | - |
| **Correct ray tracing** (`main` = `play/rt` = play-rt8) | ~45 ms menu save; ~46-56 ms a mid-game save | ~44 fps (menu save) |

play-rt8 adds, over the earlier RT builds: ordered fills (no random 100+ ms runs), frame generation that costs
4-7 ms instead of 30-40 (VRAM hold-back and Reflex pacing fixed), the walker rebind (rare rainbow faces), merged
XMem page mapping (the loading gap before a cutscene ~1 s instead of 3-6 s), VIctory-NVIDIA #1062 and #328, and the
title's RT heap held below 2^37 (no more runs without ray tracing). Launcher switches: see `launchers/PLAY_GTA6_RT.cmd`
on the `harness` branch.

What is new here, as far as we know not in any other public fork:
- **The title's own ray tracing, verified.** The BVH builder's bottom-level structures (91%, the rest edge
  numerics) and the top level (604 instances, none dropped) were checked against brute-force rays.
- **The ray-tracing hit-counter fix.** A wave-aggregated atomic in the hit allocator undercounted on 32-lane hosts
  (1,770 hits against 3,703), so rays overwrote each other's hits and rooms went black. Fixed by preferring the
  exact paired-lane translation (now the default).
- **The "GIF colours" banding narrowed down.** In banded runs, the colour-grading table's blend chain stops being
  issued: the title's CPU decides it from GPU results it reads back, and complete copy-back removes the latch.
- **An offline verification ladder**: corpus validation, an independent decoder oracle (AMD's machine-readable ISA,
  8.68M instructions agree), wave interpretation against the card, golden-frame replay gates with noise masks,
  host-memory coherence scenarios (including Neptune's witnesses), and a smoke start before any build is played.

## Open problems

1. **RT builder header garbage** on dynamic structures (the compacted size is read before it lands): fixed by
   VIctory-NVIDIA #718 (`VICTORY_BVH_SIZE_ANSWER`), -70 % builder faults and ~25 fps rendered on a mid-game save; held
   back from the next build by a face-colour regression under investigation.
2. **Office flicker / warm light** that comes and goes; rare rainbow faces (the rebind hides the cause).
3. **Video memory** at 14-15 GB of 15; **resolution** 720p internal; **Series X** profile needs ~17.5 GB (next work).
4. Look differences vs the console: colour saturation, hair grain, some facial hair.

Fixed since 28 Nov: see `harness/SCORECARD.md` on the `harness` branch.

## Branches

| Branch | What it is |
|---|---|
| `main` | **our best build: correct ray tracing** = `play/rt` plus this README |
| `base` | the base every build starts from (`local/cgbase`) |
| `play/rt` | the correct-ray-tracing play build (play-rt8), as smoke-tested |
| `harness` | the tooling: run queue, judges, gates, plans (`STATUS.md`, `PRIORITIES.md`, `TECH_PLAN.md`, `UMA_PLAN.md`), lane notes, and the `PLAY_GTA6*.cmd` launchers |

## Building and running

The code builds like its upstream (whose README is kept at `docs/UPSTREAM_README.md`): install Rust (`rustup`),
Git and the Visual Studio C++ build tools with a Windows SDK, then `cargo build --release` here on `main`, or on
`base` / a `play/*` branch. Ray tracing needs `VICTORY_BVH_BUILDER=1`; DLSS and frame generation need NVIDIA's
Streamline DLLs (`VICTORY_DLSS=quality`, `VICTORY_FRAMEGEN=1`, `VICTORY_STREAMLINE_DIR`), see
`launchers/PLAY_GTA6_RT.cmd` on the `harness` branch. The `harness` branch
holds the scripts that build, run and judge it (`vg6_build.sh`, `vg6_try.sh`, `play_vg6.sh`) and the Windows
launchers. They assume a local layout (a game dump, a firewalled exe, the Streamline SDK outside the repo), so
read `harness/README.md` first. Nothing here downloads or ships game data.

## Lineage and credits

Built on [Marvisak/VIctory](https://github.com/Marvisak/VIctory) and its forks, all GPL-3.0-or-later. Our base
comes from codec-d's cool_fox / CGBJ line, with fixes taken from VIctory, fxceless/victory-gta6,
trustno1-coder/VIctory-NVIDIA, Peppacodes, kelvaroq, foxhound, skornuta's memory stack, advantyx/VIctyx, Neptune
and others. Each commit names where its change came from. Thank you to all of them.

## License

GPL-3.0-or-later, as inherited from VIctory. See `LICENSE`.
