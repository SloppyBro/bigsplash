# Symptom scorecard (what the user sees; resolved as the work streams land)

Goal (user 11-29): full correctness, speed, everything working. Symptoms are tracked here, not chased one by one.
Streams: S = speed, C = correctness (memory/sync model, translator), M = video memory, U = upstream merges.

| Symptom | State | Stream / cause area | Evidence |
|---|---|---|---|
| Violet "miss" shading, purple notes (RT off) | RESOLVED | C: BVH builder + hit-counter fix | play-rt2/3 |
| Black rooms with RT | RESOLVED | C: hit allocator (PAIRED_FIRST) | 1,770 -> 3,703 hits |
| RT first-load freeze, user-save crash | RESOLVED | M: arena room (VICTORY_ARENAS_MB) | play-rt2+ |
| Cutscene DOF smudge | LIKELY RESOLVED | U: cgbase a0d4895d (depth-plane path) | 5/5 sharp vs 6/12 blurred |
| Orange glow on cell window glass | RESOLVED | U: static-sampler order (H2) | 2/2 |
| Clear-sky squares, boat clouds | RESOLVED | U: LDS race (H2) | 0 vs 5-8 per run |
| FG "adds no frames" | NOT A BUG | display off at night | 2.00 with display on |
| Random slow RT runs (~100 ms) | RESOLVED (play-rt4/5, PLACED_ORDER/FILLS) | S/C: CPU run-ahead (late wait stage 3) | LW2 / CARD_STEPS=0: no blow-up |
| Warm window light comes and goes | OPEN | C: overlap/coherence (warm 3/3 only with LW0; flips in <1 s) | rtperf notes |
| Dark blocky patch, left cell wall | OPEN | C: likely RT/GI cache | wall_crop |
| Grainy hair / glass dither | OPEN | C: temporal resolve (DLSS tags / coverage, VIctory-NVIDIA #2043 candidate) | hair_crop |
| Rainbow colour noise on a face (serving lady, cutscene) | OPEN | C: garbage/uninitialised input to skin shading? | user 11:26 during rtf3 (cg-rtfast 03e855cb = play-rt3 + #328), ext/shots/sheets/user_face_noise_1126.png |
| Indoor flicker: blotchy dark patches moving on clothes/faces, blocky white speckles (aquarium lid), over-lit cyan shirt (mission shed, play-rt5, 16:59) | OPEN | C: same RT/GI zero-data class | ext/shots/sheets/user_shed_1659*.png |
| Occasional long lags while playing | OPEN | S/C: likely RT fault bursts (single walker dispatches 72-725 ms) | user 11-29 |
| Series X profile: RT misses, no upscaler | OPEN | C | sx1 |
| "GIF colour" banding latch | NOT REPRODUCING | C: late copy-back | 0/51 latched |
| Black heads / dark faces (Lucia face almost black with blocky lit patches, play-rt5 user save 16:41 rtwbu) | OPEN | C: likely the same RT/GI zero-data class | dof notes, ext/shots/sheets/user_lucia_dark_1641.png |
| FG costs ~40 ms/frame (Reflex sleep) | OPEN | S | fgrs0 queued |
| Over video-memory budget | OPEN | M: texture loader refills (VIctory-NVIDIA #2022/#2038) | 13.7-14.9 of 15.0 GB |
| Output resolution (1080p on a 4K monitor, 2x integer scale, no stretching seen) | OPEN (sharpness) | U: higher internal res / 4K output with DLSS | user 11-29: monitor is 4K |
