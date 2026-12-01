#!/bin/bash
# OWNER: vrt. The recorder-to-capsule bridge, check (b) (lead, TECH_PLAN 5.3): replay a recording made beside a
# capsule (VICTORY_RECORD + VICTORY_CAPSULE in one run) with `victory replay --capsule` on a copy of that capsule,
# so the replay's before/after states of the tagged dispatches land beside the live ones; then compare the two.
# Exclusive runq job only (the replay holds the card).
#   usage: bash harness/bridge_run.sh <victory.exe> <recording dir> <capsule dir> <out dir>
set -u
EXE=$1; REC=$2; CAP=$3; OUT=$4
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
mkdir -p "$OUT"
# Disk guard: the bridge stores at most VICTORY_BRIDGE_MAX_GB (default 20) of blobs; refuse to start unless that
# plus 15 GB is free on the output's drive.
CAP_GB=${VICTORY_BRIDGE_MAX_GB:-20}; FREE_GB=$(df -BG --output=avail "$OUT" | tail -1 | tr -dc 0-9)
[ "$FREE_GB" -ge $((CAP_GB + 15)) ] || { echo "bridge: only ${FREE_GB} GB free, need $((CAP_GB + 15)) (VICTORY_BRIDGE_MAX_GB=$CAP_GB + 15)"; exit 2; }
export VICTORY_BRIDGE_MAX_GB=$CAP_GB
rm -rf "$OUT/capsule" && cp -r "$CAP" "$OUT/capsule" || { echo "bridge: copying the capsule failed"; exit 2; }
s=$(date +%s)
timeout "${BRIDGE_TIMEOUT:-1200}" "$EXE" replay "$REC" --loops 1 --breadcrumbs --capsule "$(cygpath -w "$OUT/capsule")" > "$OUT/replay.txt" 2>&1
rc=$?; echo "bridge replay rc=$rc took $(( $(date +%s) - s )) s" | tee "$OUT/steps.txt"
grep -E "^replay: |bridge|tagged|removed reason|page fault|stopped at op|Error" "$OUT/replay.txt" | head -40
exit $rc
