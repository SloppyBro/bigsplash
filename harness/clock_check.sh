#!/bin/bash
# OWNER: port. Exclusive runq job: build cgbase <ref> diag at full speed in ext/vg6-cg, run the title clock's unit tests
# (victory-gpu title_clock, victory-hle clock + registry + the kernel lookup test).   usage: clock_check.sh <ref>
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-cg; OUT=$H/test_out/clock_check.txt
cd $W && git checkout -q --detach "$1" && git log --oneline -1 | tee $OUT
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo build --profile diag -p victory --features diagnostics >> $OUT 2>&1 || { echo "build failed"; grep -m5 "^error" -A5 $OUT; exit 2; }
echo "diag build ok"
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo test --profile diag -p victory-gpu --features diagnostics --lib title_clock >> $OUT 2>&1; echo "gpu title_clock tests rc=$?"
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo test --profile diag -p victory-hle --features diagnostics --lib -- clock registry host_lookups_by_name >> $OUT 2>&1; echo "hle tests rc=$?"
grep -E "^test |test result" $OUT | tail -12
