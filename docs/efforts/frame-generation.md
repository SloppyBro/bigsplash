# Effort: frame generation (DLSS-G)

| Step | Finding | Change |
|---|---|---|
| 28-29 Nov: FG cost 30-40 ms per rendered frame | VRAM hold-back of ~1/5 of the budget + Reflex sleep pacing | estimate-only reserve, Reflex off, HUD plane tagged (`local/cg-fgpace5`, play-rt6): +4-7 ms |
| "FG adds no frames" at night | display off / window not in front: shown/rendered 1.00 | not a bug; harness FG runs need the screen on |
| play-rt10 menu, FG on | 50.7 ms/f rendered, shown/rendered 2.00 | |
| play-rt11 Series X, FG on (sxfg1) | 49.5 ms/f rendered, 2.00 shown (~40 fps shown); feels like 20 fps (latency, hitches visible) | |
| play-rt12 S menu, FG on (r12m1) | 55.1 vs 45.5 ms/f (play-rt11), steady stretch +5-8 ms; FG not engaged | open, n=1 |

Research (`xresearch/fg_emulator_pacing`): one Streamline frame per guest flip, a present thread with a 1-deep
mailbox, Reflex sleep called with mode off; +4-7 ms over no-FG is near optimal. FG helps once the rendered rate is
near 40 fps; at 20 fps it only smooths motion.

Unported upstream: VIctory-NVIDIA #3918 (textures keep FG's VRAM room: no grey flicker in cutscenes on 16 GB), #3690
(depth/motion copied at upscaling: grain with the minimap).
