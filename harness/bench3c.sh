#!/bin/bash
# Benchmark pass 3 (lead 12-01, user: "run the proper way they suggest"): Foxhound with its launcher's full switch set
# (launcher\Launcher.cs Base + the start script's set), VIctory-NVIDIA through its `play` command (its default set).
# Series X, 2560x1440 output, DLSS Quality, FG off, RT off and on; same save copy and key script as pass 2.
# Timing: 300 one-second samples starting when the window title first shows fps (excludes each build's preparation).
G=$HOME/gta; H=$G/harness; R=$G/ext/VIctory/target/release; U=$G/ext/up; B=$U/bench
GAME='%USERPROFILE%\gta\ext\victory_game\game_scarlett_master.exe'; GAMEDIR='%USERPROFILE%\gta\ext\victory_game'
SL='%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64'
LOG=$B/bench.log
until grep -q 'bench3 done' $LOG; do sleep 20; done
echo "== bench3c (proper way) $(date +%H:%M)" | tee -a $LOG
KEYS=$(tr -d ' \r\n' < $H/ref/vg6_keys.txt | tr ',' '\n' | grep -v '^w' | paste -sd, -)

fresh() { for v in $(env | grep -oE '^VICTORY_[A-Z0-9_]+'); do unset $v; done
  rm -rf $B/$1.data; mkdir -p $B/$1.data; cp -r $H/ref/save_user_1128/7952987A $B/$1.data/; cygpath -w $B/$1.data; }

env_fox() {  # Launcher.cs Base (1 Dec) + DLSS quality + 1440p
  export VICTORY_THIN=1 VICTORY_JOIN_PARTS=8 VICTORY_RELAY=2 VICTORY_RELAY_COPY=1 VICTORY_WIDE_BACK=1 \
    VICTORY_CARD_REHASH_RUNS=1 VICTORY_JOIN_COPIES=1 VICTORY_CARD_STEPS=2 VICTORY_CARD_AWAKE=1 VICTORY_CARD_BUFFERS_MIN_KB=64 \
    VICTORY_INDIRECT_WINDOW=1 VICTORY_INDIRECT_BATCH=2 VICTORY_UPLOAD_AHEAD=1 VICTORY_SHOW_AFTER=1 VICTORY_MAP_THREADS=1 \
    VICTORY_WC_NO_BACK=1 VICTORY_WC_NO_BACK_MIN_KB=1024 VICTORY_SOFT_VIEWS=copies VICTORY_TEXTURE_POOL=1 VICTORY_RIPE_BLOCKS=0 \
    VICTORY_TEXTURE_NO_WAIT=1 VICTORY_TEXTURE_CATCHUP=0 VICTORY_TEXTURE_STAGE_MS=16 VICTORY_LEVELS_ON_DEMAND=0 \
    VICTORY_PRELUDE_UPLOADS=1 VICTORY_SHOW_NEW_LATER=1 VICTORY_POOL_SMALL=0 VICTORY_TABLED_REREAD=1 VICTORY_QUEUE_HOST_TEXTURES=0 \
    VICTORY_TEXSPK_PASS_MS=8 VICTORY_PASSES_HOT=1 VICTORY_SUBMIT_SPLIT=1 VICTORY_ASK_FIRST=1 VICTORY_OFF_LINE=1 \
    VICTORY_FAULT_UNLOCKED=1 VICTORY_STORE_BESIDE=1 VICTORY_GUARD_HOT=50 VICTORY_HEAP_SYNC_FIRST=1 VICTORY_SYNC_IN_PLACE=1 \
    VICTORY_SPANS_QUICK=1 VICTORY_SYNC_FINE=1 VICTORY_HEAP_SYNC_AT_SUBMIT=1 VICTORY_HELPER_PRIORITY=1 VICTORY_AMBIENT=0.8 \
    VICTORY_AMBIENT_AIR=1.5 VICTORY_AMBIENT_SPECULAR=1 VICTORY_EARLY_DEPTH=1 VICTORY_LEAVE_OUT=02384a60fda6f2d0,731a39171b568298 \
    VICTORY_PIPELINE_BOOK=1 VICTORY_NATIVE_1440P=1 VICTORY_DLSS=1 VICTORY_DLSS_MODE=quality VICTORY_FRAMEGEN=0 \
    VICTORY_STREAMLINE_DIR="$SL" VICTORY_CACHE_DIR="$(cygpath -w $U/foxhound.cache)" VICTORY_KEYS="$KEYS"
  [ "$1" = on ] && export VICTORY_BVH_BUILDER=1
}

