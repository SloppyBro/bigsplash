# Frame budget: where the time goes

All numbers: user save, ray tracing on, frame generation off, from harness runs (`vg6_judge.py` JUDGE lines, the
5-s frame-time line, `VICTORY_PROFILE=1` per-pass card times). Run labels in brackets.

## Judge stages (per frame, overlapping; not additive)

| Stage | Meaning | Series X play-rt11 (p11sx1) |
|---|---|---|
| prep | submitting thread: translate commands + refresh card copies | 22.7 ms |
| gpu | submitting thread waiting for the card (NOT card busy time) | 9.3 |
| settle | waits so the CPU can see card writes | 9.1 |
| back | copy-back of card-written bytes | 4.0 |
| watch | write-watch queries | 5.8 |
| moves | card-side copies/placement | 5.6 |
| guards | protection-trap handling | 3.3 |
| fetch | read-backs | 1.7 |

Same run, system: GPU 126 W of ~320, PCIe up ~6.3 GB/s (peak 8.2), CPU ~7.5 of 28 threads busy with the busiest at
~80 %, VRAM 13.9 of 16 GB, private RAM ~39 GB.

## Card time (profiler, Series X, play-rt12 base, profxc1)

- Card busy **~42.7 ms/f** (per-pass sum 41.3 ms over ~101 title lists/f, 97 % coverage). Low power with high busy
  time means latency-bound shaders, not an idle card.
- Indirect dispatches 16.4 ms/f, plain dispatches 9.5 ms/f. Top passes: `6d7fe774` 3.34, `f22a76fc` (walker) 3.29.
- Walkers in normal play: median 9.7 ms/f of 38.2 busy (range 4.4-20.4); builder <= 0.9 ms/f.
- Card memory 13,978 / 14,963 MB: ours 11,290 (2,241 free inside our texture blocks), 2,687 not ours.
- Profiler overhead ~0.4 ms/f (in-run A/B); its CPU sampler crashed runs until the stack-walk fix (`local/xunwind`).

## CPU timeline (Series S, play-rt10 base, c10tl at a steady 36.6 ms/f)

Card 27.9 ms/f; submitting thread 31.0 ms/f: refreshes ~15, copies up 4.9, write-watch 3.1, title bytes under
in-flight writes 2.1, sending 1.4. Over 122 steady 5-s windows: ms/f ~= 17.7 + 0.78 x prep + 1.26 x card-wait. The
card idles 9-11 ms/f, 5-7 of it waiting on the submitting thread. Memory-class breakdown:
[../architecture/memory.md](../architecture/memory.md).

## Ceilings (what removing a component would give)

| Removed | Series S | Series X |
|---|---|---|
| all RT work (`BVH_BUILDER=0 BVH_MISS=1`) | 34.6-35.7 vs 42.9-43.6 ms/f; p99 74-82 vs 114-116 (hwoffa1/b1) | 40.8 vs 52.4 ms/f; p50 32.2 (sxoff1 vs xbxc1) |
| run-ahead stalls (console pacing) | | steady 44-46 vs 51 ms/f (xpc1-xpf1 vs xpa1/b1) |
| harness capture drains (async read-back) | | ~5 ms/f + a 40 ms stall every 8th frame (xcap1) |

With RT gone, Series X still sits at ~41 ms/f because prep is ~23 ms: the CPU memory path is the floor.

## Spikes (frames > 100 ms)

| Source | Size | Where |
|---|---|---|
| walker blow-ups | 50-915 ms/f for 10-60 s | some runs, after same-address structure replacements |
| boat-scene streaming burst (w+100-140) | submitting thread 100-450 ms/f, card 27-60 % busy | every run |
| sweep forced drain (fixed in play-rt12) | 0.06-6 s | every ~1.5 s with a large list cap |
| post-load builder faults | f22a 13-82 ms/f for ~55 frames | after world load |
| scene cut ray bursts | walkers 85-100 of 116 ms/f for a few frames | console-equal ray count x our per-ray cost |
