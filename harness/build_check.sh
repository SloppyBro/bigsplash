#!/bin/bash
# OWNER: port. Exclusive runq job: build cgbase <ref> diag in ext/vg6-cg at full speed (no game beside), then
# `replay recp --check-contents` (a device only for footprint queries; no card work).
#   usage: bash harness/build_check.sh <ref>
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-cg; OUT=$HOME/gta/ext/records/recp
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
cd $W && git checkout -q --detach "$1" && git log --oneline -1
s=$(date +%s)
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo build --profile diag -p victory --features diagnostics > $H/test_out/port_build_check.log 2>&1 || { echo "build failed: $(grep -m3 '^error' $H/test_out/port_build_check.log)"; exit 2; }
echo "built $1 in $(( $(date +%s) - s )) s"
./target/diag/victory.exe replay %USERPROFILE%/gta/ext/records/recp --check-contents > $OUT/check_contents.txt 2>&1
echo "check-contents rc=$?"; tail -1 $OUT/check_contents.txt; head -5 $OUT/check_contents.txt
