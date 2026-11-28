#!/bin/bash
# OWNER: port. Exclusive runq job: build cgbase <ref> at full speed, then replay gs_window 3 loops with timing:
# does the frame now fit the card's budget (restore copies in PC memory, 1d7a50f)?   usage: masters_check.sh <ref>
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-cg; OUT=$HOME/gta/ext/rec/gs_window/masters_check
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
mkdir -p $OUT; cd $W && git checkout -q --detach "$1" && git log --oneline -1
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo build --profile diag -p victory --features diagnostics > $OUT/build.txt 2>&1 || { echo "build failed"; exit 2; }
timeout 900 ./target/diag/victory.exe replay %USERPROFILE%/gta/ext/rec/gs_window --loops 3 --timing detailed > $OUT/timing.txt 2>&1
echo "replay rc=$?"; grep -E "^replay: adapter|ms on the card|loops, ms|of the card's memory used|copies of what the frame changes|Error" $OUT/timing.txt | cut -c1-200
