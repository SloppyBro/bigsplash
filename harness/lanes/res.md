# lane res (11-29): resolution switch + Series X profile
Branch local/res (worktree ext/vg6-res) off local/play-rt5 24d30c9b. Module crates/victory-hle/src/resolution.rs, called
from apps/victory/src/run.rs after the console is set. No change in dlss.rs / streamline.rs.

## Switches
- VICTORY_OUTPUT=WxH (1280..7680 x 720..4320, multiples of 8): the title's output (back buffer, DLSS output, swap chain).
  Settings copy +0x1d70b98 -> cave +0x55ff285 writes the S preset's legacy UI flag/size (3840x2160) + WxH at every
  settings store; UI pool (+0x247ad45 S, +0x247ad4a X) = 2 legacy 4K surfaces + 2 WxH targets (64 KiB tiles), 2 MiB up.
- VICTORY_RENDER_SCALE=s (0.25..1): render = output * s. FidelityFX sizing +0x28ef69a -> mov eax,mode; jmp scaled load,
  which reads s from the native load's operand; own TAA scale +0x28f1e7e = s too. S: only with DLSS serving (dgcf res-6:
  the title's own FFX divided by a 0 jitter phase count at 0.5). X without DLSS: own TAA scale only.
- Series X + DLSS serving: picker +0x7e9421 -> mov eax,7 (FidelityFX path, DLSS serves it); scale = VICTORY_RENDER_SCALE
  or the DLSS mode's (quality 2/3). VICTORY_X_UPSCALER=0 keeps the title's own TAA.
- All sites byte-compared first (build b99f876b74d4a77f); one differs -> nothing written. Log: "resolution: title patched"
  + stdout "resolution     RxR -> OxO (...)"; DLSS's "FidelityFX (DLSS): upscaler context ... render=[..] output=[..]".
- VICTORY_RT_HEAP_MB=<MB> (1b2ec2f7, untested in game): heap 2 (render targets) of the current profile's heap table
  (+0x6186268 S 1277 MB, +0x61862b8 X 2199 MB) that size, total grown by as much. Needed for bigger scenes/outputs.
- Pick the DLSS mode matching the scale (quality 2/3, performance 1/2): streamline's fitting() only moves to finer modes.
- Sources: trustno1 native_1440p.rs (prepare, prepare_upscaler; from DexNom), dgcf d52b61ed/e88de91c/51bcf6cd.

## Series X diagnosis (11-29, from the exe + sx11 log)
- No FFX context on X: picker +0x7e93f0 returns 6 (own TAA) unless Series S check && flag&0x40 -> 7. X never loads the
  upscaler, DLSS idle; X stock = 3840x2160 output, own TAA at 2/3 -> 2560x1440 render (sx11 swap chain 3840x2160).
- sx11 ran VICTORY_FRAMEGEN=1 (FG cost + Reflex cap on play-rt3): 162 ms/f is not a clean X number.
- Title heap tables (+0x6186250, total then 9 heaps): S 8572 MB (heap7 4722, heap2 1277), X 13312 MB (heap7 7218, heap2
  2199). console.rs title_memory X (10 GiB, 3.5 GiB) is not what sizes them (the tables are constants).
- Shared memory "in use" is high on S too (rtpfill3: card 14.8 GB + shared 15.0 GB), so it is the layer's upload/WC
  buffers, not an X-only spill.

