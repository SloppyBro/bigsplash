#!/bin/bash
# Host-trace benchmark (drops lane): replays a recorded host trace through the layer's submission code, on the card,
# with the shipping switch set. Exclusive runq job only (uses the card and many cores).
#   usage: bash harness/hostbench.sh <trace dir> <out file> [extra VAR=value ...]
# Runs in ext/vg6-cgres (local/cg-resident); the test binary is built there first (Idle priority, -j 2).
T=${1:?trace dir}; OUT=${2:?out file}; shift 2
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-cgres
ENVS=$(grep -v CACHE_DIR $H/ref/cgbase_env.txt | tr '\n' ' ')
cd $W || exit 2
echo "hostbench $(git log --oneline -1 | cut -c1-60) trace=$T extra=$*" > "$OUT"
env $ENVS "$@" VICTORY_HOST_BENCH="$T" cargo test --release --features diagnostics -p victory-gpu --lib --target-dir "$W/target" -j 2 hostbench -- --ignored --nocapture >> "$OUT" 2>&1
echo "hostbench rc=$?" >> "$OUT"
grep -E "hostbench:" "$OUT" | tail -3
