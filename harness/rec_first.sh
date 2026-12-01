#!/bin/bash
# First consumer of a CGBJ record (port lane, 2026-11-26): rec2shot (listing, flow, timing, end pictures) and look's
# purple-tint pixel trace (note 1640,660 + backups 1600,720 / 1720,840 + control 1500,250 of a 1920x1080 picture),
# each step timed. Runs the replay on the PC card alone: under gamelock --heavy with GAMELOCK_EXCLUSIVE=1.
#   usage: bash harness/rec_first.sh <record dir> <out dir>
REC=$1; OUT=$2; H=$HOME/gta/harness; EXE=$HOME/gta/ext/vg6-cg/target/diag/victory.exe
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'   # the title's paths (--retranslate looks for containers there)
mkdir -p "$OUT/trace"
t() { local s=$(date +%s); "$@"; echo "step rc=$? took $(( $(date +%s) - s )) s: $*" | tee -a "$OUT/steps.txt"; }
CUTS=end; [ -f "$REC/cuts.txt" ] && CUTS="$(tr -d ' 

' < "$REC/cuts.txt"),end"   # the frame's pass-group cuts (golden_cuts.py)
t python $H/rec2shot.py "$REC" "$OUT" --cuts "$CUTS"
for p in 1640,660 1600,720 1720,840 1500,250; do
  t "$EXE" replay "$REC" --pixel "$p" --of 1920x1080 > "$OUT/trace/pixel_${p/,/_}.txt" 2>&1
done

# The retranslate check (cgbase b7e8c8e+): the run's settings, every program compared with the recording's DXIL.
t "$EXE" replay "$REC" --retranslate "$OUT/retranslated" > "$OUT/retranslate.txt" 2>&1