## Runs
- resA1 (3a895227, S, VICTORY_OUTPUT=3840x2160, DLSS quality, RT on, FG off): patch applied ("resolution 2560x1440 ->
  3840x2160 (FidelityFX path, served by DLSS; 4 places)"), DLSS "upscaler context ... render=[2560, 1440]
  output=[3840, 2160]", swap chain 3840x2160. Then DEAD 2.5 s later: title fatal int3 +0x2219650 from +0x4fac413 =
  the out-of-memory break for heap 2 (trustno1 heap_budget.rs). No frames.
- sxA1 (3a895227, Series X, DLSS quality, RT on, FG off, menu save f3100): "resolution 2560x1440 -> 3840x2160
  (FidelityFX path, served by DLSS; 5 places)", DLSS context render=[2560, 1440] output=[3840, 2160], "DLSS: first
  upscaling recorded frame=1004 ... mode=Quality". ALIVE to f3100: 113.7 ms/f (w90 130.3), gpu 61.2, settle 60.9,
  vram 17478 MB judge (ded 15248, shr 16211). Picture sane (shots/vg6_sxA1/frame-3118.png, cell, RT light).
  sx11's 162 ms/f had FG on; no FG-off X run without the upscaler exists to compare against.

## State / next (paused 11-29 by lead)
- Commits on local/res: 3a895227 (switches), 1b2ec2f7 (VICTORY_RT_HEAP_MB). Unit tests 8/8; every site's stock bytes
  checked against the exe (harness/tools/title_bytes.py: -x <rva> <n> bytes, <rva> <n> disasm, -q qwords, -f float). No T1/T4/gate yet (preflight: "no gate verdict").
- Next: resB = resA + VICTORY_RT_HEAP_MB=5120 (S 1440p scene + 4K out; X uses 2199 for 1440p+4K; trustno1 needed
  8000 for X 4K scene). If it then stops at +0x2473e88 it is the scene pool (S count at +0x1d488ac, `mov eax`;
  trustno1 relocates the per-unit array, heap_budget.rs prepare_scene_pool). Then 1080p->2160p (RENDER_SCALE=0.5 +
  VICTORY_DLSS=performance), then a default-switch-off run to show S unchanged (baseline rtpfill3 41.6 ms/f).
- X: settle 60.9 ms/f = memory pressure (judge vram 17.5 GB > card). Try VICTORY_OUTPUT=2560x1440 on X (1707x960 ->
  1440p, UI pool +legacy surfaces) and compare; then the X RT gaps (notes, violet eyes) on an FG-off upscaled run.
- A heap-2 default derived from the render/output size (no switch needed) once 2-3 sizes are measured.
- FG lane: its UI-plane tag target is 1080p (b4d5be69); at another output it must follow the back buffer size.

## 11-30 (resumed): rebased on play-rt9, Series S budgets automatic
- local/res rebased onto play-rt9 5d4f8167: 0c7dfa53, 7529d963, cfdddb9f (T1 PASS, T4 PASS).
- cfdddb9f: S asked for more than 1280x720 scene / 1920x1080 output gets X's budgets unless switches say: heap 2 2199 MB,
  scene pool 710 MB (count +0x1d488ac; S 0x1290 -> X 0x2c60, array sized for X, no move). VICTORY_SCENE_POOL_MB (S, <=710).
  UI pool from 16:9 UI targets inside the output (VNV 33e9fed2/0ba02ea2 start crash; #3774 1080p = 82 MiB, already ours).
  #3755 (bars not stretch) is a Wine/vkd3d window-resize case: not applicable to our Windows swap chain.
- resB1 (S 2560x1440 -> 3840x2160, DLSS quality, RT on, FG off, menu save): ALIVE to the end, log "resolution 2560x1440 ->
  3840x2160 (FidelityFX path, served by DLSS; 7 places; render-target heap 2199 MB; scene pool 710 MB)", DLSS context
  render=[2560,1440] output=[3840,2160]. 119.2 ms/f (steady 111.6), gpu 68.3, settle 68.0, vram 16.5 GB (card 16491 of 14892):
  spill. Host render targets 2947 MB (1080p out: ~1380). Picture sane (shots/vg6_resB1/frame-3190.png), menus full size.
- Queue (11-30 15:27): resC (S 1080p->2160p, perf), sxB (X 1707x960 -> 2560x1440, quality), resD (resB + TEXTURE_ROOM_PERCENT=80,
  CARD_ROOM_FOR_TARGETS_MB=4608).
- resC1 (S 1920x1080 -> 3840x2160, DLSS performance, scale 0.5): ALIVE, 86.1 ms/f (w90 118.6), gpu 40.6, settle 40.5, vram 15.5 GB
  (ded 15196): still over the budget. User saw a smear rectangle by the hint box (Screenshot 2026-11-30 154330.png).
- sxB1 (X 1706x960 -> 2560x1440, DLSS quality, RT on, FG off): ALIVE, 51.3 ms/f (w90 56.1), gpu 8.6, vram 14.7 GB (card 14694 of
  14923: FITS). Host render targets 2020 MB. Picture sane. Same smear rectangle by the hint box (f5261-5309).
- Smear rectangle: fixed, its top-left = the hint box's bottom-right corner; shot coords (1920 wide) resC box 33..437 x
  288..367, smear 437..542 x 367..547; sxB box 22..291 x 192..245, smear ~291..352 x 245..355. Not "box x2".
  Control resE (stock S 1280x720 -> 1920x1080, same env) queued to see if stock has it too.
- 16:55 state: resE (control, stock S) queued as p2_261130_154827_572743 (behind gs2_bridge + one p2); my waiter was stopped by
  the session for low system memory (not restarted). resD (S 4K + TEXTURE_ROOM_PERCENT=80, CARD_ROOM_FOR_TARGETS_MB=4608)
  parked in archive/res_parked. Next: resE verdict on the smear (stock has it -> layer bug, not resolution; else UI/heap
  sizing on our path), then resD for the S 4K memory fit.
- Launcher lines (on top of PLAY_GTA6_RT.cmd's set, PLAY_REF=local/res):
  S 1440p->2160p: VICTORY_OUTPUT=3840x2160 VICTORY_DLSS=quality
  S 1080p->2160p: VICTORY_OUTPUT=3840x2160 VICTORY_RENDER_SCALE=0.5 VICTORY_DLSS=performance
  S 720p->2160p (not run yet): VICTORY_OUTPUT=3840x2160 VICTORY_RENDER_SCALE=0.3333 VICTORY_DLSS=ultraperformance
  X 960p->1440p: VG6 --console series-x, VICTORY_OUTPUT=2560x1440 VICTORY_DLSS=quality

## 11-30 evening (new worker): verdicts, res10
- Lead runs on cfdddb9f, user save, minimal-ish env, FG off (Exceeded = "Exceeded VRAM budget" lines in ext/vg6_<l>1.log):
  sxU1 X 1706x960->2560x1440: 46.1 ms/f (w90 56.7), prep 23.4 gpu 6.1 settle 5.9, vram 14591 MB, Exceeded 0. Picture sane, faces fine.
  sx4k1 X 1920x1080->3840x2160 perf: 81.4 ms/f (w90 93.6), gpu 28.7 settle 28.4, vram 15063, Exceeded 1652; floral shirt a
    rainbow block mosaic (f4021: textures starved). Not viable.
  resF1 S 1279x719->3840x2160 ultraperf: 57.8 ms/f (w90 84.5), gpu 14.0, vram 13972, Exceeded 0. Sane. Render 1279x719 because
    3840*0.3333 truncates: use VICTORY_RENDER_SCALE=0.33334 for 1280x720.
- Smear: stock S resE1 (no resolution patch) has it too (f5694-5822); it is a fixed patch at x<=0.275, y 0.333-0.5 of the frame at
  every size and is there BEFORE the hint box shows (sxB1 f5181-5205): not the resolution code, not the hint box. Lead (user): not
  chased; recorded as a symptom on SCORECARD.md.
- local/res10 = local/res rebased onto local/play-rt10 9a94ffc3: 585eec28, a3b2af1c, 8ebbe3d7 (clean). T4 PASS; T1 running.
- sx10 queued (p1): local/res10, X 960p->1440p, user save, play-rt10 minimal env + VICTORY_OUTPUT=2560x1440.
- 18:52 res10 8ebbe3d7: T1 PASS, T4 PASS (.gate/8ebbe3d7...all; T3 skipped by lead's T1+T4 call).
- Smear lead (lead 18:50): FSR inputs 4 (reactive) / 5 (transparency+composition) are dropped by default; the reactive mask is
  never even generated (we skip the title's DISPATCH_REACTIVE_MASK, so slot 4 holds stale memory). Diag a4aaadec on
  local/res10-dump: VICTORY_DUMP_TARGETS + VICTORY_CAPTURE_FRAMES now also dump the 7 upscaler inputs; log lines "the title's
  upscaling inputs" (descriptions, once) and "render size changed between dispatches" (dynamic-res counter). Run sxdump queued
  (menu save, X 960p->1440p, frames 5000..6200 step 300; sxB1 showed the smear f5181-5309).
- sx101 (local/res10 8ebbe3d7, X 1706x960->2560x1440, user save, play-rt10 minimal env + VICTORY_OUTPUT): ALIVE to f6282,
  63.2 ms/f (w90 95.0), prep 24.0 gpu 18.9 settle 18.8, vram 14386 MB (ded 14462), Exceeded 0. Faces + floral shirt clean
  through the boat scene (f4306-5234; p10db1 S has a black/green Jason face at f5894). Slower than sxU1 (46.1, gpu 6.1; play-rt9
  base + explicit lead env incl. TEX_BY_ADDRESS=0): one run each, cause not read yet.
  PLAY_GTA6_SX.cmd = PLAY_GTA6_RT.cmd with PLAY_REF=local/res10, VG6_PLAY_CONSOLE=series-x, VICTORY_OUTPUT=2560x1440.
- sxdump1 (a4aaadec, menu save, X 1440p): log "the title's upscaling inputs": reactive=(false), composition=(false), exposure null
  (auto exposure): the title hands FidelityFX NO reactive and NO transparency/composition mask, and never asks for reactive-mask
  generation (0 "reactive-mask generation was skipped" lines in sxdump1, sx101, resE1). "render size changed": 0 in the whole run
  (render 1706x960 every dispatch). So masks/extents are not the smear; (c) has nothing to map. Dumps at f5300/f5600 were partial
  (the frame's lists are recorded under an earlier present count): sxdumpb queued with 4 consecutive frames each (5300.., 5600..,
  5900..) to split colour vs motion vs DLSS.
- sxdumpb1: my mistake, VG6_STOP_AT=world+250 ended at f5031, before the listed frames (5300+): no smear dumps. Counters again:
  masks null, 0 render-size changes. Two dump runs used; stopped per the efficiency rule. Next (lead's call): one dump run with
  world+280 and frames listed 4 in a row inside the scene, to split colour input vs motion vectors vs DLSS for the smear.
