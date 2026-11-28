#!/bin/bash
# Token-free bisect of the exe+0x13360a3 crash rate across integration commits, in wt-triage (detached HEAD).
# usage: bisect.sh <runs-per-commit> <seconds> <commit>...   results -> harness/bisect_results.txt
N=$1; T=$2; shift 2
W=$HOME/gta/wt-triage; OUT=$HOME/gta/harness/bisect_results.txt
ORIG=$(git -C $W rev-parse --abbrev-ref HEAD)
for c in "$@"; do
  git -C $W checkout -q --detach "$c" || { echo "$(date +%H:%M) $c checkout failed" >> $OUT; continue; }
  for i in $(seq 1 $N); do
    LEONIDA_TITLE_HEAP_SYNC=1 LEONIDA_GRAPHICS_ROOT_LAYOUT=console \
      bash $HOME/gta/harness/smoke.sh wt-triage "$T" "BISECT $c run$i" 2>&1 | tail -1 >> $OUT
  done
done
git -C $W checkout -q "$ORIG"
echo "$(date +%H:%M) bisect done" >> $OUT
