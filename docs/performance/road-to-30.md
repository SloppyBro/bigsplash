# What blocks a stable 30 fps (Series X profile, proper pacing)

Target: 33.3 ms per rendered frame with console pacing (one flip per frame, period 3), p99 close to 33 ms, no frames
over 100 ms. Today on Series X (play-rt11x/12, user save): ~52 ms/f, p50 40-46, p99 149-163, 58-145 frames over 100 ms.

## Two independent floors

1. **GPU.** With ray tracing the card is busy ~42.7 ms/f on Series X (profiler, profxc1). Even with zero CPU cost the
   frame can't go below that. Walkers are ~9.7 ms/f median; the rest is the game's own passes as translated
   (indirect dispatches 16.4 ms/f). The card draws only ~126 W: shaders are latency-bound (dependent memory loads),
   not ALU-bound.
2. **CPU.** The submitting thread needs ~23 ms/f of prep, ~21 of it memory emulation. With RT removed the X frame is
   still 40.8 ms/f: CPU prep plus serialisation with the card.

Both must come down. Series S is closer: p50 33.4-35.0 ms on play-rt12, but p99 74-215.

## Levers, ranked by expected gain

| Lever | Attacks | Expected gain | State |
|---|---|---|---|
| Map game buffers in place for the GPU (D3D12 heap from address / placed buffers) | prep: buffer refresh + card copies | up to ~10 ms/f CPU | not started |
| Keep GPU-written data on the card, land only on real reads (fault on first touch) | settle, merge, read-backs | 5-8 ms/f | designed (`lanes/xmem.md`); VIctory-NVIDIA's class-based version was reverted |
| Write tracking only where the card holds copies; batched protection changes outside the lock | watch/guards, boat contention | 3-6 ms/f + boat stalls | designed |
| Walker per-step cost: one buffer mirroring game memory (rebase instead of page-directory lookup) | walker card time | ~25-45 % of walker time, ~3-5 ms/f | estimated, not built (4-6 days) |
| Hardware RT (faithful: real triangles, no forced misses, build on request) | walker + builder | X ~42-46 ms/f total | parked: device removal on our card upstream (#4323), ~1 GB VRAM short |
| Fix the walker blow-up defect | spikes 50-900 ms | most frames > 100 ms in affected runs | cause narrowed, not found |
| Boat-load streaming burst | spikes 100-450 ms/f | that window | fill wait fixed (not shipped), lock contention designed |
| Descriptor pool (CBV runs) | stalls when the pool is full | worst frame 5.1 -> 0.8 s on X | built, not shipped |

## What stable pacing needs beyond speed

- The flip must be the only throttle: the list cap is now derived from the period and lists per frame, and the
  sweep no longer drains under console pacing (play-rt12).
- No synchronous drains in the frame: remaining drains are real game reads of GPU-written memory (the memory model
  item above).
- Frames over 100 ms come from the walker blow-ups, the boat burst, and post-load builder faults. Each needs its
  root fix; pacing does not hide them.

## Honest estimate

The CPU levers (first three rows) plausibly take 10-15 ms/f off prep. That makes the CPU no longer the floor, but
Series X stays GPU-bound around 38-43 ms/f with ray tracing until walker cost drops (mirror buffer, or hardware RT
once viable) and the translated passes get cheaper. Series S is the realistic first stable-30 target.
