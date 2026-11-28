#!/bin/bash
# The user plays the play build; we record their input, frames and saves for later study (M4 progression, look QA).
# Output: ext/playrec/<stamp>/ (input.log, frames/, saves_before/, saves_after/, run.log). Started by the lead.
H=$HOME/gta/harness; E=$HOME/gta/ext; S=$(date +%Y%m%d_%H%M); O=$E/playrec/$S; mkdir -p $O/frames
D=$E/victory_vg6/data; cp -r "$D" $O/saves_before 2>/dev/null
export VICTORY_INPUT_LOG="$(cygpath -w $O/input.log)"
export VICTORY_CAPTURE="$(cygpath -w $O/frames)"
export VICTORY_CAPTURE_FRAMES=$(seq -s, 600 60 200000)
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml' VICTORY_KEYS= VICTORY_RELAY=2 GAMELOCK_PRIO=0
echo "$S user session start $(git -C $E/victory-gta6 rev-parse --short local/play)" >> $H/playrec_history.txt
bash $H/play_vg6.sh > $O/run.log 2>&1
cp -r "$D" $O/saves_after 2>/dev/null
echo "$(date +%Y%m%d_%H%M) user session end -> $O" >> $H/playrec_history.txt
