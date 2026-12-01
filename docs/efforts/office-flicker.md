# Effort: office / indoor light flicker (open)

Symptom: in the office (and other interiors) the wall light climbs over 10-30 frames, then drops back in one frame,
repeatedly; bright halo around hair in the lit frames. About 59 of 139 user-save runs since play-rt5 (~40 %).

## Narrowing (chronological)

| Step | Finding |
|---|---|
| "every 8 frames" | artefact: harness saves a picture every 8th frame; per-frame luma (`rtc_popluma.py`) shows a ramp-and-reset |
| by-address memory model | counter `VICTORY_RTC_FLICK`: empty reads, fault-cap pages, re-sends, merges don't follow the flips |
| early depth | rfe1 (off) flickers, ssfg1 (on) flickers: neither cause nor cure |
| FMAC/MAC src2 modifiers (VIctory-NVIDIA 1799baa6) | none of 488k instructions use them; 0 of 25,687 programs change |
| exposure | title's exposure pair (E, 1/E) consistent, E x 1/E = 1 every frame; DLSS pre-exposure 1.0; we don't touch it |
| which pass gains energy | `VICTORY_GI_WATCH` per-writer readout: TemporalResolve 34fb51b8 multiplies by 1.04-1.5 per frame, spatial filters 63381c32/ff6fdf23 neutral |
| TemporalResolve input | follows FinalGather 2dc364df's output: ~5-7 in flicker runs vs ~0.35 clean |
| FinalGather translation | capsule: card 5.12 vs interpreter 0.82; then found the interpreter's float-mode bug (IEEE off, FLOAT_MODE 0xc0); on true inputs card and interpreter match (X 1.0549 vs 1.0555) |
| source of the energy | radiance cache equal in clean/flicker runs (~0.33), FinalGather 3x higher: the gain comes from the probe trace, walker `f22a76fc` and its hit shading |

## Current reading

The same walker family as the RT blow-ups ([rt-stutter.md](rt-stutter.md)); one root cause may explain both. Walker
cap hits in the office: 12-22k waves at w+20-98 (rls1/rlt1). Walker replay can't judge yet: replay doesn't bind the
walker's by-address memory. Branches `local/rtc11`, `local/rtc12`, `local/rtc13`; notes `harness/lanes/rtc.md`.

Separate case: a near-black cafe wall, once (ssfg1, Series S, frame generation off in that run's cafe); lit in other
runs. Not the same mechanism (seen with RT working).
