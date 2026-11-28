#!/bin/bash
# OWNER: port. Exclusive runq job: build cgbase <ref> diag in ext/vg6-cg (the replay exe) at full speed, then
# `replay --listing` of a golden to place its MISSING lists (f83892e3+).
#   usage: bash harness/rec_missing.sh <ref> <golden dir name under ext/rec>
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-cg; G=$HOME/gta/ext/rec/$2
cd $W && git checkout -q --detach "$1" && git log --oneline -1
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo build --profile diag -p victory --features diagnostics > $H/test_out/port_recmiss_build.log 2>&1 || { echo "build failed: $(grep -m3 '^error' $H/test_out/port_recmiss_build.log)"; exit 1; }
./target/diag/victory.exe replay "%USERPROFILE%/gta/ext/rec/$2" --listing 0..999999 > $G/out/listing2.txt 2>&1
echo "listing rc=$?"; grep "MISSING" $G/out/listing2.txt
