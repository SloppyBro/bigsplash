# Effort: resolution switch and 4K output

| Setting (RT on) | ms/f | VRAM | Verdict |
|---|---|---|---|
| S 720p -> 1080p (default) | 36-43 | ~14 GB | play |
| S 720p -> 4K, DLSS Ultra Performance | 57.8 | fits | renders 1279x719 with RENDER_SCALE=0.3333 (use 0.33334) |
| S 1080p -> 4K, DLSS Performance | 86.1 | 15.5 GB, over | spills to system RAM |
| S 1440p -> 4K, DLSS Quality | 119.2 | 16.5 GB, over | spills |
| X 960p -> 1440p, DLSS Quality | 46-52 | 13.9-14.7 GB | play (`PLAY_GTA6_SX.cmd`) |
| X -> 4K, DLSS Performance | 81.4 | 1,652 over-budget warnings | broken textures; not viable |

Code: `local/res` (cfdddb9f, rebased as `local/res10` 8ebbe3d7, in play-rt11+). S auto-sizes its heaps to X sizes
when the output exceeds 1080p (render-target heap 2,199 MB, scene pool 710 MB); UI pool sized for 16:9 UI in the
output (VIctory-NVIDIA start-crash fix). The smear rectangle first seen at 4K was pre-existing and is fixed by early
depth. 4K memory fit (foxhound's placement ideas) is parked: the user may not need 4K.
