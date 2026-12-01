#!/bin/bash
# OWNER: port. After the 11-27 23:23 pause: requeue port's parked runs and the next ones, in order.
H=$HOME/gta/harness; E=%USERPROFILE%/gta/ext; T=$HOME/AppData/Local/Temp/claude
cd $H
q() { local name=$1; shift; (nohup "$@" > $T/resume_$name.txt 2>&1 &); sleep 2; head -1 $T/resume_$name.txt; }
KEYS=8:Enter,10:Enter,12:Enter,14:Enter,16:Enter,18:Enter,20:Enter,22:Enter,24:Enter,26:Enter,28:Enter,30:Enter,32:Enter,34:Enter,36:Enter,38:Enter,40:Enter,w230+0.8:RS_LEFT,w231.5+1.5:LS_DOWN
# 1. the next play build: smoke start of cgbase + local/dlss with the launcher's DLSS SR (lead 11-27)
q psmoke_next bash $H/play_smoke.sh local/play-next VICTORY_DLSS=quality
# 2. the cube-array fix: smoke + the debug-layer pair
q psmoke_cube bash $H/play_smoke.sh local/cg-cubearray-rb
q dbgbase env VG6_PRIO=2 VG6_SECS=200 VG6_PREFLIGHT=warn bash $H/vg6_try.sh 52db27aa dbgbase 1 VICTORY_D3D12_DEBUG=1
q dbgcube env VG6_PRIO=2 VG6_SECS=200 VG6_PREFLIGHT=warn bash $H/vg6_try.sh 86b7b9da dbgcube 1 VICTORY_D3D12_DEBUG=1
# 3. the latch watch: 2 runs of the play config (look's keys) with the slot watch across the transition
# (lead 11-27 design): 09082fe5 + hook x2 on the now-warm cache, then the tip + hook x2
for i in 1 2; do
  q latchold$i env VG6_PRIO=2 VG6_PREFLIGHT=warn VG6_KEYS=$KEYS bash $H/vg6_try.sh local/play-slotwatch latchold$i 1 VICTORY_SLOT_WATCH=6318f669e4f17d65:1700:16:40
done
for i in 1 2; do
  q latchw$i env VG6_PRIO=2 VG6_PREFLIGHT=warn VG6_KEYS=$KEYS bash $H/vg6_try.sh local/cg-slotwatch latchw$i 1 VICTORY_SLOT_WATCH=6318f669e4f17d65:1700:16:40
done
# 4. the last golden
q gs2_window env VG6_PRIO=2 VG6_PREFLIGHT=warn bash $H/vg6_try.sh 609331b5 gs2_window 1 VICTORY_RECORD=$E/rec/gs2_window VICTORY_CAPSULE=$E/caps/gs2_window VICTORY_CAPSULE_ALSO=compute VICTORY_CAPSULE_AFTER=0 VICTORY_CAPSULE_FRAMES=8 VICTORY_CAPSULE_MAX_GB=4 VICTORY_SHOT=$E/caps/gs2_window_take VG6_SHOT_SCENE=window VG6_SHOT_FRAMES=10 VICTORY_CAPTURE_WORLD_EVERY=8 VICTORY_CAPSULE_WHEN=file:$E/caps/gs2_window_take/take VICTORY_TITLE_WATCHDOG=0 VG6_UNTIL=capture VG6_STALL=900 VG6_STALL_MIN=900 VG6_ANCHOR=0 VG6_MAX_FRAME=9000 "VG6_RUN_ARGS=--console series-s"
