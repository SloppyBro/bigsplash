# look (visual QA). CGBASE (CGBJ) defects, ranked (cg1 ambient 0.8, cg2 no ambient; ext/intro_ref/cg12_cmp.png):
C1. PURPLE TINT: the paper notes on the bunk wall are saturated violet and look self-lit in shadow (console: cream paper); same in cg1 and cg2. Next: ONE_FRAME shot of the window view + shot_trace on the notes once port's shot tools are on cgbase (Phase 3). Candidates: PLAN A1/A2 (normalized-format extremes, R9G9B9E5).
C2. Dark room without ambient: g_window 10.5 (cg2) vs 3.6 with ambient 0.8 (cg1), old base 15.8. The left wall and the bunk are darker than the console; the ambient fill hides missing GI.
C3. Hair: lumpy, raised hair mass in cg1 (f2403), a proper ponytail in cg2. Intermittent; the user: "not that bad".
BASELINE (Phase 0.4): cgaa1 (cgbase 2822e34, Series S, no ambient, keys v6); K16/K32/K48/mask/M rebuilt from cgaa1+cgaa2 (old: ref/vg6_prologue_fx/). A/A: cgaa1 vs cgaa2 SAME, steady 44.6/44.9 (0.7%), g_window 9.3/9.8. cg31 (Series X) steady 117.3 (2.6x), g_window 10.2, drops 347 vs 244. q2s1 (old base, Series S) COLD. C1 lead (port, one capture): the notes read an RT resolve/ScreenProbes output nobody writes without a BVH (RT_RESOLVE+ACTIVATE_RAYS on: the note goes near black); recp --pixel trace pending.
BASELINE now cgbb1 (cgbase 074b126, Series S, default keys v6 with the w230 turn working; templates + M from cgbb1/cgbb2, cgaa set kept in ref/vg6_prologue_cgaa/). cgbb A/A: SAME, steady 46.2/44.7, g_window 9.3/9.2, g_cell 8.3/8.5. In the cell view Lucia is lit: no silhouette, no stripes. Judge: BUILDING label (build beside the run >= 20% of the speed window: no speed verdict).
Gone on cgbase: Lucia's tile stripes (window stripes 0.10-0.13, cell not yet seen), bottom-edge blocks (0.06 vs 0.77), the intro light streaks mostly (0.56 vs 2.04). Speed: steady 45.7 ms (cg2), 52.3 (cg1), old base 139.9.

