#!/bin/bash
# lab_cardtests.sh <name>=<exe>|<test filters> ... (lab 2026-11-28): victory-shader host test exes on the PC card, as
# one short exclusive runq job (gamelock --heavy, GAMELOCK_EXCLUSIVE=1: no game or replay beside it). The laptop's
# Wine/vkd3d gives no SM 6.6 device for these tests. Each exe runs its filters with --nocapture, --test-threads 1,
# VICTORY_TEST_CARD=1; logs to harness/test_out/cardtests/<name>.log, summary (test lines, panics) to summary.txt.
#   queue: bash harness/runq.sh add -p 2 lab-cardtests bash harness/lab_cardtests.sh "uppicks-wt=<exe>|<filters>" ...
{ # whole body parsed before it runs
H=$HOME/gta/harness; O=$H/test_out/cardtests; mkdir -p "$O"
run_all() {
  : > "$O/summary.txt"
  for job in "$@"; do
    name=${job%%=*}; rest=${job#*=}; exe=${rest%%|*}; filt=${rest#*|}
    VICTORY_TEST_CARD=1 timeout 600 "$exe" $filt --nocapture --test-threads 1 > "$O/$name.log" 2>&1; rc=$?
    { echo "== $name rc=$rc ($filt)"; grep -E '^test |test result|panicked|SM 6|no .*device' "$O/$name.log" | head -60; } >> "$O/summary.txt"
  done
  echo done >> "$O/summary.txt"
}
export -f run_all; export O
GAMELOCK_EXCLUSIVE=1 bash "$H/gamelock.sh" --heavy bash -c 'run_all "$@"' run_all "$@"
}; exit
