# Big Splash

A working fork of the community compatibility layer that runs the **Xbox Series build of Grand Theft Auto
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
late textures at some cuts. Full details in [`docs/`](docs/README.md).

## What this fork adds over its base

- Ray tracing that runs the title's own BVH builder and walkers (builder fixes, arena room, ordered fills, compacted
  size answered before it is read, RT heaps kept inside our page directory's 2^37 reach on both profiles).
- Face/bake texture coherence (uploads never land over card-written bakes; full-coverage skip rule).
- Early depth honoured per `DB_SHADER_CONTROL` (~3,000 pixel shaders).
- Console frame pacing (flip-gated origins, period-derived list cap, no-drain sweep).
- Frame generation at +4-7 ms, a resolution/profile switch (Series X fits 16 GB at 1440p), a release-build profiler,
  per-frame timing (p50/p99/1 % low), and switch defaults so launchers set only real choices.

## Documentation

[`docs/README.md`](docs/README.md) indexes the project docs: architecture (memory model, submission,
shaders, ray tracing, upscaling), frame budget, what blocks a stable 30 fps, every larger effort and what was tried,
the band-aids still in the build, visual issues, blockers, decisions and upstream picks.

## Layout

| Path | Content |
|---|---|
| `crates/`, `apps/`, `xtask/`, `tests/` | the layer: HLE, shader translator, GPU backend, runner (best build: play-rt12) |
| `docs/` | project docs; [`docs/platform-notes.md`](docs/platform-notes.md): the console facts the design leans on (public sources and our own measurements) |
| `harness/` | tooling and working notes: run queue, judges, gates, profiler and benchmark scripts, the multi-build launcher (`run_menu.ps1`), status, plans, lane notes |
| `launchers/` | `RUN_GTA6.cmd` (the launcher: our build and the upstream forks, with console, resolution, DLSS, RT, frame generation, stats and full-screen choices) and the older per-build `PLAY_GTA6*.cmd` |

The history keeps every commit of the fork and of the harness notes; paths, machine names and non-public SDK
material were removed from all of it.

## Building and running

Needs Rust (`rustup`), Git, the Visual Studio C++ build tools and a Windows SDK, your own dump of the title, and
NVIDIA's [Streamline](https://github.com/NVIDIA-RTX/Streamline) SDK (v2.x) for DLSS. Nothing here downloads or ships game data.

1. `cargo build --release` (the program is `target\release\victory.exe`).
2. Copy `victory.example.toml` to `victory.toml` and set `game_dir` to the folder with `game_scarlett_master.exe`.
3. Keep the game offline: give `victory.exe` an outbound firewall block rule.
4. Start it with the recommended settings below (PowerShell, from the repository folder).

### Recommended settings (what we play: `main` = play-rt12)

| | Series X (recommended) | Series S (faster) |
|---|---|---|
| Console | `--console series-x` | `--console series-s` |
| Output | `VICTORY_OUTPUT=2560x1440` (960p scene) | 1920x1080 (the default; 720p scene) |
| Ray tracing | on: `VICTORY_BVH_BUILDER=1` | on |
| DLSS | `VICTORY_DLSS=quality` | `quality` |
| Frame generation | off (`VICTORY_FRAMEGEN=0`); `1` works, at +4-7 ms per rendered frame | off |
| Measured (RTX 4080 SUPER) | ~44-52 ms/frame, the GPU is the limit | ~36-42 ms/frame, the CPU is the limit |

Keep ray tracing on: the title's lighting is ray traced, and without it the picture is too bright and not
console-like.

```powershell
# the switch set every run of ours uses (buffer copies, submission, texture streaming)
$set = 'THIN=1 JOIN_PARTS=8 RELAY=2 RELAY_COPY=1 WIDE_BACK=1 CARD_REHASH_RUNS=1 JOIN_COPIES=1 CARD_STEPS=2 CARD_AWAKE=1 ' +
       'CARD_BUFFERS_MIN_KB=64 INDIRECT_WINDOW=1 INDIRECT_BATCH=2 UPLOAD_AHEAD=1 SHOW_AFTER=1 MAP_THREADS=1 ' +
       'TEXTURE_NO_WAIT=1 LEVELS_ON_DEMAND=1'
foreach ($kv in $set.Split(' ')) { $k, $v = $kv.Split('='); Set-Item "Env:VICTORY_$k" $v }
# the choices (Series X, as recommended)
$env:VICTORY_STREAMLINE_DIR = 'C:\path\to\streamline\bin\x64'
$env:VICTORY_BVH_BUILDER = '1'; $env:VICTORY_DLSS = 'quality'; $env:VICTORY_FRAMEGEN = '0'
$env:VICTORY_OUTPUT = '2560x1440'
.\target\release\victory.exe run 'D:\path\to\game_scarlett_master.exe' --execute --console series-x
```

Optional: `VICTORY_PANEL=1` (fps and timing panel). The first start translates the title's shaders and is slow;
later starts use the cache. `launchers/RUN_GTA6.cmd` with `harness/run_menu.ps1` is our own menu for this build and
the upstream forks; it assumes our folder layout, so read it as an example rather than run it as is.
The harness scripts likewise assume a local layout; read `harness/README.md` first.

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
