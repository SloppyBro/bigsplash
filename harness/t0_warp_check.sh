#!/bin/bash
# T0 check (port lane, 2026-11-26): do drops' three WARP test failures on cgbase d5d1efd exist on <ref>?
#   usage: bash harness/t0_warp_check.sh <ref> [test ...]
# Builds the victory-gpu lib tests of <ref> in ext/vg6-cg (detached checkout; release + diagnostics, as drops ran them),
# at Idle priority with -j 2, and runs the named tests on WARP one thread at a time, also at Idle.
# Output: harness/test_out/t0_warp_<ref>.txt (last line: "T0 <ref>: <n> failed of <m>: <names>").
REF=$1; shift
TESTS=("$@"); [ ${#TESTS[@]} -eq 0 ] && TESTS=(host_list_budget_starts_empty_at_each_submission warp_batch_charges_every_execution depth_bounds_pipeline_loads_and_filters_draws)
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-cg; OUT=$H/test_out/t0_warp_$REF.txt
cd $W || exit 2
git checkout -q --detach "$REF" || { echo "T0 $REF: checkout failed" | tee $OUT; exit 2; }
echo "T0 $REF: $(git log --oneline -1)" > $OUT
BUILDLOCK_PRIO=9 bash $H/buildlock.sh cmd //c "start /low /b /wait cargo test --release --features diagnostics -p victory-gpu --lib --no-run -j 2" >> $OUT 2>&1 || { echo "T0 $REF: build failed" | tee -a $OUT; exit 2; }
FAILED=()
for t in "${TESTS[@]}"; do
  cmd //c "set VICTORY_D3D12_WARP=1&& start /low /b /wait cargo test --release --features diagnostics -p victory-gpu --lib -j 2 -- --test-threads=1 $t" > $OUT.$t 2>&1
  if grep -q "test result: ok. 1 passed" $OUT.$t; then echo "  pass $t" >> $OUT
  elif grep -q "running 0 tests" $OUT.$t; then echo "  NOT FOUND (path?) $t" >> $OUT; FAILED+=("$t?")
  else echo "  FAIL $t" >> $OUT; FAILED+=("$t"); fi
done
echo "T0 $REF: ${#FAILED[@]} failed of ${#TESTS[@]}: ${FAILED[*]}" | tee -a $OUT
