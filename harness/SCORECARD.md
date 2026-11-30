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
| Rainbow colour noise on a face (serving lady / counselor, cutscene) | OPEN: PRE-EXISTING (play-rt6 3/6 user-save runs, by eye); a walker rebind (VICTORY_TEX_REBIND) prevents it 0/12 | C: garbage/uninitialised input to skin shading? | user 11:26 during rtf3 (cg-rtfast 03e855cb = play-rt3 + #328), ext/shots/sheets/user_face_noise_1126.png |
| Indoor flicker: blotchy dark patches moving on clothes/faces, blocky white speckles (aquarium lid), over-lit cyan shirt (mission shed, play-rt5, 16:59) | OPEN | C: same RT/GI zero-data class | ext/shots/sheets/user_shed_1659*.png |
| Occasional long lags while playing | OPEN | S/C: likely RT fault bursts (single walker dispatches 72-725 ms) | user 11-29 |
| Series X profile: RT misses; no upscaler | PARTLY (upscaler works on local/res; RT misses + 17.5 GB VRAM open) | C/M | sx1, sxA1 |
| "GIF colour" banding latch | NOT REPRODUCING | C: late copy-back | 0/51 latched |
| Face colour garbage on play-rt9 (magenta counselor p9us1, green waitress p9usb ~13:02, rainbow p9usb1): NEW vs play-rt8, bisect running | OPEN (regression) | C | lanes/play.md |
| Black heads / dark faces (Lucia face almost black with blocky lit patches, play-rt5 user save 16:41 rtwbu) | OPEN | C: likely the same RT/GI zero-data class | dof notes, ext/shots/sheets/user_lucia_dark_1641.png |
| FG costs ~40 ms/frame | RESOLVED (play-rt6: +4-7 ms; VRAM hold-back + Reflex off) | S | lanes/dlss.md |
| Over video-memory budget | OPEN | M: texture loader refills (VIctory-NVIDIA #2022/#2038) | 13.7-14.9 of 15.0 GB |
| Output resolution (1080p on a 4K monitor, 2x integer scale, no stretching seen) | OPEN (sharpness) | U: higher internal res / 4K output with DLSS | user 11-29: monitor is 4K |

| Boat cutscene (user save, 18:12-20:24): Jason's facial hair (beard) disappears (rtcu1 f6344 vs console 19:54), the yellow-cap guy's shirt differs; overall ours more saturated/contrasty | OPEN | C (skin/cloth shading or tonemap) | user 11-29, ext/shots/sheets/cmp_part2_rtcu1.jpg |
| Quick cuts 17:42-18:12 (user save): textures not loaded in time at cuts: smeared blurry frames (rtcu1 f3632-3648), untextured/low-LOD people (bridge jumper f3664, volleyball f3680-3696), white frames f3744-3760 | OPEN | M/S (streaming on camera cuts) | user 11-29, scratchpad cuts_1-3.jpg |
| Overbright frames (whole picture too bright) | RESOLVED main cause 11-30 (RT heap above 2^37 -> no RT structures; play-rt8 XMEM_RT_LOW); office flicker remains = warm-light item. Was: play-rt7 2/10, base ~1/14; happens in a low-GPU state (judge gpu <=5.5 ms in 7 of 9); maybe more with the rebind (7/25 vs 2/20, unproven) | C | lanes/play.md |
## Reference sequence for the user save (user 11-29 20:30)
Console video GTAVI-Prologue.mp4 15:54-20:36 (stills: ext/shots/refvid/save1129/, v_<sec>.png every 6 s, k_<sec>.png full-res key moments; never in git):
15:54-16:36 police station + office interiors (dark), 16:42-17:36 counselor close-ups (dark faces: our Lucia dark-face case),
17:37 cut outside: Chapter I, dog driving, beach, title card, 18:12-20:24 boat in bright water (water, skin, hair, sky),
~20:30 control returns with HUD (first gameplay frame). Demanding and the user's own progress point: use it as the scene set for user-save A/Bs (runs must reach past 20:30, i.e. longer VG6_STOP_AT).
