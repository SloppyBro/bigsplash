# How the port works

## The big picture

```
 game code (x86-64, Xbox build)  ──runs natively on──>  PC CPU
        │ system calls (memory, files, input, display, FSR...)
        ▼
 HLE modules (victory-hle)  ── emulate the Xbox OS and libraries
        │ GPU command buffers (PM4) + memory the GPU reads/writes
        ▼
 GPU layer (victory-gpu)  ── turns console command lists into D3D12 command lists
        │ console shaders (RDNA2 machine code)
        ▼
 shader translator (victory-shader)  ── RDNA2 -> DXIL, compiled by the NVIDIA driver
        ▼
 D3D12 on the RTX 4080 SUPER  ──>  DLSS / frame generation (Streamline)  ──>  screen
```

The code lives in `ext/victory-gta6` (our fork). Crates: `victory-loader` (loads and patches the game's executable),
`victory-pe` (executable format), `victory-hle` (OS emulation), `victory-gpu` (command processing, memory, D3D12),
`victory-shader` (translation), `victory-pipeline`, `victory-formats`, `victory-core`, `victory-game`, and the app
`apps/victory`.

## Structural constraints

1. **Unified memory on a discrete GPU.** Console CPU/GPU share memory; we keep card copies of title memory, track CPU
   writes, refresh before use, land GPU writes back on CPU reads. Largest cost; source of the stale/zero-data bug
   class. [memory.md](memory.md)
2. **RDNA2 -> DXIL.** No raw pointers (by-address loads go through a page directory), 32 KB LDS cap vs 64 KB, wave64
   on 32-wide hardware, different float defaults. [shaders.md](shaders.md)
3. **Title-side ray tracing.** The title builds and walks its own BVHs in compute; we translate builder and walkers,
   emulate only the intersect instruction; no DXR. [ray-tracing.md](ray-tracing.md)

## A frame, step by step

1. The game's CPU code builds GPU command buffers in its own memory and submits them (`ExecuteCommandLists`-style
   calls handled by `d3d12x`).
2. Our submitting thread walks those commands, translates state and draws into D3D12 command lists, and before each
   list runs, refreshes the card's copies of whatever game memory the list reads ("prep"). This is CPU work on the
   critical path: about 22-24 ms of every frame.
3. The lists go to the GPU ("flights"). While they run, the game continues with the next frame.
4. When the game reads memory the GPU wrote, or waits on a fence, we make sure the GPU work has finished and copy the
   results back ("settle", "landing").
5. The game presents. With console frame pacing (play-rt12), the present waits for the GPU to have shown the frame,
   as the console's flip does. DLSS upscales and, if on, frame generation inserts frames.

## Where the time goes (summary)

On the Series X profile with ray tracing, a frame of ~50 ms breaks down roughly as: ~23 ms CPU prep (of which ~21 ms
is memory emulation), with the GPU busy ~38-43 ms (of which the walkers are ~10 ms, more in spikes). The two overlap
only partly. Full numbers: [../performance/frame-budget.md](../performance/frame-budget.md).

## Console profiles and resolution

The game picks Series S or Series X behaviour from what the system reports. We can run either. Series S renders
1280x720; Series X renders about 1706x960 (DLSS Quality to 1440p output). Series X uses bigger memory reservations
(24 GiB heaps instead of 16), which mattered for ray tracing. See [upscaling.md](upscaling.md) and
[../efforts/series-x.md](../efforts/series-x.md).
