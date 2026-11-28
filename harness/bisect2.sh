#!/bin/bash
# Token-free bisect of the 10:30 integration regression (Barrier Close failures / 'pipeline from another device' / stall)
# in wt-routing (detached). One 150 s A-press run per commit; summary -> harness/bisect2_results.txt
W=$HOME/gta/wt-routing; OUT=$HOME/gta/harness/bisect2_results.txt
S="t=35:A,t=41:A,t=47:A,t=53:A,t=59:A,t=65:A,t=71:A,t=77:A,t=83:A,t=89:A"
for c in "$@"; do
  git -C $W checkout -q --detach "$c" || { echo "$c checkout failed" >> $OUT; continue; }
  LEONIDA_TITLE_HEAP_SYNC=1 LEONIDA_GRAPHICS_ROOT_LAYOUT=console LEONIDA_FRAME_PACING=auto LEONIDA_INPUT_SCRIPT="$S" GAMELOCK_HEAVY=1 \
    bash $HOME/gta/harness/smoke.sh wt-routing 150 "BISECT2 $c" > /dev/null 2>&1
  d=$(ls -td $HOME/gta/smoke_runs/wt-routing_* | head -1)
  echo "$(date +%H:%M) $c closefail=$(grep -c 'Close failed' $d/rt.log 2>/dev/null) otherdev=$(grep -c 'another device' $d/rt.log 2>/dev/null) unsupported=$(grep -c 'nothing was submitted' $d/rt.log 2>/dev/null) | $(tail -1 $HOME/gta/harness/smoke_history.txt | cut -c1-150)" >> $OUT
done
echo "$(date +%H:%M) bisect2 done" >> $OUT
