# lane zero (11-30 evening): "zero / uninitialised data" symptom class (correctness worker)
Scratchpad tools (session scratchpad/zero/): zsheet.py (console stills vs runs), contact.py (run contact sheet),
shotfind.py <ref_run> <frame> <out> runs... (best-matching frames of one shot in each run).

## 1. Offline re-check on play-rt10 frames (no runs)
- Counselor / waitress / Lucia close-ups (tools/facesheet.py, p10da1 db1 ua1 ub1 wb1): all clean, Lucia lit like the
  console stills (k_1020/1030/1056, dim but not black). Lucia black face (play-rt5 user, 16:41): NOT SEEN on play-rt10.
- NEW / REGRESSION: late boat shot (Jason + yellow-cap guy on the walkie-talkie, p10db1 ~f6330-6414, console ~20:1x):
  Jason's face turns black / green-black mid-shot (c10ph1: clean f6155, black f6163 on; the camera moves closer).
  Builds with VICTORY_CARD_WRITES_KEPT (784d2d5a family): dark in fxb1, fxb2, p10wa1, p10wb1, p10ca1, p10db1, c10ph1
  (7/13); clean p10da1, p10cb1, p10ua1, p10ub1, c10tl1, sx101. Without it: 0/22 (p9us1/2, p9usb1-3, p9usc1, p9bc1,
  p9bd1/2, p9bb2, ftr1-3, brlc1/2/4, brhi1/2, h5us1, sxU1, p10ka1 =0). The res lane's "p10db1 f5894" is this shot.
  Counter: runs with "kept_before_copy" > 0 are the dark ones (db1 4, ca1 1, c10ph1 5) vs 0 in clean da1, cb1,
  c10tl1, sx101 (7/7 split; kept uploads at f1523-1691 / f3755, long before the shot: correlation, not yet a mechanism).
- Wall patch (left cell wall, menu save, dark blocky shape like rt2tr1 f2230): p10mb1 f2476 has it; p10fm1, p10m1,
  resE1, sxdump1 not (1/3 on play-rt10, pre-existing). Shape looks like a stepped shadow; tied to the warm-light item.
- Blotchy indoor clothes / aquarium speckles (mission shed): past the end of every run on disk: not re-checkable offline.

## 2. Meter: VICTORY_ZERO_METER=1 (local/zero off play-rt10 9a94ffc3, worktree ext/wt-zero; diagnostics only)
- crates/victory-gpu/src/zeroread.rs: per list, in recording order, Wrote (upload in the list, copy/resolve dst, draw
  target/depth write, UAV, clear) and Read (table SRV of a draw/dispatch, program = last shader hash) events; replayed
  at the list's prelude (run order) after the prelude's kept uploads. A read of a host copy (resource, serial) nothing
  wrote -> counted by kind (WxH/format/flags) and program; first 48 distinct logged "zero meter: READ BEFORE ANY WRITE".
  Every 600 frames "zero meter: table reads of texture host copies, since the start". Blind to bindless reads and buffers
  (buffers: existing "pages that had no copy" line in memory.rs).

## 3. Smear dump (zsm1, local/res10-dump a4aaadec, menu save, X 1706x960->2560x1440, world+280)
- Only f5150 (full) + f5151 (partial) dumped: dumping slows the run, world+280 ended at f5152. Enough to split.
- VERDICT: COLOUR INPUT, not motion vectors, not DLSS. Main HDR target 0x..8281f0 (1706x960 f10, dump idx 57) already
  holds the rectangle (hair smooth / banded inside x<=0.275 y 0.333-0.5, dithered outside); the pre-pass colour
  (idx 46, f26) has no rectangle; motion vectors (idx 75, f34) clean in it; DLSS output (idx 89) reproduces it.
