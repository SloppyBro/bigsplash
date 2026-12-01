# Xbox Series platform notes (public sources and our own observations)

What the port's design leans on, limited to what is published (AMD's RDNA2 ISA reference, Mesa's radv and addrlib,
Microsoft's public Xbox Series X/S specifications and its Hot Chips 32 talk, the public DirectX specifications) or what
we measured ourselves in the title. Nothing here comes from non-public SDK material.

## 1. Hardware
- Series X: 52 RDNA2 compute units at 1.825 GHz, 8 Zen 2 cores at 3.8 GHz (3.6 with SMT), 16 GB GDDR6: 10 GB at
  560 GB/s and 6 GB at 336 GB/s; 13.5 GB of it is available to games. Series S: 20 CUs at 1.565 GHz, 10 GB (8 GB at
  224 GB/s, 2 GB at 56 GB/s), about 8 GB for games. (Microsoft specifications, Hot Chips 32)
- One physical memory shared by CPU and GPU. A CPU pointer and a GPU address can be the same number: the title
  writes buffers, descriptors and command data in place and the GPU reads them without a copy. On a PC with a
  discrete card every such write has to be found and copied, which is the port's main CPU cost.
- RDNA2 GPU caches use 128-byte lines. (AMD RDNA whitepaper)
- Ray-tracing peak rates on Series X: 380 G box tests/s and 95 G triangle tests/s (Hot Chips 32). Scaled by CU count
  and clock, Series S has about a third of that (derived).

## 2. Ray tracing at the ISA level
- `image_bvh_intersect_ray` / `image_bvh64_intersect_ray`: inputs are the node pointer, the ray extent, origin,
  direction and inverse direction (an A16 form halves direction and inverse direction). The resource descriptor
  carries the BVH base address, a box-growing ULP count, a box-sort enable, the node count (bounds check), the
  triangle return mode and the big-page bit. (AMD RDNA2 ISA reference)
- A box node tests its four child boxes in one operation and returns up to four child pointers, closest first when
  sorting is on, misses as all ones. A triangle node tests one triangle and returns t numerator, t denominator and
  two barycentric numerators; the caller decides hit or miss. (AMD RDNA2 ISA reference)
- Node pointers: the low 3 bits are the node type (0-3 triangle, 4 FP16 box, 5 FP32 box, 6 instance, 7 AABB), the
  rest an offset in 64-byte units. Box node sizes: FP16 64 B, FP32 128 B. (Mesa radv)
- Observed in the title: ray queries are not API calls. The traversal loop is compiled into the title's own compute
  shaders, which read console-format BVH memory directly and issue the intersect instruction. A translator must
  therefore emulate the node format and the instruction exactly, not map them to PC DXR. Wave size is 32 in these
  shaders; running them as wave64 changes per-lane stack behaviour.

## 3. Texture memory layout
- RDNA2 surfaces are tiled with AMD's gfx10 swizzle modes (linear, 256 B, 4 KB, 64 KB and variable blocks, each in
  Z/S/D/R flavours, plus the `_X` / `_T` modes that XOR pipe and bank bits into the address). The numbering follows
  addrlib's `AddrSwizzleMode`. `_X` addresses depend on the GPU's pipe and bank configuration, so a layout is not
  portable between differently configured chips. (Mesa addrlib, MIT)
- Mesa's addrlib (`Gfx10Lib`, `Addr2ComputeSurfaceAddrFromCoord`) is the reference for turning texel coordinates
  into addresses; the port's tile-out follows it and is checked against texels the title itself writes.
- Compressed surfaces keep their metadata in separate planes: DCC for colour, HTILE for depth. A raw read of a
  compressed surface sees compressed bytes until it is decompressed. (Mesa radv)

## 4. Storage and streaming
- Xbox Velocity Architecture: NVMe at 2.4 GB/s raw, about 4.8 GB/s with hardware decompression (zlib and BCPack);
  DirectStorage queues requests and signals fences on completion. (Microsoft public material)
- Sampler feedback (DirectX 12 Ultimate) lets a title record which mips were sampled, for streaming. (DirectX spec)
- Observed in the title: it streams by mapping 64 KiB physical pages into reserved address ranges (thousands of
  single-page map calls per second during the opening cutscenes) and by remapping GPU page ranges from its queues.
  Those calls, not texture decoding, dominate the boat-scene load hitch on the PC.

## 5. Frame pacing
- Observed in the title: it sets a two-vblank frame interval (33.3 ms at 60 Hz) and blocks on a per-frame origin
  event. The port paces that event by flips, so presented frames follow the console cadence instead of a wall clock.
