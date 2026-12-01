#!/bin/bash
# Stall detector: every 5 min, if no game process is running while tickets/waiters exist, or no game run has
# started for 20 min, print an ALERT line (the lead's background task surfaces it).
H=$HOME/gta/harness
while :; do
  sleep 300
  RUN=$(tasklist 2>/dev/null | grep -ciE "^(gta6rt|victory).exe")
  [ "$RUN" -gt 0 ] && { date +%s > $H/.last_run_seen; continue; }
  LAST=$(cat $H/.last_run_seen 2>/dev/null || date +%s); IDLE=$(( ($(date +%s)-LAST)/60 ))
  Q=$(ls $H/.slots/heavy_q 2>/dev/null | wc -l); W=$(ps -ef | grep -c "[g]amelock.sh")
  if [ "$IDLE" -ge 20 ] || { [ "$W" -gt 0 ] && [ "$IDLE" -ge 10 ]; }; then
    echo "ALERT $(date +%H:%M): no game running for ${IDLE} min; gamelock waiters=$W tickets=$Q pause=$([ -f $H/.slots/PAUSE ] && echo yes || echo no)"; exit 0
  fi
done
