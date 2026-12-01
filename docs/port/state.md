# Current state (1 Dec 2026, 09:30)

## What to launch

All launchers are in `%USERPROFILE%\gta`. They only set real choices (console profile, DLSS mode, frame
generation, output size); every proven fix is a default inside the build.

| Launcher | Build (branch, commit) | Profile | Frame generation |
|---|---|---|---|
| `PLAY_GTA6_RT.cmd` | play-rt12 (`local/play-rt12`, 4ddde909) | Series S, 1280x720 rendered, DLSS Quality to 1920x1080 | off |
| `PLAY_GTA6_RT_FG.cmd` | play-rt11 (`local/play-rt11`, 200690d2) | Series S, as above | on |
| `PLAY_GTA6_SX.cmd` | play-rt11x (`local/play-rt11x`, 4e80e589) | Series X, 1706x960 rendered, DLSS Quality to 2560x1440 | off |
| `PLAY_GTA6_RT11.cmd` | play-rt11 | fallback | |
| `RUN_GTA6.cmd` | any: mine or an upstream build | picked in a small window | picked |

Why the launchers differ: play-rt12 (console frame pacing) is proven on the Series S save. Its Series X runs were
mixed (one bad run of 73.9 ms/f, one of 51.5), and its frame-generation run was never judged with the display on,
so those two launchers stay on the previous builds until checked.

## How fast (user save, ray tracing on)

Numbers from the judge lines of harness runs (`harness/.runq/done/*.out`, `vg6_history.txt`). Harness runs save a
screenshot every 8th frame; before the async read-back fix (in play-rt12) that added about 5 ms/f and a fake
40 ms hitch every 8th frame, so older harness numbers read worse than real play.

| Build, profile | ms/f (fps) | p50 | p99 | 1 % low | frames > 100 ms | runs |
|---|---|---|---|---|---|---|
| play-rt12, Series S | 36.0-41.8 (24-28) | 33.4-35.0 | 74-215 | 3.9-12.6 | 0-76 | r12t1, r12u1, r12s1, r12d1 |
| play-rt11, Series S | 42.9-43.6 (~23) | 35.8-35.9 | 114-116 | ~8 | 54-65 | p11ua1, p11ub1 |
| play-rt11x, Series X | 52.4 (~19) | 40.3 | 163 | 4.5 | 145 | xbxc1 |
| play-rt12, Series X | 51.5 / 73.9 | 46.3 / 55.4 | 149 / 243 | 5.0 / 3.3 | 58 / 141 | two runs, the second hit a walker blow-up |

The two worse play-rt12 S runs hit the boat-scene loading hitch, which every build has. Frame generation, where it
engaged, showed 2.00 frames per rendered frame and cost about 4-7 ms per rendered frame (play-rt10 era).

## What looks right

- Faces (the colour-garbage, rainbow and dark-face bugs of 29-30 Nov), including Jason's radio close-up on the boat.
- Ray-traced lighting on both profiles. Series X had no ray tracing at all until 1 Dec (see
  [efforts/series-x.md](efforts/series-x.md)).
- Series X brightness and eyes (were about 2x too bright with purple eyes).
- No smear rectangle next to the hint box (fixed by honouring the console's early-depth setting).
- Jason's shirt, water, the boat cutscene.

## What is still wrong

See [visual-issues.md](visual-issues.md) for screenshots and status. In short:

1. Office and indoor light that climbs and resets ("flicker") in about 40 % of runs.
2. A dark or grey face on Jason in one later boat shot (at the plane), intermittent, on every build.
3. A near-black cafe wall, seen in one run.
4. Textures that arrive late at some cutscene cuts (the game requests them late; our upload path is not the delay).
5. Hitches: the boat-scene load on every build, and walker blow-ups (frames of 50-900 ms) in some runs.
6. Smaller look differences vs the console: saturation and contrast, hair grain, Jason's beard in one shot.

## Built but not yet shipped

On local branches, waiting for one bundle ("play-rt13") and one round of checks:

| Change | Branch, commit | Status |
|---|---|---|
| Profiler stack walk that can't crash | `local/xunwind` bb8e487b | tested (20k corrupt stacks) |
| Constant-buffer descriptors in their own run (60 % fewer descriptor slots) | `local/xslot2` 2b6c1cc1 | works on S and X; two small texture differences in the replay check still unexplained |
| Boat-load fill wait removed | `local/xread` b208d4dd | one S run; X not run |
| Ray-tracing structure upload order | `local/landorder` c8ad9aa3 | correct, did not cure the blow-ups |

## The machine and the setup

- PC: i7-14700K (20 cores, 28 threads), 64 GB RAM, RTX 4080 SUPER 16 GB (about 15 GB usable), 4K monitor, Windows 11.
- A laptop (RTX 4070, 22 cores, 62 GB) runs offline checks in `~/sandbox` only.
- The game runs only through the harness queue with a firewalled build; never online.
- Private backup: the GitHub repo `SloppyBro/big-splash` (code and filtered notes, never game data).
