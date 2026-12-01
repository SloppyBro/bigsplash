# Effort: hardware ray tracing (parked)

## Ceiling measurements (RT work off: `BVH_BUILDER=0 BVH_MISS=1`)

| Profile | RT on | RT off | Max gain |
|---|---|---|---|
| Series S (hwoffa1/b1 vs p11ua1/ub1) | 42.9-43.6 ms/f, p99 114-116 | 34.6-35.7, p99 74-82 | -8 ms/f, -37 ms p99 |
| Series X (sxoff1 vs xbxc1) | 52.4 | 40.8 | -11.6 ms/f |

On X the walkers are ~9.7 ms/f median (profiler), the builder <= 0.9 ms/f: the cost is walking. Cut spikes are
mostly not RT (270-580 ms worst frames with RT off on S).

## Upstream state

- VIctory-NVIDIA #3706 (merged): DXR 1.1 BLAS from XboxBvhBuilder, traversal loops lifted to RayQuery. ~14k lines
  from a tree 3,062 commits ahead; trial apply gave 56 conflict hunks; it replaces the builder module, dropping our
  builder fixes (`BVH_SIZE_ANSWER`, rebind).
- Band-aids in it (by our rules): synthetic triangle vertices (normal faces the ray), forced miss for unlifted loops,
  instances masked while their BLAS waits under a memory budget.
- #4323 (open): device removed 75-85 s into the world on RTX 4080 SUPER / driver 621.24 (our card); on a 4090 also
  with LIFT=0, so the structure side. Candidate fix #4337 open. VIctory-NVIDIA also disables part of copy-back under
  HW RT for lighting flicker (9a427c14).
- Prior art: no console emulator maps a guest BVH to host RT; dakisback2 is the origin of the design; other forks
  crash or barely run.

## Options (estimates, Series X)

| Option | X ms/f | Cost | Risk |
|---|---|---|---|
| faithful HW RT (real triangles from the build's own copies, refuse programs whose loops don't all lift, build on request) | ~42-46 | 8-12 days, ~18k lines | high: #4323 unproven fix, ~0.75-1 GB more VRAM at 93 % used |
| mirror buffer (removes 2 of 3 dependent loads per walker step) | ~48-50 | 4-6 days, ~1k lines | medium-high; -25..-45 % walker time is a model estimate |

Decision (1 Dec): mirror buffer first, after the walker blow-up root cause; re-open HW RT when #4337 is merged, #4323
closed and X has >= 1 GB free card memory. Faithful design: `harness/lanes/hwrt.md`.