- Writer: indirect compute 731a39171b568298 (dispatch from args at 0x1de62fce0) writes UAVs colour (57), motion
  vectors (75) and two 853x480 f42 targets, reading 853x480 f67 views placed at 0x1db290000 / 0x1588890000 (a
  half-res composite applied per tile). Its tile mask: half-res R32_UINT UAV 0x..15cba0 (idx 56) has a solid block
  exactly at the smear rectangle (plus small blocks on lit door/lamp glass). That mask is written through bindless
  UAV slot s0+1976 by many forward pixel shaders (85ed05c1914e0874, 5436c45060d74ebe, 8ba01719b71d1d35, ...).
- HYPOTHESIS (not proven): pixel shaders that write UAVs run late-Z on the host (no [earlydepthstencil] emitted
  anywhere; DB_SHADER_CONTROL is parsed in victory-shader native.rs but never used), so occluded pixels of a
  transparent draw behind the bunk-bed beam still set the mask; on the console Z_ORDER / DEPTH_BEFORE_SHADER would
  stop them. Check: DB_SHADER_CONTROL bits (Z_ORDER 4-5, DEPTH_BEFORE_SHADER 12) of 85ed05c1914e0874 & co; if set,
  emit the early-depth-stencil flag for them (systemic: every UAV-writing PS).
- Kept dumps: ext/shots/vg6_zsm1/keep (10 PNGs, 3 MB) + frame-5151-ops.txt; the rest deleted.

## State 20:10
- zm queued (p2, behind h6 compile + wwhy): local/zero 4d618e50, user save, play-rt10 minimal env, world+280,
  VICTORY_ZERO_METER=1 VICTORY_FACE_TRACE=1. Read with scratchpad/zero/zmread.sh zm1 (meter totals, first reads,
  kinds, programs, kept counters, ftrace) + shotfind.py p10db1 6398 for the Jason shot.
- Face trace in fxb1/fxb2 (dark runs): no UPLOAD OVER CARD WRITE at the dark-face frames (fxb1 dark from <=f6459,
  events f5403/f6532; fxb2 dark f6022, events f5137/f6759): the dark face is NOT an upload over a card write.
  Faces are bindless: the meter's table reads do not see them either (blind spot; would need heap-pass reads).

## Meter run zm1 (local/zero 4d618e50, user save, play-rt10 env, world+280; 50.3 ms/f, alive, last f6240)
- Title-filled textures read through tables before any upload/copy: 0 in 144 M table reads (to f6000). The
  upload/copy ordering class is clean for table-bound textures.
- Targets read before any write the meter sees: 57 distinct (44 of the first 48 at f1039 = first world frame:
  histories etc., expected), but 347k reads: a few targets are read EVERY frame and never written as far as the
  meter sees: 256x256 f54 UAV (~33 reads/f), 1280x720 f61 RT (~40/f), 1024x1024 f118 depth (3d47668f), 640x360 f41,
  1280x720 f87, 2048x2048 f10, 32x32 f42. Either never written (zero data every frame) or written where the meter is
  blind: UAV writes through bindless heap slots (like the smear mask's s0+1976) and root UAVs. NEXT: add bindless/root
  UAV writes to the meter before calling these zero reads; then name the programs (top: 3d47668f, df3aef23, a76402b7).
- Jason late boat shot: CLEAN in zm1 (f5296-5320) with kept_before_copy=2: the kept_before correlation is 3/4 now.
- Face trace zm1: in-prelude uploads over card writes 33 (fxb 0-1 in lists), first ones f1160-1621 bake outputs
  (128x128..1024x1024 BC); faces clean. Not read further.
- Disk: zsm1 dumps deleted except keep/ (3 MB). zm1 log + frames kept (normal run size).
## Hand-over (zero lane stops here)
Open: (1) smear: check DB_SHADER_CONTROL (Z_ORDER bits 4-5, DEPTH_BEFORE_SHADER bit 12) of the mask writers
85ed05c1914e0874 / 5436c45060d74ebe / 8ba01719b71d1d35 and emit [earlydepthstencil] where set (translator);
(2) meter: count bindless + root UAV writes, then the every-frame target reads are real or not; (3) Jason dark face:
CARD_WRITES_KEPT regression 7/14 vs 0/22, mechanism unknown (not uploads over card writes; faces bindless, meter blind).
