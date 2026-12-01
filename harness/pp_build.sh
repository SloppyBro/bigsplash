#!/bin/bash
# OWNER: port. Exclusive runq job: build local/cg-pp (peppa ports, CGBASE_PLAN U24) diag in ext/vg6-pp at full
# speed, then the victory-gpu lib tests (Windows only: the crate does not test on Linux).
#   usage: bash harness/pp_build.sh
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-pp; L=$H/test_out/port_pp_build.log
cd $W && git log --oneline -1
s=$(date +%s)
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo build --profile diag -p victory --features diagnostics > $L 2>&1 || { echo "build FAILED: $(grep -m5 '^error' $L)"; exit 1; }
echo "built in $(( $(date +%s) - s )) s"
BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo test --profile diag -p victory-gpu --features diagnostics --lib > $H/test_out/port_pp_test.log 2>&1; echo "tests rc=$?"
grep -E "^test result|FAILED|panicked" $H/test_out/port_pp_test.log | head -10
