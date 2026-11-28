#!/bin/bash
# OWNER: port. Card attempt 2 of 2 (lead, 2026-11-26): build cgbase <ref> (with b072b15, CREATE_NOT_RESIDENT dropped)
# at full speed, then recp's LOAD only on the card (cardrep1's command); if the load passes, the full frame once, in
# the same job. Breadcrumbs + debug layer; the adapter is the first replay line. Exclusive runq job only. No retries.
#   usage: bash harness/rec_card2.sh <ref>
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-cg; OUT=$HOME/gta/ext/records/recp/card2
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
mkdir -p $OUT
cd $W && git checkout -q --detach "$1" && git log --oneline -1 | tee $OUT/build.txt
git merge-base --is-ancestor b072b15 HEAD || { echo "card2: $1 lacks b072b15"; exit 2; }
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo build --profile diag -p victory --features diagnostics >> $OUT/build.txt 2>&1 || { echo "card2: build failed"; exit 2; }
EXE=$W/target/diag/victory.exe; REC=%USERPROFILE%/gta/ext/records/recp
s=$(date +%s)
timeout 600 "$EXE" replay $REC --loops 1 --until 0:0 --breadcrumbs --debug-layer > $OUT/load.txt 2>&1
rc=$?; echo "load rc=$rc took $(( $(date +%s) - s )) s" | tee -a $OUT/steps.txt
grep -E "^replay: |removed reason|debug layer|page fault|inside|stopped at op|Error" $OUT/load.txt | head -30
[ $rc = 0 ] || { echo "card2: the load failed again; stopping (no further attempts)"; exit 1; }
s=$(date +%s)
VICTORY_REPLAY_STAMPS=$OUT/cmd_ms.tsv timeout 900 "$EXE" replay $REC --loops 1 --breadcrumbs --timing detailed > $OUT/frame.txt 2>&1
rc=$?; echo "frame rc=$rc took $(( $(date +%s) - s )) s" | tee -a $OUT/steps.txt
grep -E "^replay: |removed reason|debug layer|page fault|inside|stopped at op|Error|frame|ms" $OUT/frame.txt | head -30
