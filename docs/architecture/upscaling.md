# Upscaling, frame generation, output resolution

## FSR -> DLSS

- The title calls AMD FidelityFX (`amd_fidelityfx_loader_xbox.dll`); `victory-hle/src/modules/dlss.rs` intercepts
  `DispatchUpscale` and runs DLSS through Streamline (`ext/sdk/streamline-v2.14.16`, `victory-gpu/src/streamline.rs`).
- `DispatchUpscale` carries 7 resources: colour, depth, motion vectors, exposure, reactive mask, transparency &
  composition mask, output. The title passes **null** reactive and T&C masks and uses auto-exposure; render size is
  constant per dispatch (no dynamic resolution observed). DLSS therefore gets everything the title gives.
- Mode: `VICTORY_DLSS=quality|balanced|performance|ultraperformance`; if the title's render size doesn't fit the mode,
  a finer mode runs (`fitting()`). Pre-exposure handed to DLSS is 1.0; we never write the title's exposure buffers.
- Jitter/motion: title jitter with sign switches (`VICTORY_DLSS_JITTER`), motion scale divided by render size.

## Frame generation (DLSS-G)

- `VICTORY_FRAMEGEN=1`. Counts only with the display on and the window in front; otherwise the log shows
  `display="off" in_front=false` and shown/rendered = 1.00 (not a bug).
- Cost: was +30-40 ms per rendered frame; root causes were a VRAM hold-back of ~1/5 of the budget and Reflex sleep.
  Fixed in play-rt6 (estimate-only reserve, Reflex off, HUD plane tagged): +4-7 ms, shown/rendered 2.00.
- UI: HUD-less colour (`hudless_wanted`) and a UI plane texture (`ui_plane`) tagged for FG.
- Open: one S menu run with frame generation on play-rt12 was 5-8 ms/f slower in steady stretches (not engaged,
  n=1). Upstream VIctory-NVIDIA #3690 (depth/motion copied at upscaling, minimap grain) and #3918 (gray flicker in
  cutscenes on 16 GB) are unported.
- Research (`xresearch/fg_emulator_pacing`): one Streamline frame per guest flip, dedicated present thread, Reflex
  sleep called with mode off; +4-7 ms over no-FG is near optimal, which is where we are.

## Output resolution and profiles (`local/res`, in play-rt11+)

| Switch | Effect |
|---|---|
| `VICTORY_OUTPUT=WxH` | output size; S auto-sizes heaps to X sizes when larger than 1080p (render-target heap 2199 MB, scene pool 710 MB) |
| `VICTORY_RENDER_SCALE` | render size as a fraction of output (use 0.33334, not 0.3333: truncation gave 1279x719) |
| `--console series-x` (`VG6_PLAY_CONSOLE`) | Series X profile |

Measured (user/menu save, ray tracing on): S 1440p->4K 119 ms/f (16.5 GB of a 15 GB budget, spills); S 1080p->4K
86 ms/f (over budget); S 720p->4K 57.8 ms/f; X 960p->1440p 46-52 ms/f, fits (13.9-14.7 GB); X ->4K 81 ms/f, 1652
over-budget warnings, broken textures. 4K output is parked (user: may not need it).
