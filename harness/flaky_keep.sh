#!/bin/bash
# OWNER: port. runq job: the keep_targets test 5x on cg-pp (ext/vg6-pp) and on cgbase (ext/vg6-cgmerge): flaky or new?
H=$HOME/gta/harness; T=draw::keep_targets_tests::render_and_depth_targets_stay_alive_until_list_reset
for W in $HOME/gta/ext/vg6-pp $HOME/gta/ext/vg6-cgmerge; do
  cd $W; ok=0; bad=0
  BUILDLOCK_PRIO=0 bash $H/buildlock.sh cargo test --profile diag -p victory-gpu --features diagnostics --lib --no-run > $H/test_out/port_flaky_build.log 2>&1 || { echo "$W: build failed"; continue; }
  for i in 1 2 3 4 5; do
    if cargo test --profile diag -p victory-gpu --features diagnostics --lib -- --exact $T > $H/test_out/port_flaky_run.log 2>&1; then ok=$((ok+1)); else bad=$((bad+1)); fi
  done
  echo "$(basename $W) $(git log --oneline -1 | cut -c1-9): $ok ok, $bad failed"
done