run_one() {  # $1 label, $2 workdir, $3.. command args (exe is the firewalled one)
  local label=$1 wd=$2; shift 2
  local csv=$B/$label.titles.csv; : > $csv
  echo "-- $label start $(date +%H:%M:%S)" | tee -a $LOG
  ( cd $wd && exec "$R/victory.exe" "$@" > $B/$label.log 2>&1 ) & local pid=$!
  local t=0 got=0
  while [ $got -lt 300 ] && [ $t -lt 1200 ]; do
    sleep 1; t=$((t+1))
    local title=$(powershell -NoProfile -Command "(Get-Process victory -ErrorAction SilentlyContinue | Where-Object MainWindowTitle | Select-Object -First 1).MainWindowTitle" 2>/dev/null | tr -d '\r')
    if [ $got -gt 0 ] || echo "$title" | grep -q ' fps '; then got=$((got+1)); echo "$got,$title" >> $csv; fi
    kill -0 $pid 2>/dev/null || { echo "   exited early at ${t}s" | tee -a $LOG; break; }
  done
  kill $pid 2>/dev/null; sleep 3
  if ! { [ -f $H/.slots/PLAYING ] && kill -0 "$(head -1 $H/.slots/PLAYING)" 2>/dev/null; }; then taskkill //F //IM victory.exe > /dev/null 2>&1; fi
  wait $pid 2>/dev/null
  echo "-- $label end $(date +%H:%M:%S), $(wc -l < $csv) samples (first fps after $((t-got))s)" | tee -a $LOG
}

# Foxhound: exe in place, its preparation (shaders + pipelines with the full set), then runs.
cp -f $U/foxhound/target/release/victory.exe $R/victory.exe; echo "bench/foxhound_full - release" > $R/victory.ref
D=$(fresh prep_fox); env_fox on
( cd $U/foxhound && VICTORY_HOST_WAVE=32 "$R/victory.exe" shaders "$GAMEDIR" >> $LOG 2>&1; VICTORY_HOST_WAVE=32 "$R/victory.exe" warm >> $LOG 2>&1 )
for rt in off on; do
  D=$(fresh foxfull_$rt); env_fox $rt; export VICTORY_DATA_DIR="$D"
  run_one foxfull_$rt $U/foxhound run "$GAME" --execute --console series-x
done

# VIctory-NVIDIA through `play` (it clears VICTORY_* itself: everything goes through --set).
cp -f $U/trustno1/target/release/victory.exe $R/victory.exe; echo "bench/trustno1_play - release" > $R/victory.ref
for rt in off on; do
  D=$(fresh vnvplay_$rt)
  if [ $rt = on ]; then RTS=(--set VICTORY_BVH_BUILDER=1 --set VICTORY_BVH_MISS=0); else RTS=(--set VICTORY_BVH_BUILDER=0); fi
  run_one vnvplay_$rt $U/trustno1 play "$GAME" --res 1440 --dlss quality "${RTS[@]}" \
    --set "VICTORY_STREAMLINE_DIR=$SL" --set "VICTORY_DATA_DIR=$D" --set "VICTORY_CACHE_DIR=$(cygpath -w $U/trustno1.cache)" \
    --set "VICTORY_KEYS=$KEYS"
done
echo "== bench3c done $(date +%H:%M)" | tee -a $LOG
