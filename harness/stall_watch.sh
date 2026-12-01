#!/bin/bash
# Token-free watchdog: exits (waking the lead) only when the run slot looks stuck:
#  - jobs queued but no game running and no EXCLUSIVE for 5 min, or
#  - one victory.exe alive for more than 15 min (a run lasts at most ~8 min incl. warm-up).
cd $HOME/gta/harness; idle=0
while :; do
  q=$(ls .runq/*.job 2>/dev/null | wc -l)
  if [ "$q" -gt 0 ] && [ ! -f .slots/EXCLUSIVE ] && ! tasklist 2>/dev/null | grep -qi "^victory.exe"; then idle=$((idle+1)); else idle=0; fi
  [ $idle -ge 10 ] && { echo "IDLE slot 5 min, $q queued, $(date +%H:%M)"; exit 0; }
  age=$(powershell -NoProfile -Command "\$p=Get-Process victory -EA SilentlyContinue|Select -First 1; if(\$p){[int]((Get-Date)-\$p.StartTime).TotalMinutes}else{0}" 2>/dev/null | tr -d '\r')
  [ "${age:-0}" -gt 15 ] && { echo "STUCK victory.exe alive ${age} min at $(date +%H:%M)"; exit 0; }
  sleep 30
done
