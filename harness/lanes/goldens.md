# goldens: user-save golden frames for T3 (verify lane, hand-over 2026-11-30 17:30)

## State
- Three recordings on play-rt8 a0c60baa (diag, PLAY_GTA6_RT launcher env FG off, user-save copy ref/save_user_1128,
  CGBJ recorder without a capsule, VICTORY_RECORD_ALWAYS=1 from vg6_try):
  - ext/rec/gs2_counsel (run gs2_counsel21, trigger f1539, 9.4 GB): counselor frontal close-up (pink glasses), face clean.
  - ext/rec/gs2_bridge (run gs2_bridge1, trigger f3240, 9.4 GB): CHAPTER I aerial: plane, bay, islands, the bridge.
  - ext/rec/gs2_boat (run gs2_boat1, 9.2 GB): boat scene, 12 saved frames in.
- **On hold (lead 17:20): play-rt8 has the face-bake bug (waxy, low-detail skin, fixed in play-rt10).** The recorder
  stores card memory at the frame start plus the CPU's changes during the frame, and the replay plays those back. It
  does not re-run our upload path, so the defect is frozen into the capture. A recording on play-rt8 can never show
  the play-rt10 fix. Re-record on play-rt10 (or later) before any of these become baselines; then delete the rt8 ones (~28 GB).
- Skin check (by eye, scratchpad crop): gs2_counsel frame-0 vs p10db1 f1726 (play-rt10, same shot): no waxy look visible
  at that size. gs2_bridge has no skin in shot. gs2_boat: the lead confirmed waxy skin (frame-3768 vs p10db1 f3926).
- Not done: listing/cuts (job gsprep_cb parked), golden.txt, A/A baselines, GOLDEN_FRAMES.md section. The frames have
  no cuts_min.txt, so replay_gate leaves them out (no effect on other gates).

## How to re-record (same switches, change the commit)
- Trigger: shot_trigger.py scene recognition against the console video 940-1240 s (ref/scenes.tsv rows added after
  `alley`: arrest, station, lucia/counselor alternating shot by shot, montage, bridge, montage2, boat).
  `VG6_SHOT_REF=video:940-1240` selects that reference set (the default 'all' ends at 940, so the judge is unaffected).
  `VG6_SHOT_LEAD=0.15` for counselor and bridge: offline, true fires led by 0.2-0.4; the two false fires led by
  0.02-0.06 (p9us1 f1133, a field shot) and 0.116 (brlc3, the boat; the bridge shot was a single saved frame there).
  Boat: the default lead, VG6_SHOT_FRAMES=12.
- Offline check before a run: `python harness/shot_trigger.py x ext/shots/vg6_<run> ext/vg6_<run>.log --scene counselor
  --lead 0.15 --ref video:940-1240 --replay`. On 14 user-save runs (brlc1-5, p9*, prt6us*, stma1): counselor 14/14 on the
  frontal close-up; bridge 13/14 (brlc3 missed, then fired late on the closing boat-with-bridge shot, hence the STOP_AT).
- Trigger latency fix (11-30): shot_trigger.py slept 0.3 s before reading EVERY saved frame. Frames arrive every ~0.3 s,
  so it fell behind (go 5 s late, gs2_counsel take 1 caught the next shot). Now it sleeps only for files younger
  than 0.3 s and polls every 0.25 s (was 1 s): the go file landed 0.3 s after the trigger frame in gs2_bridge1 and gs2_counsel21.
- Queue (one recording per run; launcher switches as in the brlc job line, plus):
  `VG6_SAVE=$H/ref/save_user_1128 VG6_PRIO=2 VG6_SECS=600 bash vg6_try.sh <sha> gs2_<name> 1 <launcher switches>
  VICTORY_CAPTURE_WORLD_EVERY=8 VG6_SHOT_REF=video:940-1240 VG6_STALL_MIN=600 VICTORY_RECORD=%USERPROFILE%/gta/ext/rec/gs2_<name>
  VG6_SHOT_SCENE=<counselor|bridge|boat> VG6_SHOT_FRAMES=<2|2|12> [VG6_SHOT_LEAD=0.15] VG6_STOP_AT=<f3000|f4400|f5400>`.
  Look at capture-1/frame-0.png (the shot is 2-4 s; a late go misses it).
- After recording: `tools/gs_prep.sh <frames>` as an exclusive runq job (listing with the cgbase gate exe, golden_cuts
  --min and full, control.txt FinalGather 2dc364df5d3278b8), write golden.txt (commit, trigger, size, notes), then
  `RG_FRAMES="gs2_counsel gs2_bridge gs2_boat" bash replay_gate.sh queue <sha> --save` (first baseline + 2 A/A -> aa/mask.json).
  The plain gate on the recording commit itself replays into the baseline's own run dir: use a later candidate for a real verdict.
- Capture notes (new against the gs2 set): `ClearUnorderedAccessViewFloat` is not recorded (not called by our code: most
  likely DLSS/Streamline); gs2_bridge also has 12 CreateReservedResource + 4 UpdateTileMappings not recorded (tiled
  resources: watch the first replay for missing contents or a device loss). Disk: C: 73 GB free at 17:25.
