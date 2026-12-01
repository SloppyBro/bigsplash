#!/bin/bash
# Combined run with a target dump ~5 s after the R* logo: LEONIDA_DUMP_TARGETS=file:<trigger> starts the dump once the
# trigger exists; screen_watch.py creates it WATCH_AFTER (20) s after the newest present dump matches WATCH_CP (intro_movie).
#   usage: combined_dump.sh [seconds=240] [label] (extra env passes through; exclusive, --heavy)
set -u
H=$HOME/gta/harness; T=${1:-240}; LABEL=${2:-combined + target dump after R* logo}
W=$H/test_out/combined_$(date +%m%d_%H%M%S); mkdir -p "$W"
TRIG=$(cygpath -w "$W/dump_now"); SHOT=$(cygpath -w "$W/live.png"); rm -f "$W/dump_now"
A=""; for t in $(seq 2 4 122); do A="$A${A:+,}u=$t:A:300"; done
python "$H/screen_watch.py" --newest "$(cygpath -m "$H")/test_out/checkpoints/wt-boot_*/frames/*.bmp" ${WATCH_CP:-intro_movie} --after ${WATCH_AFTER:-20} --touch "$TRIG" --timeout 7200 --stop-file "$W/ended" > "$W/watch.log" 2>&1 &
WATCH=$!
env CP_SCRIPT="$A" CP_EVERY=10 LEONIDA_XG_CONSOLE_DEFAULTS=1 LEONIDA_WATCHDOG=5 LEONIDA_THREAD_DUMP_AT_S=150 LEONIDA_THREAD_DUMP_COUNT=3 \
  LEONIDA_DUMP_TARGETS="file:$TRIG" LEONIDA_LIVE_SHOT="$SHOT" LEONIDA_LIVE_SHOT_EVERY=10 \
  GAMELOCK_HEAVY=1 GAMELOCK_EXCLUSIVE=1 GAMELOCK_PRIO=1 bash $H/checkpoints.sh wt-boot "$T" "$LABEL" > "$W/cp.log" 2>&1
touch "$W/ended"; wait $WATCH 2>/dev/null
echo "watch: $(cat "$W/watch.log")"; tail -1 $H/smoke_history.txt
