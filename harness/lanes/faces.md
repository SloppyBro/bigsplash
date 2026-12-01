# lane faces (11-30 afternoon): faces read the wrong texture (correctness lane)
Worktree ext/wt-faces, branch local/faces off local/play-rt9 5d4f8167. Run env = PLAY_GTA6_RT.cmd lines, user save
(harness/ref/save_user_1128), VG6_STOP_AT=world+280. Judge faces by eye with facesheet.py (scratchpad of play lane).

## What the code says (read, not proven in game yet)
- Face materials sample the ped DECORATION ATLAS: the bake draws (PS_BakeDecorations_*, draw.rs BAKE_PIXEL_SHADERS) draw
  a 256x256 corner of a 2048x2048 target; the title then COPIES it into a block-compressed atlas (CopyTextureRegion,
  list.rs). The atlas's host copy holds only the card's writes; its title memory holds another texture's bytes
  (list.rs COPY_OVER_TITLE comment: "atlas ... drawn over a character's face with other textures' bytes").
- So any upload of title memory into the atlas that lands AFTER a bake's copy paints other textures' bytes over the
  baked decorations (noise / tiles / one-channel tints), for the rest of the scene (no upload after: host_written).
- Three upload paths check `host_wrote(atlas)` only when they are RECORDED (THIN: lists are translated on our threads,
  in another order than submitted), none when they RUN:
  1. inline upload in a sampling list (texture.rs upload_from -> record_upload), translated before the bake list;
  2. the late upload in a list's prelude (note_late_upload);
  3. the upload AHEAD on our copy queue (VICTORY_UPLOAD_AHEAD=1 in the run env; texture/ahead.rs claim): the bake's copy
     does not wait for a pending ahead job into its destination (only upload_from calls ahead::listed).
  Same class as miranda ce4b45d9 (VICTORY_KEEP_CARD_WRITES: prelude upload after a bake's copy, speckled hands).

## Instrument: VICTORY_FACE_TRACE=1 (local/faces, facetrace.rs; off = nothing looked at)
- `ftrace card write recorded/submitted`: copies/resolves into title textures (first 3 per texture, then powers of 2).
- `ftrace UPLOAD OVER CARD WRITE`: upload of title memory submitted (list / prelude) or run (ahead) after a card write.
- `ftrace card write submitted while an upload ahead ... is on its way`.
- `ftrace face draw`: draws that sample a card-written texture through a table: every table slot -> texture (object,
  size, format, title address, host slot made from the title record at bind) on first sight / change;
  `ftrace FACE SLOT CHANGED KIND` when a slot shows another size/format than it first did.
- `ftrace bake draw`, `ftrace counts` every 600 frames.

## Runs
- ftr1 (f28160d7, trace on): BAD (waitress + older woman noise faces f1300-1500; counselor, Lucia clean). ftrace counts at
  f7200: card writes submitted 81703; UPLOADS OVER THEM in lists 321, in preludes 4, ahead 0; card writes with an
  ahead upload pending 0. Clobbered: 128x128 BC1/BC3/BC7 (f71/77/78/99) bake outputs (8 copy regions each = all mips)
  at f1124-1131, e.g. "upload (in the list) into 0x28664818820 128x128 l8 f78, recorded at frame 1130, submitted at
  frame 1131 after 8 card writes into it" (x3 lists). Table-slot logging: no face slot changes (bindless faces);
  240 kind changes are post-process 1x1 placeholders -> real (benign).
- MECHANISM: path 1 (inline upload recorded before the bake list's copy was translated, run after it).
- Fix 784d2d5a (on top of f28160d7 trace + 2f214624): VICTORY_CARD_WRITES_KEPT (on unless 0): list uploads go to the
  prelude (staging content identical), left out there if another list recorded a copy into the texture
  (texture::card_wrote_elsewhere, "was left out" line); copies wait for a pending upload ahead into their destination.
  A/B queued: fxb (on) x4, fxa (=0) x4, trace on both. T1 (lap gate) + T4 running.
- ftr2 BAD (waitress yellow-green), ftr3 BAD (older woman noise f1305-1321): trace build 3/3 bad. ms/f 44.0/41.6/42.4.
- Blink (lead ask; tools/rtc_blink.py, /100): ftr 7.2/2.4/6.3 vs play-rt9 p9us1/2 2.3/8.0, p9usb2/3 1.4/2.0, p9usc1 2.2,
  p9bc 2.4/2.2, p9bd 4.9/2.0, p9bb 8.6/8.6 (bimodal ~2 / ~8): the trace is within play-rt9's range.
- fxb1/fxb2 (784d2d5a, fix on, trace on): faces CLEAN (waitress, older woman, counselor, Lucia; crops wcrop.py). In-list
  uploads over card writes 0 / 1 (vs ftr 303-321); prelude uploads left out by the fix 64 / 52; ahead 0. Residual 1
  (fxb2 f1221 256x256 BC1 l9): an excluded path (levels on demand or bake upload), face clean. Blink 1.3/1.9 per 100,
  39.9/40.3 ms/f, devlost 0. T1 PASS, T4 PASS (784d2d5a).
- Lead 15:0x: judged on the mechanism counter; fxa cancelled (queued), fxb3/4 stopped.
- Open: (1) levels-on-demand and bake-list uploads still record inline without the check (1 hit in 2 runs);
  (2) COPY_OVER_TITLE uploads title memory before a partial copy when another list staged the texture (atlas
  corners, not seen on faces); (3) a run without the trace, to confirm on the shipping env.

## FINAL (11-30 ~15:10, lane stopped; lead: into play-rt10)
- Mechanism: uploads of title memory into textures the card wrote by copies (ped decoration bake outputs, 128x128..1024
  BC1/BC3/BC7) checked `host_written` only when RECORDED; with THIN a list translated before the bake list's
  CopyTextureRegion and run after it painted another texture's bytes over the bake (noise / tints / tiles), for the
  scene. Not descriptors: table slots clean; uploads ahead 0.
- Counter (VICTORY_FACE_TRACE=1, "ftrace UPLOAD OVER CARD WRITE"): base ftr 303-321 per run in lists (faces 3/3 bad);
  fix fxb 0 / 1 (faces 2/2 clean), 64 / 52 prelude uploads left out ("was left out (VICTORY_CARD_WRITES_KEPT)").
- Commits (local/faces, ext/wt-faces): f28160d7 trace (diag, off unless 1); 2f214624 + 784d2d5a fix
  VICTORY_CARD_WRITES_KEPT (on unless 0): list uploads made in the list's prelude and left out there if another list
  copied into the texture; copies wait for a pending upload ahead into their destination. T1 PASS, T4 PASS (784d2d5a).
- Uncovered path: uploads of levels-on-demand textures and of the synchronous bake list still record inline without
  the check (1 hit in fxb2, 256x256 BC1 f1221, face clean). Also open: COPY_OVER_TITLE upload before a partial copy.

# lane faces (11-30 evening): play-rt10 regression, Jason's face black/green in the late boat shot
Worktree ext/wt-faces2, branch local/faces2 off local/play-rt10 9a94ffc3. Tools: scratchpad faces2/sweeps.py (sweep
"let go" jumps per run with the frame), zero/contact.py, zero/shotfind.py.

## Read (code + logs, no runs)
- Not the skip rule's decisions: in p10db1 no left_out / kept line after 15:35 (the shot is ~15:36:5x); fxb1/fxb2
  (784d2d5a, no skip-rule refinements) are dark too. The ftrace prelude events (64) are all bake outputs f945-3863/6532.
- What 784d2d5a changes for EVERY texture: all list uploads of title memory (not bakes, levels on demand, movie planes)
  move to the list's prelude. Read paths equal or better in order (prelude runs before the list; same staging content;
  aliasing barrier for first uploads kept; states handled; staging pieces rest 2.5 s; list reset clears deferred).
- Symptom shape: a face OVERLAY layer (stubble/brows/eye sockets) black / green / brown grime, colour differs per run
  => another texture's bytes. fxb1 onset between f6083 (13:54:37.9 UTC, close-up fine) and f6203 (13:54:43.6, dark);
  a sweep let go 1,904 host copies in that window (13:54:34-39); c10ph1 sweep ending f~6147, onset f6155-6163.
  Sweeps run every ~400 frames in clean runs too: a candidate trigger (face textures idle while Jason is off screen,
  let go, made again on a fresh pool piece), not yet a mechanism.
## Instrument: VICTORY_FILL_CHECK=1 (fillcheck.rs, diag, off = nothing looked at)
- Invariant: a host copy of a texture the title fills must get a fill (upload in a list / prelude, upload ahead, a card
  copy, zeros, alias texels) before a slot shows it. Slot made (HostHeap::keep) over an unfilled copy -> re-looked 4
  frames later; still unfilled -> "fill check: A SLOT SHOWS A HOST COPY NOTHING FILLED" (size/format, made again after
  the sweep?, uploads noted for a prelude / dropped by it and why). Also "a prelude uploads into a host copy the texture
  no longer has" (upload into a let-go/replaced copy). Counts every 600 frames.
- 097dbd3a (local/faces2 = 9a94ffc3 + fill check, cargo check clean). Queued 20:43 p2: fc10a, fc10b (switches_smoke,
  user save, play-rt10 minimal env, world+280, VICTORY_FILL_CHECK=1). Read: grep "fill check" vg6_fc10?1.log; shot
  via zero/shotfind.py p10db1 6398; faces by eye (Jason late shot, counselor, waitress).
## Hand-over notes (written while fc10a/b queued)
- Ruled out by reading: prelude staging lifetime (pieces rest 2.5 s, list steps hold the Arc); list reset clears
  deferred; preludes made for every submitted list (direct lists); a list holds the copy it uploads into in both
  paths (readable() -> ensure_state SRV), so the sweep cannot let go a copy with a pending prelude upload.
- If fc10 shows "A SLOT SHOWS A HOST COPY NOTHING FILLED" in the shot: its fields name the path (made_again ->
  re-made after a sweep; dropped_by_prelude/why -> the prelude filter; noted=0 -> no upload ever asked for it).
  If only "uploads into a host copy the texture no longer has" -> the slot shows a newer copy (made again / grown).
- If nothing fires: the bytes are wrong although filled (content, not ordering): next instrument = hash the staging
  at the prelude vs. at record time for made-again copies, or A/B "prelude only for textures a copy was ever recorded
  into" (keeps the faces fix, puts every other upload back in the list).
- fc10a1 (097dbd3a): alive, 39.1 ms/f, last f7258. Jason late shot CLEAN (f6186-6218). Fill check: 168 slots never
  filled, all 1D-like Nx1 textures (129x1, 13x1, 69x1, 517x1, 128x1 at f6468), none made again; prelude uploads into
  another copy 0; prelude dropped 26. made 102k, made again 8.5k by f7200. A clean run: no verdict on the mechanism yet.
- fc10b1 (097dbd3a): alive, 51.8 ms/f, last f6457. Jason late shot CLEAN (f5569-5577, shot earlier in this run).
  Fill check: 160 never filled, again only Nx1 textures (13x1, 129x1, 1027x1...) at f1125-3305; into another copy 0.
- Tally with the fix now 7/16 dark. The fill invariant (empty host copy shown) fired for no 2D texture in 2 runs, but
  no dark run was caught with it on: it neither names nor rules out the mechanism. Faces (counselor/waitress) in
  fc10a1/b1 NOT looked at yet (facesheet.py, play lane scratchpad).
## FINAL (11-30 ~21:20, hand-over at ~200k tokens)
- Mechanism NOT found. Ruled out by reading + logs: skip-rule decisions (none near the shot), staging lifetime, list
  reset, preludes for every list, sweep vs pending prelude uploads. Lead: a sweep (~1.5-2.9k host copies let go every
  ~400 frames, all runs) lands at the onset in fxb1 (f6083-6203) and c10ph1 (f~6147, onset 6155-6163).
- Next worker: keep VICTORY_FILL_CHECK=1 on (cheap) and add a content check for made-again copies (hash the staging at
  the prelude vs. title memory), OR the narrower fix to test by symptom: prelude only for uploads into textures a copy
  was ever recorded into (the bake outputs), every other upload back in its list (784d2d5a's blanket move is the
  only change that touches the dark textures). 2 user-save runs only show the shot dark half the time.
- Branch local/faces2 097dbd3a (diag only, off unless set); worktree ext/wt-faces2; runs fc10a1, fc10b1 on disk.

# lane faces (11-30 night, 3rd worker): mechanism counter + narrower rule, one diag build
Branch local/faces2 bf935690 (= 097dbd3a + below), worktree ext/wt-faces2. Diag only unless the switches are set.
## Read (new, not proven in game)
- Every upload that reaches upload_from's prelude/list choice is into a texture NO copy was recorded into yet
  (host_written returns early). So "prelude only for textures a copy was ever recorded into", decided when the
  upload is recorded, is play-rt9 for first bakes (the ftr1 clobbers were such): built as =bake, not run.
- Candidate found by reading: a submission may name one list twice (list.rs detach/detach_parts keep both
  places); host.rs submit calls prelude() per place, and the ONE prelude list per HostList is reset and recorded
  again: both places run the second recording, the first one's uploads are lost (in-list uploads run twice).
  Fits "only with the fix" + "after a sweep" (copies made again get their first upload in a prelude). Counted now.
## bf935690 (VICTORY_FILL_CHECK=1 lines, all "fill check: ...")
- "A SUBMISSION NAMES A LIST TWICE ... uploads are lost" (uploads_lost, textures, program).
- "A LIST READS A HOST COPY BEFORE EVERY SUBRESOURCE OF IT WAS FILLED" (fills counted at the list's prelude in
  run order, per subresource written whole; reads = the list's states); slots: "... NOTHING FILLED / NOT FILLED
  WHOLE LATER".
- "AN UPLOAD INTO A HOST COPY MADE AGAIN HOLDS OTHER BYTES THAN TITLE MEMORY" (staging vs title detiled at the
  submission, first 4 uploads per made-again copy; title_as_detiled=true -> the staging bytes are wrong).
- counts line every 600 frames: read_part_filled(_again), read_nothing_filled(_again), uploads_again_same/differ/
  differ_title_unchanged, lists_named_twice, prelude_uploads_lost, ...
- VICTORY_PRELUDE_UPLOADS=all (unset) | bake | again (made-again copies' uploads back in their list).
- Queued 21:29 p2: fc11a (=all), fc11g (=again), user save, play-rt10 minimal env, world+290, fill check on.
- fc11a1 (=all, bf935690): 53.3 ms/f (fill check costs ~15 ms/f prep), last f6085. Jason late shot BAD (grey camo
  overlay, f5389-5413, shot earlier in frames as the run is slower); waitress/counselor/Lucia clean.
  Counters at f6000: lists_named_twice 0 (prelude-twice candidate OUT), read_part/nothing_filled 0 (incl. made
  again), shown_part 0, shown_never 17 (Nx1 as before); uploads into made-again copies 16304 same / 816 differ,
  all 816 with title memory changed since detiling (title_unchanged 0) -> staging bytes not wrong. Sweeps let go
  1.4-3.3k copies at f~5069/5461/5805-5957. => the dark texture is filled whole with title's bytes as far as
  the host knows; not an unfilled/partial/stale-staging read.
- fc11g1 (=again): 58.2 ms/f, last f6003. Jason late shot CLEAN (f5155-5179); waitress (crop vs p9usb2 green),
  counselor, Lucia clean. Counters as fc11a1: twice 0, read before full fill 0, differ_title_unchanged 0
  (same 14961 / differ 970). fc11h (=again, 2nd) queued 21:40.
- fc11h1 (=again, 2nd): 51.3 ms/f, last f6488. Jason late shot CLEAN (f5680-5704); waitress/counselor/Lucia
  clean. Counters as before (twice 0, read before full fill 0, differ_title_unchanged 0).
## FINAL (11-30 ~22:00, 3rd worker)
- Mechanism NOT named. In a DARK run (fc11a1, =all) the counters rule out: a list named twice losing its prelude
  uploads (0), any list or slot reading a host copy before every subresource was filled (0; made-again copies
  incl.), staging bytes of made-again copies differing from unchanged title memory (0 of ~17k compared; ~5%
  differ only because title memory changed after detiling, same rate in clean runs). The dark texture is filled
  whole with the title's bytes as the host sees it; what differs is only WHERE the upload into a copy made again
  after the sweep runs (prelude vs its list). Unread leads: aliasing-barrier / state placement of first uploads
  into re-made pool copies (prelude vs at the draw), what overwrites the copy after a correct fill.
- Narrower rule: VICTORY_PRELUDE_UPLOADS=again (all but uploads into copies made again go to the prelude): 2/2
  clean (Jason late shot + waitress/counselor/Lucia); =all 1/1 dark in the same build. Weak alone (base 7/16 dark:
  2 clean by chance ~31%). =bake (lead's wording, decided at record time) is play-rt9 for first bakes (every
  upload that reaches the choice is into a texture no copy was recorded into yet): built, not run.
- Commit local/faces2 bf935690 (diag + switch; default =all, i.e. play-rt10 unchanged). Not gated (T1/T4).

# lane faces (11-30 night, 4th worker): pool aliasing hypothesis (lead), one counter, 2 runs in =all
## Read (code, pool.rs / texture.rs / host.rs prelude / descriptor keep)
- Host copies of title-filled textures are placed in 64 MiB pool blocks (pool.rs, the only host placed textures).
  Pieces never overlap by the free-range rule; a piece comes back only when the texture's LAST COM reference goes
  (lists hold the copy in `states` by Arc; slots hold it via HostHeap::keep; the sweep takes only copies with
  strong_count 1 and references 1, then `retire` holds them until running submissions end), then rests 2.5 s.
  Pool textures have no RT/DS/UAV: only copies write them, and a copy holds its texture. One queue: preludes run
  as [P1, L1, P2, L2, ...] in the same ExecuteCommandLists. So by reading, no other live resource and no pending
  work of an earlier occupant can touch a copy's range; the aliasing barrier for a first upload is placed in both
  paths (prelude `fresh` / record_upload) with the same condition (!staging.uploaded; unstage resets it).
- Predicts the counter reads 0 in dark and clean runs alike (hypothesis dead) unless the pool's bookkeeping is wrong.
## Instrument fe786808 (local/faces2; VICTORY_FILL_CHECK=1 only): pool/ledger.rs
- Ledger of every piece (heap, range, texture, made frame, used before) and pieces given back (kept 10 s, with the
  newest submission begun/queued at release). Lines: "fill check: POOL PIECE TAKEN OVER A TEXTURE THAT LIVES",
  "... TAKEN WHILE WORK OF ITS LAST TEXTURE MAY STILL RUN", "AN UPLOAD INTO A POOL COPY WHOSE MEMORY ANOTHER LIVE
  TEXTURE OVERLAPS", "... A TEXTURE GIVEN BACK MAY STILL BE USED IN" (checked as each upload lands, prelude or list,
  in run order; both textures, list, program, frame). Counts line every 600 f: "pool overlap ledger since the start".
- Queued 22:01 p2: fc12a, fc12b (=all, same env as fc11a, user save, world+290).
- fc12a1 (=all, fe786808): 54.9 ms/f, last f6281. Jason late shot CLEAN (f5561-5593). Ledger at f6000: pieces 85.6k,
  taken_over_live 0, upload_over_live 0; taken/upload "while last may run" 1066/659, ALL in one burst f3319-3321
  (pieces given back at f3319 retaken 3.5 s later during a stall, 11 submissions begun-or-queued unfinished; the
  count includes title submissions only queued, so an upper bound), none after f3600. Prelude uploads into pool
  copies 172.9k, in-list 20.4k; prelude uploads into made-again copies on reused pieces 20.6k.
- fc12b1 (=all): 56.4 ms/f, last f4941: did NOT reach the boat shot (ends on the seaplane, ~f4650-4700). Ledger 0 on
  all four overlap counts through f4800; fill counts as before (read before full fill 0, differ_title_unchanged 0).
## FINAL (11-30 ~23:15, 4th worker)
- Pool-aliasing hypothesis: no evidence for it; it is not proven and not formally killed (0 dark runs caught).
  By reading it cannot happen: pieces never overlap, a piece returns only after its texture's last reference
  (lists by Arc, slots by keep, sweep + retire) and rests 2.5 s, pool textures are written only by copies, one queue.
  Counter (fe786808): live overlaps 0 in both runs, whole run; "may still run" only in one early stall burst (fc12a1
  f3319-3321, upper bound incl. queued submissions), 0 near the shot. 2-run budget spent: fc12a1 clean, fc12b1 too
  slow to reach the shot. `again` stays a symptom-level rule (2/2 clean, ~31% by chance); no mechanism names it.
- Next if wanted: one more =all run with fill check; a dark one with ledger 0 kills the hypothesis outright.
  Commit local/faces2 fe786808 (diag only, VICTORY_FILL_CHECK=1). Not gated.
