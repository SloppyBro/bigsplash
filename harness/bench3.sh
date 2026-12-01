#!/bin/bash
# One-shot benchmark (lead 12-01, user request): ours (play-rt12, release) vs Foxhound vs VIctory-NVIDIA,
# Series X, 2560x1440 output, DLSS Quality, FG off, RT on and off. One run each, no re-runs.
# Same save copy (harness/ref/save_user_1128), same key script (Enter taps only), no captures.
# Measure: the window title's " | N fps M ms/frame" sampled every second (same method for every build).
G=$HOME/gta; H=$G/harness; R=$G/ext/VIctory/target/release; U=$G/ext/up; B=$U/bench
GAME='%USERPROFILE%\gta\ext\victory_game\game_scarlett_master.exe'; GAMEDIR='%USERPROFILE%\gta\ext\victory_game'
SECS=${BENCH_SECS:-330}
mkdir -p $B; LOG=$B/bench.log; echo "== bench3 $(date '+%m-%d %H:%M')" | tee $LOG
KEYS=$(tr -d ' \r\n' < $H/ref/vg6_keys.txt | tr ',' '\n' | grep -v '^w' | paste -sd, -)

# 1. our release exe
cp -f $G/ext/exe_cache/4ddde909df36f21f78692cd06b1bbfbbdf1e7b3a-diag/victory.exe $U/mine.release.exe || { echo 'no play-rt12 diag exe in the cache' | tee -a $LOG; exit 1; }   # ours: the play-rt12 diag build the launchers use (keys need diagnostics)

common() {  # $1 = label: fresh save copy, clean env
  for v in $(env | grep -oE '^VICTORY_[A-Z0-9_]+'); do unset $v; done
  rm -rf $B/$1.data; mkdir -p $B/$1.data; cp -r $H/ref/save_user_1128/7952987A $B/$1.data/
  export VICTORY_DATA_DIR="$(cygpath -w $B/$1.data)" VICTORY_KEYS="$KEYS" VICTORY_FRAMEGEN=0
  export VICTORY_STREAMLINE_DIR='%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64'
}
env_mine() {
  while IFS= read -r kv; do export "$kv"; done < <(grep -vE '^\s*(#|$)' $H/ref/cgbase_env.txt | tr -d '\r')
  export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml' VICTORY_OUTPUT=2560x1440 VICTORY_DLSS=quality GAMELOCK_PRIO=0
  if [ "$1" = on ]; then export VICTORY_BVH_BUILDER=1; else export VICTORY_BVH_BUILDER=0 VICTORY_BVH_MISS=1; fi
}
env_fox() {
  export VICTORY_TEXSPK_PASS_MS=8 VICTORY_PASSES_HOT=1 VICTORY_SUBMIT_SPLIT=1 VICTORY_ASK_FIRST=1 VICTORY_OFF_LINE=1 \
    VICTORY_FAULT_UNLOCKED=1 VICTORY_STORE_BESIDE=1 VICTORY_GUARD_HOT=50 VICTORY_HEAP_SYNC_FIRST=1 VICTORY_SYNC_IN_PLACE=1 \
    VICTORY_SPANS_QUICK=1 VICTORY_SYNC_FINE=1 VICTORY_HEAP_SYNC_AT_SUBMIT=1 VICTORY_HELPER_PRIORITY=1 VICTORY_AMBIENT=0.8 \
    VICTORY_AMBIENT_AIR=1.5 VICTORY_AMBIENT_SPECULAR=1 VICTORY_EARLY_DEPTH=1 VICTORY_LEAVE_OUT=02384a60fda6f2d0,731a39171b568298 \
    VICTORY_PIPELINE_BOOK=1 VICTORY_NATIVE_1440P=1 VICTORY_DLSS=1 VICTORY_DLSS_MODE=quality \
    VICTORY_CACHE_DIR="$(cygpath -w $U/foxhound.cache)"
  [ "$1" = on ] && export VICTORY_BVH_BUILDER=1
}
env_vnv() {  # what its `play` sets for Series X 1440p, DLSS Quality, FG off
  export VICTORY_NATIVE_1440P=1 VICTORY_DLSS=1 VICTORY_DLSS_MODE=quality VICTORY_CACHE_DIR="$(cygpath -w $U/trustno1.cache)"
  if [ "$1" = on ]; then export VICTORY_BVH_BUILDER=1; else export VICTORY_BVH_BUILDER=0; fi
}

prepare() {  # $1 exe, $2 workdir: translate shaders + compile known pipelines (not timed)
  ( cd $2 && VICTORY_HOST_WAVE=32 "$1" shaders "$GAMEDIR" >> $LOG 2>&1; VICTORY_HOST_WAVE=32 "$1" warm >> $LOG 2>&1 ) || true
}

run_one() {  # $1 label, $2 exe source, $3 workdir
  cp -f "$2" $R/victory.exe; echo "bench/$1 - release" > $R/victory.ref
  local csv=$B/$1.titles.csv; : > $csv
  echo "-- $1 start $(date +%H:%M:%S)" | tee -a $LOG
  ( cd $3 && exec "$R/victory.exe" run "$GAME" --execute --console series-x > $B/$1.log 2>&1 ) & local pid=$!
  for t in $(seq 1 $SECS); do
    sleep 1
    powershell -NoProfile -Command "(Get-Process victory -ErrorAction SilentlyContinue | Where-Object MainWindowTitle | Select-Object -First 1).MainWindowTitle" 2>/dev/null | tr -d '\r' | sed "s/^/$t,/" >> $csv
    kill -0 $pid 2>/dev/null || { echo "   exited early at ${t}s" | tee -a $LOG; break; }
  done
  kill $pid 2>/dev/null; sleep 3
  # never touch a game we didn't start: only kill victory.exe if the user isn't playing
  if ! { [ -f $H/.slots/PLAYING ] && kill -0 "$(head -1 $H/.slots/PLAYING)" 2>/dev/null; }; then taskkill //F //IM victory.exe > /dev/null 2>&1; fi
  wait $pid 2>/dev/null
  echo "-- $1 end $(date +%H:%M:%S), $(wc -l < $csv) samples" | tee -a $LOG
}

common prep; env_fox off; prepare $U/foxhound/target/release/victory.exe $U/foxhound
common prep; env_vnv off; prepare $U/trustno1/target/release/victory.exe $U/trustno1
for rt in off on; do
  common mine_$rt;     env_mine $rt; run_one mine_$rt     $U/mine.release.exe                      $G/ext
  common fox_$rt;      env_fox  $rt; run_one fox_$rt      $U/foxhound/target/release/victory.exe   $U/foxhound
  common vnv_$rt;      env_vnv  $rt; run_one vnv_$rt      $U/trustno1/target/release/victory.exe   $U/trustno1
done
echo "== bench3 done $(date +%H:%M)" | tee -a $LOG
