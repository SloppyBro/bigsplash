# Ray tracing: the game's own builder and walkers

## How the game does ray tracing

The game does not use a ray-tracing API. It ships its own **structure builder** (`XboxBvhBuilder.dll`, compute
shaders that build and refit bottom-level structures (BLAS) and a top-level structure (TLAS)) and its own **walkers**
(compute shaders that traverse those structures, using the console GPU's hardware ray/box and ray/triangle
intersect instruction). Some structures ship prebuilt in a **packed** form and are unpacked at load.

## How we run it

- The builder and the walkers are translated like any other shader. Only the intersect instruction is emulated.
- Structures live in **arenas** (card memory reserved for them, `VICTORY_ARENAS_MB=2048`); walkers read structure
  nodes and geometry **by address** through our page directory (see [memory.md](memory.md)).
- Packed structures are uploaded and unpacked through our `land()` path.

## Main walker programs

`f22a76fc` (TraceRays, also feeds the indoor lighting probes), `6d7fe774`, `3592426e`, `b58eb3ca`, and smaller ones.
Builder stages include `5062bc7a` (BLAS update, vertex step), `190fbf0e` (TLAS), `5279ae36` (refit).

## Fixes that made ray tracing correct (29 Nov - 1 Dec)

| Fix | Problem it solved |
|---|---|
| builder translation + hit counter (`PAIRED_FIRST`) | violet "miss" shading, black rooms |
| arena room (`VICTORY_ARENAS_MB`) | freeze on first load, user-save crash |
| ordered uploads (`PLACED_ORDER`, `PLACED_FILLS`) | random 100+ ms runs |
| compacted size answered before it is read (`BVH_SIZE_ANSWER`, VIctory-NVIDIA #718) | garbage structure headers; builder faults -70 % |
| RT heap below 2^37 (`XMEM_RT_LOW`), then one reserved block per console | runs with no structures at all (overbright); all Series X runs before 1 Dec |
| upload order for replaced structures (`VICTORY_LAND_STAGE`, not shipped) | bytes reached the card one submission late |

## What it costs

Series X, user save: ray tracing costs about **11.6 ms/f** (52.4 ms/f with, 40.8 without; runs xbxc1 and sxoff1).
The profiler shows the walkers at about 9.7 ms/f median (25 % of GPU time); the builder at most 0.9 ms/f. So the cost
is almost all walking. Each walker step does about 3 dependent memory loads through the page directory where the
console does one.

## The open problem: walker blow-ups

In some runs the walkers suddenly take 50-900 ms per frame for tens of seconds, the main stutter left
([../efforts/rt-stutter.md](../efforts/rt-stutter.md)). What is known:

- Rays run to the walk's 4,096-iteration limit (1,300-21,700 lanes per frame in blow-ups vs 0-12 calm).
- They stand on zeros inside structures the game rebuilt at runtime (refit in place, compaction destinations), or at
  addresses 2-4x those structures' addresses, in memory that isn't committed.
- Bursts of same-address packed-structure replacements come right before the first blow-up in each run.
- Ruled out: missing pages (a symptom), packed-structure uploads, our address math adding a base twice, compaction
  copies reading a different copy, our cleanup freeing pages.
- Open lead: the GPU may read a stale copy of the TLAS instance list, which sits in an upload ring the game rewrites
  every frame.

## Hardware ray tracing (DXR)

Not used. VIctory-NVIDIA merged a DXR path (#3706) that lifts the game's traversal loops to RayQuery. We measured
the most it could gain and read its design: see [../efforts/hardware-rt.md](../efforts/hardware-rt.md). Parked until
its device-removal bug on our exact card is fixed upstream (#4323) and Series X has about 1 GB of video memory to
spare.
