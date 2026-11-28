#!/bin/bash
# ONE replay of a CGBJ record on WARP (the software adapter: no TDR risk to the desktop card), with the debug
# layer and GPU-based validation, capped at 30 min (port lane, 2026-11-26; lead-approved). Names the load step
# and command where recp's card replays lost the device (cgbase 5889099+: step lines, removal report on failure).
# Run it only as an EXCLUSIVE runq job (WARP takes every core; the capture needs ~13 GB of RAM).
#   usage: bash harness/rec_warp.sh <record dir> <out dir>
REC=$1; OUT=$2; EXE=$HOME/gta/ext/vg6-cg/target/diag/victory.exe
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
mkdir -p "$OUT"
s=$(date +%s)
VICTORY_REPLAY_WARP=1 VICTORY_REPLAY_GBV=1 timeout 1800 "$EXE" replay "$REC" --loops 1 --debug-layer > "$OUT/warp.txt" 2>&1
rc=$?
echo "warp rc=$rc took $(( $(date +%s) - s )) s$( [ $rc = 124 ] && echo ' (30-min cap)')" | tee -a "$OUT/steps.txt"
grep -E "^replay: |removed reason|debug layer|page fault|stopped at op|Error" "$OUT/warp.txt" | head -40
