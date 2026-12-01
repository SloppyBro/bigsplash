#!/bin/bash
# lab_retime.sh <run name> ... (lab 2026-11-28, lead): re-time finished gate runs with an interleaved baseline replay,
# as replay_gate.sh now does inside every gate (base_timing). Per frame of RG_FRAMES (default gs2_intro gs2_water
# gs2_window; gs2_cell is memory-bound, its timing not judged) and per run: one timing replay of the BASELINE shaders
# (-> runs/<run>.basenow) then one of the run's own shaders (-> runs/<run>/timing.tsv; the gate's original kept as
# timing.gate.tsv), both with the run's own replay tool (runs/<run>/tool.txt), debug layer on as in the gate.
# Exclusive on the card (gamelock --heavy). Queue: bash harness/runq.sh add -p 2 lab-retime bash harness/lab_retime.sh <runs>
{ # whole body parsed before it runs
H=$HOME/gta/harness; GOLD=$HOME/gta/ext/rec; GX=$HOME/gta/ext/records/gate_exe
retime() {
  local f run tool B9 R
  for f in ${RG_FRAMES:-gs2_intro gs2_water gs2_window}; do
    B9=$(cut -c1-9 "$GOLD/$f/baseline.txt")
    for run in "$@"; do
      R=$GOLD/$f/runs/$run; [ -d "$R" ] || { echo "$f $run: no run"; continue; }
      tool=$GX/$(cat "$R/tool.txt")/victory.exe; [ -x "$tool" ] || { echo "$f $run: no tool $tool"; continue; }
      mkdir -p "$R.basenow"; echo "$B9" > "$R.basenow/baseline.txt"; cat "$R/tool.txt" > "$R.basenow/tool.txt"
      VICTORY_REPLAY_STAMPS="$(cygpath -m "$R.basenow")/timing.tsv" "$tool" replay "$GOLD/$f/capture-1" \
          --shaders "$GOLD/$f/shaders/$B9" --debug-layer --timing detailed --loops 5 > "$R.basenow/timing.txt" 2>&1
      [ -f "$R/timing.gate.tsv" ] || cp "$R/timing.tsv" "$R/timing.gate.tsv"
      VICTORY_REPLAY_STAMPS="$(cygpath -m "$R")/timing.now.tsv" "$tool" replay "$GOLD/$f/capture-1" \
          --shaders "$GOLD/$f/shaders/$run" --debug-layer --timing detailed --loops 5 > "$R/timing.now.txt" 2>&1
      [ -s "$R/timing.now.tsv" ] && cp "$R/timing.now.tsv" "$R/timing.tsv"
      ms() { awk -F'\t' 'NR>1 && NF>=5 {s+=$5} END{printf "%.2f", s}' "$1"; }
      echo "$f $run: gate $(ms "$R/timing.gate.tsv") now $(ms "$R/timing.tsv") baseline-now $(ms "$R.basenow/timing.tsv") (tool $(cat "$R/tool.txt"))"
    done
  done
}
export -f retime; export GOLD GX
GAMELOCK_EXCLUSIVE=1 bash "$H/gamelock.sh" --heavy bash -c 'retime "$@"' retime "$@" | tee "$H/test_out/lab_retime.txt"
}; exit
