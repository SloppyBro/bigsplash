#!/bin/bash
# Token-free soak: repeated 600 s runs of integration (wt-boot) with the menu script; one smoke line each
# -> harness/smoke_history.txt (label SOAK). Stops after N runs or when harness/soak.stop exists.
N=${1:-12}
S="t=35:A,t=41:A,t=47:A,t=53:A,t=59:A,t=65:A,t=71:A,t=77:A,t=83:A,t=89:down,t=91:down,t=93:A,t=99:A,t=105:A"
for i in $(seq 1 $N); do
  [ -f $HOME/gta/harness/soak.stop ] && break
  LEONIDA_TITLE_HEAP_SYNC=1 LEONIDA_GRAPHICS_ROOT_LAYOUT=console LEONIDA_FRAME_PACING=auto \
  LEONIDA_BCPACK_HISTORY='%USERPROFILE%\gta\bcpack_history_all' LEONIDA_BCPACK_LENIENT=1 \
  LEONIDA_INPUT_SCRIPT="$S" GAMELOCK_HEAVY=1 \
    bash $HOME/gta/harness/smoke.sh wt-boot 600 "SOAK $i integration $(git -C $HOME/gta/wt-boot rev-parse --short HEAD)" >/dev/null 2>&1
  sleep 20
done
echo "$(date +%H:%M) soak done ($i runs)" >> $HOME/gta/harness/smoke_history.txt
