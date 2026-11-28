#!/bin/bash
# warp1 (lead, 2026-11-26): build cgbase f5ced26's diag exe at full speed in ext/vg6-cg, then ONE WARP replay of recp
# (rec_warp.sh: WARP + debug layer + GBV, 30-min cap). Runs as an exclusive runq job (no game beside it).
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-cg; OUT=$HOME/gta/ext/records/recp/warp
mkdir -p $OUT
cd $W && git checkout -q --detach f5ced26 && git log --oneline -1 | tee $OUT/build.txt
s=$(date +%s)
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo build --profile diag -p victory --features diagnostics >> $OUT/build.txt 2>&1 || { echo "warp1: build failed (see $OUT/build.txt)"; exit 2; }
echo "warp1: built in $(( $(date +%s) - s )) s" | tee -a $OUT/steps.txt
bash $H/rec_warp.sh %USERPROFILE%/gta/ext/records/recp %USERPROFILE%/gta/ext/records/recp/warp
