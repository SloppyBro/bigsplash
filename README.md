# Big Splash

A private working fork of the community compatibility layer that runs the **Xbox Series build of Grand Theft Auto
VI** on a Windows PC, from a dump the owner supplies. The title's x86-64 code runs on the host CPU; the layer stands
in for the console's system libraries, translates the console's RDNA2 GPU programs to DXIL and its command streams
to Direct3D 12, and serves the title's FSR calls with DLSS.

> **No game files are in this repository**: no code, assets, shaders, saves, keys or anything derived from them.
> You need your own legally obtained copy of the title. Not affiliated with or endorsed by the title's developer or
> publisher. GPL-3.0-or-later, as inherited from VIctory (see *Lineage*).

**Goal:** an Xbox-accurate picture first (the title's own ray tracing, lighting and grading), then speed: the Series X
profile at a stable 30 fps with console frame pacing.

## Status (1 Dec 2026)

Measured on an i7-14700K, 64 GB, RTX 4080 SUPER 16 GB, mid-game save, ray tracing on, frame generation off.

| Profile | Build | ms/frame | p50 / p99 (ms) | Bottleneck |
|---|---|---|---|---|
| Series S, 720p -> 1080p (DLSS Quality) | `main` (play-rt12) | 36.0-41.8 | 33.4-35.0 / 74-215 | CPU: unified-memory emulation (~21 of ~23 ms prep) |
| Series X, 960p -> 1440p (DLSS Quality) | play-rt11x | ~52 | 40-46 / 149-163 | GPU: ~43 ms busy, walkers ~10 ms; plus CPU prep |

Frame generation works (2 shown per rendered frame, +4-7 ms per rendered frame).

**Correct now:** faces, the title's ray-traced lighting on both profiles (Series X had none before 1 Dec), Series X
brightness, early-depth-dependent effects, water.

**Open:** ray walkers running over zeroed structure data (the main stutter, frames of 50-900 ms in some runs), an
indoor GI ramp-and-reset flicker (~40 % of runs), a streaming hitch at the boat-scene load, one intermittent dark face,
late textures at some cuts. Full details in [`docs/port/`](docs/port/README.md).

## What this fork adds over its base

- Ray tracing that runs the title's own BVH builder and walkers (builder fixes, arena room, ordered fills, compacted
  size answered before it is read, RT heaps kept inside our page directory's 2^37 reach on both profiles).
- Face/bake texture coherence (uploads never land over card-written bakes; full-coverage skip rule).
- Early depth honoured per `DB_SHADER_CONTROL` (~3,000 pixel shaders).
- Console frame pacing (flip-gated origins, period-derived list cap, no-drain sweep).
- Frame generation at +4-7 ms, a resolution/profile switch (Series X fits 16 GB at 1440p), a release-build profiler,
  per-frame timing (p50/p99/1 % low), and switch defaults so launchers set only real choices.

## Documentation

[`docs/port/README.md`](docs/port/README.md) indexes the project docs: architecture (memory model, submission,
shaders, ray tracing, upscaling), frame budget, what blocks a stable 30 fps, every larger effort and what was tried,
the band-aids still in the build, visual issues, blockers, decisions and upstream picks.

## Branches

| Branch | Content |
|---|---|
| `main` | best build (play-rt12) + docs |
| `play/rt` | the play build as smoke-tested (play-rt12) |
| `base` | the base every build starts from (`local/cgbase`) |
| `harness` | tooling and notes: run queue, judges, gates, lane notes, launchers (`launchers/PLAY_GTA6*.cmd`) |

## Building and running

Rust (`rustup`), Git, the Visual Studio C++ build tools and a Windows SDK; then `cargo build --release`. DLSS and
frame generation need NVIDIA's Streamline (`VICTORY_STREAMLINE_DIR`, `VICTORY_DLSS=quality`, `VICTORY_FRAMEGEN=1`);
ray tracing needs `VICTORY_BVH_BUILDER=1`. The launchers on the `harness` branch show the full environment. The
harness scripts assume a local layout (your own game dump, a firewalled executable, the SDK outside the repo); read
`harness/README.md` first. Nothing here downloads or ships game data.

## Lineage and credits

| Project | Role |
|---|---|
| [Marvisak/VIctory](https://github.com/Marvisak/VIctory) | the original layer |
| codec-d's cool_fox / CGBJ | our base (repository since deleted) |
| [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) | many fixes: BVH size answer (#718), loops, light atlas, pinned flips, profiler ideas |
| [readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound) | water, ocean height read-back, native float ops |
| [oberon-gg/miranda](https://github.com/oberon-gg/miranda) | profiler idea |
| fxceless/victory-gta6, Peppacodes, kelvaroq, skornuta, advantyx/VIctyx, Neptune | earlier fixes and ideas |
| [ProjectLeonida/mandy](https://github.com/ProjectLeonida/mandy), [vktory6/VKtory](https://github.com/vktory6/VKtory) | studied (Vulkan, memory) |

Each commit names where its change came from. Thank you to all of them.

## License

GPL-3.0-or-later, as inherited from VIctory. See `LICENSE`.