# look (visual QA), M2 prison prologue, from the user's session ext/playrec/20261126_0111 (66 frames, 1 per 60 frames, frames 600-3780; cell to the outdoor flashback). Side-by-sides: test_out/scene_play0111/index.html (`scene_score.py <frames> video:380-940@2 --hints ext/intro_ref/play0111_hints.txt`; the player's camera differs, so struct is low and the luma/colour numbers are rough). Earlier evidence: test_out/scene_prologue_t71, intro_drops-phi1.
1. Tile-shaped wrong regions in the lighting buffer (TOP). Lucia is a black silhouette with orange 8/16-px stripes (f1680, f3120, close-up f3300/f3360, every scripted run). Hard-edged black or stale screen-space blocks: flashback f3420/f3540, outdoor f3720, the bottom edge of every window shot. Already in 0x25455e1b920 before 348e1e8c, so from the deferred-lighting draws (861bd1a4 x59, 1d2c9707, 5661fc67) or earlier; shot1's pictures mix framings. Lead (dataflow, shader names): skin subsurface scattering, PS_SSSResolve e070816c / CS_IndirectApplyDiffusionInScattering 731a3917, per tile, characters only (names: harness/atlas_names.json). Owner: dataflow + lab, waiting on port's one-frame shots shotc/shotp.
2. FACES / MIMICS. Lucia's eyes glow as white almonds in close-ups (f3300/f3360; also intro drops-phi1 f1497), and her face stays dark where the console's sunbeam lights it (office 683-693 s). NPC faces render well (Yolanda f1800, common room f2640), so faces are not missing in general. Facial animation can't be judged at 1 still per 60 frames. Upstream candidate fxceless #927 (16-bit buffer accesses lose bits: frozen faces and mouths; in PR #1052). Owner: port (test #927) + vshader (eye shader).
3. BLACK TEXTURES/SURFACES. The money-transfer store's walls are black (f3480/f3540; console warm orange at 760 s), the outdoor flashback has black slabs and blocky black ground (f3720/f3780 vs 808 s), black panels in f3420. Partly #1 (tile-shaped); the rest looks like textures read as black (#1080 class). Owner: texdesign + port.
3b. GLASS OVER PICTURES (clock, posters): a GLASS layer problem, not a wrong binding. In f3180 the "SHOOT" poster IS drawn underneath (text and arrow visible) but washed to white-beige, with dark grime blotches on top. The clock (f3240 1080,135,130,130) and the poster on the left wall (f3240 0,60,190,390) show a sky/clouds image. The picture behind Lucia shows sky and bokeh that change between f3300 and f3360; the console shows it dark. Reading: the glass's reflection takes an outdoor/sky probe (or is far too strong) and its grime is too dark. Target: reflection probe selection/blend and the glass shader, not texture binding (ext/intro_ref/glass_test.png). The photo frame on the desk (f3300) is fine. Corridor sign f2340 (1560,345,105,450): flat yellow, no text (tiny mip or stand-in, #1210?); corridor colours lean green/yellow.
4. Fog/haze too dense and bright indoors: common room f2580 (dL +23, highlights +40) and f2640 (+17), office f3240 (+21, a veil over the whole room). Probably the same family as the grey veil after the skip (t71 f1271, shot1 f1407). Owner: light; shotp decides which pass.
5. Missing foliage outdoors: the bushes and tree beside the path are gone (f3720 vs 808 s). Owner: drops (about 320 dropped draws per frame).
6. Exposure lag after bright cuts: flashback entry blown out (f3420, highlights +56); the intro stays white for about 40 s in drops-phi1. Owner: light (eye adaptation at low fps).
7. Reflection noise: black/white speckles on the store floor (f3480) and car glass (intro). Owner: vrt.
8. Lit rooms are close to the console: cell f1920 dL -2, corridor f2220/f2340 dL -4/-1. The A1 darkness shows in the sunlit window shot (t71 dL -6.5, a* -10), less in the session.
Info: no subtitles (save setting). Speed in the session: mean 4.0 fps over the 5-s windows, dips to 0.3-0.5 on scene loads.
RT A/B (rtoff1 vs rton1, same exe 91404a8, test_out/rt_ab/): builder ON changes the window scene by under 1 L* (g_window 15.7 vs 15.4); dark room, Lucia's stripes and bottom-edge blocks are unchanged; 17x slower (2598 vs 152 ms/f). The sky-in-glass question is untested: no reflective glass in that view.
HARNESS FIXES (REVIEW_CODE2; each atomic, tested on a scratch copy; .old.<time> copies kept):
- #1/#10/#19 vg6_run.sh: watchers start only once the game started ($T1F.pid) and kill THIS run's process tree by pid (a foreign ping/victory.exe survived the test); NOBUILD markers taken at game start; watcher pythons killed at the end.
- #2 vg6_run.sh moves a non-empty VICTORY_CAPSULE/VICTORY_SHOT folder aside (<dir>.prev.<t>); vg6_try N>1 gives each run <dir>_r<i>; deliverable_check requires closed/done newer than the run start.
- #3/#21 deliverable_check capsule: fails on a "read-backs skipped" label and on after < declared dispatches (cap3h: 25578 skipped -> MISSING); :one needs EVERY shot from one frame.
- #16 also: vg6_run marks the exe warm only if the warm-up reached the world (or ran to its cap). #22 shot_trigger skips frames saved while a shot was taken.
- #5/#16 vg6_try --job: EXIT trap always releases the caller, defaults for KEYS/SECS/SAVE, N must be 1-5, try file truncated per job, a run refused (rc 2/3) stops the loop (rc 3), RUNQ_INSIDE lines parsed and pinned; duplicate queued label refused.
- #5/#14/#25 runq.sh: bad job files -> .runq/bad + history line; a second daemon refuses; jobs claimed via .runq/running, lost ones reported; job names carry the year. (New daemon code applies when the daemon restarts.)
- #6/#7/#8/#9 lib_live.sh (pid + start-time sidecars, old readers still work); buildlock.sh (signal cancels a waiter, preemption kills only the build and the holder reruns it, 2-digit prio); gamelock.sh (one cleanup, slot double-take fixed, exclusive = all slots, unreadable RAM counter waits); stallwatch.sh (hold rule, stale markers, daemon.pid, builds count as progress).
- #11 anchor_watch.py: no-world rule only with VICTORY_CAPTURE_WORLD; VG6_STALL_FIRST (300 s) before the first frame; \bframe= and sentinel frame numbers ignored; --replay takes the run's own switches from the log header. anchor_calib.py (new): over 221 judged logs the new file aborts the same OK/QOK/DIFF runs as the old (only rton1 at 1800 s, a deliberately slow run; labexec1/labthrnw1 only under a wrong 290 s length); it stops judging 3 capture/quick runs the live watcher never judged anyway.
- #12 preflight.sh: unknown exe commit or wrong build kind refused; inherited VICTORY_*/VG6_* switches seen; "safe" combines && / ||; malformed rule lines warned. Rules: VICTORY_BVH_BUILDER=[^0 ] (rehydrate too); opt-in thread-limit refs (lab-rt) need VICTORY_THREAD_LIMIT=1 (tested both ways). #15: runq/gamelock/buildlock/stallwatch/preflight now braced (lap.sh is laptop's). deliverable_check: run label optional, help only on a usage error.
- EXE CACHE: vg6_build.sh keeps every built run exe in ext/exe_cache/<sha>-<kind>/ (exe, commit, warm marker; 8 newest kept) and copies a cached one in instead of building; vg6_run.sh copies a later warm marker into the entry; seeded with f18b6cd-diag. runq.sh: among the first priority's jobs, one for the current exe's commit (or `-`) runs first, unless the first job waited 30 min (needs a daemon restart).
- CRAWL (t12b1, shotc1 ~7 s/frame): not a cold exe. t12b's build was real (before the exe cache existed), offline warm-up "0 translated, 2691 cached", 0 pipelines being made all run; prep was texture refresh "waiting for title memory to hold still" 2.2-11 s a frame with an idle card and 13-100 MB/s disk reads that never settled (q21, same commit: that wait is 0 by world+90). Judge now says REMAP (loading never settled) or COLD (>= 500 pipelines being made near the world) with NO VERDICT on the SCORE line; warm markers name the exe sha256 + shader cache dir (vg6_build/vg6_run; old markers upgraded). Also found: res "builds" column counts 5 stale LIGHTBUILD_* files, so builds= in history is ~ run length always.
- VARIABILITY (t12c1 NOANCHOR, same commit as q21): not cold (exe cache copy of identical bytes, 0 pipelines made). The skip's loading screen lasted world+15..+138 s (remap waits 1-5 s a frame) vs ~50 s in q21, so the window scene started at world+142 (q21: +55; t71 +28, cw1 +92, rtoff1 +157); the fixed key-script camera turn at world+175 then came before the hint box -> no anchor. Judge now reports "steady" = window-view ms/frame from scene start+30 s (to +90 s, or to the turn), anchor-independent (scorecard axis steady). A/A pair t12d/t12e queued with the no-skip intro keys (no skip-loading variance, no turn).
- SHOTC 09:12 trigger 'never': the trigger ran (log created) but the cell was never reached: shotc1's skip-loading screen lasted to ~world+180, so the world+175 camera turn fired during loading and the view stayed at the window to f2144. New ref/vg6_keys_cell.txt (no skip, turn w200); shot_trigger prints a heartbeat a minute; shotc/shota requeued with it (p1).
- KEYS v6: default ref/vg6_keys.txt is no-skip (turn w230), vg6_secs 360; v5 kept as vg6_keys_v5skip.txt.
- rec_diff.py (T4 per-pass diff of two replays of one recorded frame) + rec_aa.sh (replay A/A noise; queued on recp p2).
- rec_contracts.py: C1 (NaN/Inf read later), C4 (G-buffer holes under depth), C9 (blown/crushed + exposure finite) as functions for replay_gate; rec_diff --aa/--mask A/A noise mask. Synthetic-tested; real calibration waits for rec-aa (recp).
- GFCELL: cgbase's VICTORY_KEYS drops w-timed, +hold and pad-stick entries (only <s>:<key> letters/Enter/arrows), so no cgbase run has turned the camera; port asked to port ea256ed (w-timing) + d36cb14 (pad sticks). ref/vg6_prologue/M.png (cgaa1) is an unmoved view until then.
- PURPLE NOTES, pixel traces on recp (Series X, internal 2560x1440, out 3840x2160; port's replay b072b15), 3 note pixels + 1 control, 14:40:
  the g-buffer is right: draw 83:102 writes albedo #33317 = cream 0.82/0.81/0.85 (0.82/0.84/0.83, 0.76/0.78/0.79) at all three notes.
  First violet value: 198:170, an indirect draw of pipeline 1486 (vertex 25ebc92075b62822, the same vertex shader as 198:40/44, so it
  looks like one tile-classified lighting pass per material class; pixel 1702071f810bed34) into HDR #41025 (f10): 0.22/0.0095/0.36,
  G ~25x below R and B. 225:10 / 257:108 and the final draw 292:11 only carry it forward. The control pixel never gets a 198:170 write
  (it is lit by another class) and stays neutral. No g-buffer texture is bound by slot (bindless); the slot-bound inputs are
  20x12 tile textures #41432/#41434/#41399, #41380 (R16_UINT 1280x720), #41445 (320x180x13 R32_UINT) and two 32x32 BC arrays (#1099,
  #1249); each is written earlier in the frame (lists 118-196), so "a buffer nothing writes" is not supported at this level.
  Next (T3 style, not a game run): interpret 198:170's pixel shader at (2187,880) and find the term that zeroes green.
- PURPLE NOTES, step 2 (dataflow's cheap test, from the existing traces, decoded as RGB9E5): the GI texel under all three notes is
  already violet at the source. 182:81 (34fb51b8a0312e82, ScreenProbes TemporalResolve) writes #1676 (f42 UAV) = (1.07, 0.047, 1.61),
  (1.17, 0.063, 1.62), (1.25, 0.070, 1.34); the alias copy 198:34/36 to #1675 (f67) is bit-exact. Its previous content (history) was violet
  as well (1.19, 0.055, 1.78). Channel order can't explain it: G sits in the middle 9 bits in either order. So it is NOT the alias copy
  and NOT 1702071f: the screen-probe resolve output is violet (L2: its ray inputs come from the left-out RT passes). The other probe
  texture #2272 (from 182:35, 940c2635) is near zero at the notes (0.009, 0, 0.008).
  Replay ids differ from the atlas ids: in the replay, #1676 HAS an in-frame writer (182:81).
- PURPLE NOTES, step 3 (the lead's f67 question): #1675 is a REAL R9G9B9E5 texture in the replay. The trace shows 4 bytes per texel, and
  flags 0x0 means it is not a render/UAV target, so resource.rs target_format's stand-in (67 -> RGBA16F f10) does not apply; that only
  covers f67 textures the host renders to. The raw R32_UINT -> R9G9B9E5 bit copy (resource.rs alias_of, "the title packs light as
  R9G9B9E5 into R32_UINT textures") is therefore correct. Explanation in cgbj's own ambient.rs: with the RT builder off, the rays
  find nothing, and CS_ScreenProbes_TemporalResolve leaves "the sky's light outdoors, nothing indoors and, in blocks of the picture's
  tiles, what the probes' memory held". cgbj's stand-in for this, VICTORY_AMBIENT (estimate from the frame's own radiance; or
  constant:<level> as in Belobug), is OFF by default, and recp1 ran without it.
- PURPLE NOTES, step 4: drops confirms that all 50 alias-copy destinations are native f67 and the copy is two raw CopyTextureRegions. dataflow's
  "green lost at 170:87 (GenerateMaterialMasks) / decal resolve" is not supported: the trace shows no G-buffer write at the note pixels
  after 83:102 and its 103:* copies (none at 106:* or 164:*), and #41314 is a mask target, not light. The ranking stays L2 first;
  the A/B test is VICTORY_AMBIENT=1, waiting on the lead.
- PURPLE NOTES closed on my side: the lead says NO to VICTORY_AMBIENT (a made-up light estimate; no ambient/gamma hacks; baseline stays without it). L2's options are real rays (cgbvh, later) or a documented waiver. dataflow confirmed that 182:81 writes r1676 (their query bug).
- T3 CONTRACTS "KNOWN" on the cgbase goldens (4be5a3df2 baselines of gs_intro/window/cell/water), 17:30:
  C4 was a CONTRACT BUG: per-target "black under depth" failed on sparse material masks (skin/hair mask, an all-black MRT).
    Fixed: a hole = black in ALL same-size colour targets. All four goldens now: 0.0% holes, PASS. Selftest 12/12.
  C1: 90% of the items were typeless 16-bit depth (f53 shadow atlas 1280x5120, "depth plane twin") read as halves. Fixed to
    skip them. The REAL residue is the same 4 textures in every golden, NaN at the first cut and read later:
    480x272 R32_FLOAT (gs_intro #45878 98% NaN; written 201:119/124 by mesh e135eaf3/pixel 8ba01719 + compute 4e65e428 at 201:135),
    its 240x136 downsample (#46236, 99.9%, compute 022eb453, 76 readers), and two 640x360 R16G16_FLOAT (#46143 47%,
    #46306 40%; writers 3a79195f/f1eff11f/cfd83392/d2b169b8 and 7168dd78/03e3e267/9d1d228b/50e85445/dd411d22).
    Shares of 47-99.9% in tiled targets look like sentinel bits (0xFFFFFFFF/0xFFFF), not propagating NaN: raw bits are
    being read by queued job c1raw.
  C9: gs_intro's golden is a WHITE frame: frame-0.png 71% blown. The game run gs_intro1 goes white at the record point
    (frame 1916 normal, 1924 to the run end at 2004 mean 225; gs_water shows a similar white flash after its record point that decays within ~30 frames, so this is likely exposure reacting to the recording stall), while the replay's HDR target #46241 is normal. So
    recording (or the inputs capsule) breaks exposure in the game, and the golden's presented picture is bad.
    gs_cell 2.13% (just over 2.0; bright lamps, legit), window 0.45%, water 0.09%.
- CALIBRATION (17:50, gs_* A/A triples 4be5a3df2/.aa2/.aa3): rec_diff NOISY 0.25 -> 0.01, plus a NaN-count allowance
  (3x the A/A spread). Leave-one-out false changes per golden fell from 21-95 to 10-47 (the remaining ones are textures
  identical in 2 runs that moved in the 3rd, so more A/A runs are the remedy; laptop's rgate-4be5a3df2more-aa is queued).
  c4efd546's gs_intro CHANGED from 166:96 was A/A noise (13 of its 14 changed textures are A/A-unstable; the 166:96
  trigger was #46306's NaN count moving by 17 against an A/A spread of 15). With the fix it starts at 204:80, with 15 changed
  (#46441 R11G11B10 1280x720 max 31->138, the #1724/#1725 alias pair). C9 now judges the replay's own presented
  buffer (before, frame-0.png made it blind to candidates); C9_BLOWN 2 -> 3. C4_MAX stays 0.5 (0.0% on all goldens).
  C9_CRUSHED stays 25.
- C1 residue, named by dataflow: #45878 = AlphaPrepass min/max tile target (atomic umin/umax: a 0xFFFFFFFF clear reads as NaN) +
  DownsampleFarDistanceTargetDepth; #46236 = GenerateRayCoords per-tile range (sentinel). #46143 (Primary_GatherCopy, RayPrePass_Alpha)
  and #46306 (RayPrePass_Opaque_SSR, RayBinning) share PLACED-HEAP memory with buffer-only passes (skinning, GPU sort, ray-bin
  counts), so their NaNs are likely other passes' buffer bytes read as R16G16F. That matters only if a reader reads texels
  its own writer didn't write this frame. c1raw (queued) checks the bit patterns.
