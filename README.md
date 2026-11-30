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

## Where it stands (30 Nov 2026, late)

Measured on one PC: Intel i7-14700K, 64 GB RAM, NVIDIA RTX 4080 SUPER 16 GB, 4K monitor. Ray tracing on, frame
generation off, a mid-game save; p50/p99 and 1% low come from the per-frame timing line added in play-rt11.

| Build / profile | Average | p50 frame | p99 frame | 1% low |
|---|---|---|---|---|
| `main` = `play/rt` = play-rt11, Series S (720p -> 1080p, DLSS Quality) | ~23 fps (43 ms) | 36 ms | ~115 ms | ~8 fps |
| play-rt11, Series X (960p -> 1440p, DLSS Quality) | ~21 fps (48.5 ms) | 39 ms | ~154 ms | ~6 fps |

play-rt11 adds, over play-rt8:
- Face texture corruption fixed (title uploads no longer land over card-written bake textures; full-coverage rule;
  remade pool copies upload in list order).
- RT builder garbage fixed (compacted size answered before it is read: VIctory-NVIDIA #718).
- Early depth honoured for pixel shaders the console runs depth-first (DB_SHADER_CONTROL): removes a fixed smear
  rectangle and other hidden-pixel writes (~3,000 pixel shaders).
- Upstream batch: particle light atlas as local waves (#3896/#3871), constant-trip loops (#3844), dword low-bit drop
  (#3894), pinned flips (#3840), foxhound ocean height read-back and native float ops.
- Resolution switch (Series S at higher output, Series X profile fits 16 GB at 1440p) and switch defaults
  (launchers only set real choices; see `launchers/` on the `harness` branch).

## Open problems

1. Stutters (p99 ~115 ms): for ~55 frames after world load the RT builder reads unbacked pages (zeros), making walks
   15-46x longer; texture streaming bursts re-send whole textures around a few new pages.
2. Speed: the submitting thread spends ~15 of ~31 ms/frame refreshing card copies of title memory; RT walkers are
   ~40 % of card time. Next experiments: a different memory model (software dirty tracking, GPU-owned data) and
   hardware DXR for the title's BVH.
3. Indoor/office flicker that comes and goes; a dark wall patch; Series X reads indoor scenes too bright.

Fixed so far: see `harness/SCORECARD.md` on the `harness` branch.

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
