#!/bin/bash
# OWNER: port. Exclusive runq job: gs2_cell per-cut pictures (cuts_full + end) for the "too few colours" band trace.
#   usage: bash harness/band_trace.sh <golden> <out>
H=$HOME/gta/harness; G=$HOME/gta/ext/rec/$1
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
python $H/rec2shot.py $G/capture-1 "$2" --cuts "$(tr -d '\r\n' < $G/cuts_full.txt),end" --width 960 --least 65536 --no-timing --no-flow > "$2.log" 2>&1
echo "rc=$? $(ls "$2"/images 2>/dev/null | wc -l) pictures"
