# Settled decisions (reopen only with new evidence)

| Decision | Why | Date |
|---|---|---|
| Base = CGBJ fork, not VIctory-NVIDIA | rebasing on VIctory-NVIDIA v2026.11.29.01 was neither faster nor more correct; port pieces instead | 29 Nov |
| Don't raise the walker fault cap for every page | stale CPU copies overwrite card-written memory: broken picture | 29 Nov |
| FG "1.00 shown/rendered" at night is the display being off | confirmed 2.00 with display on | 29 Nov |
| User-save spikes are not shader compile waits | 0.0 ms pipeline waits | 29 Nov |
| `MAP_ASYNC` parked; `MAP_FAST=2` in play | no gain over MAP_FAST; hung once | 30 Nov |
| Walker cache parked | ~1 ms, within noise | 30 Nov |
| Golden-frame re-record cancelled | replays don't run the memory path, where the bugs are | 30 Nov |
| 4K output and its memory fit parked | user may not need 4K; S/X 4K spill past 15 GB | 1 Dec |
| Hardware RT parked | ceiling -8/-11.6 ms/f; port needs band-aids; device removal on our card upstream | 1 Dec |
| Vulkan not now | an enabler, not a fix; D3D12 covers in-place memory and the mirror buffer | 30 Nov |
| Kelvaroq / mandy memory models: study later, not copy | after the plan's speed items | 29-30 Nov |
| Console frame pacing is the default | steady 44-46 vs 51 ms/f, no stalls mid-frame | 1 Dec |
| Fixes follow console semantics; approximations are labelled; "not viable" is a valid verdict | user rule | 30 Nov |
| Survey prior art (approach, shortcomings, adoption) before any sizeable design | user rule | 30 Nov |
| Target: Series X stable 30 fps; Series S is the first realistic one | user goal; GPU floor on X | 1 Dec |
| One effort at a time, no parallel workers (from 1 Dec 09:30) | user | 1 Dec |
