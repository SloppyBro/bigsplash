#!/bin/bash
# Closed-loop game control for agents: start the title, send pad input while it runs, look at the screen.
#   gamectl.sh start --victory         the same for VIctory (ext/run_integ.sh: VICTORY_PAD_FILE / VICTORY_LIVE_SHOT, heavy)
#   gamectl.sh start [wt=wt-boot]      launch (through gamelock, GAMELOCK_PRIO=2, no timeout) with the full combo env
#                                      + run_env.sh; LEONIDA_INPUT_LIVE and LEONIDA_LIVE_SHOT set to the files below.
#                                      Uses the worktree's existing runtime/build/gta6rt.exe (build it first, e.g. smoke.sh).
#   gamectl.sh press <button> [ms]     a b x y up down left right menu view lb rb ls rs rsup rsdown lsup lsdown
#   gamectl.sh hold <AXIS>=<v> [ms]    lx ly rx ry (-1..1, +y up) lt rt (0..1), default 1000 ms
#   gamectl.sh send '<items>'          raw items in the script syntax (src/input_script.h), e.g. 'down,t=0.5:A' is not
#                                      relative: use plain items ('down:200') or several sends
#   gamectl.sh shot [timeout s]        wait for the next screenshot refresh, print its PNG path
#   gamectl.sh log [n]                 the last n lines (default 20) of the runtime's input/shot log
#   gamectl.sh status | stop
# Extra LEONIDA_* in the caller's env pass through to `start`. Files: harness/test_out/gamectl/ (live.txt, shot.png,
# out.log). One controlled game at a time.
set -u
G=$HOME/gta; H=$G/harness; C=$H/test_out/gamectl
mkdir -p "$C"
LIVE=$C/live.txt; SHOT=$C/shot.png; LOG=$C/out.log; STATE=$C/state
cmd=${1:-status}; shift || true

gta_pid() {  # the gta6rt.exe started for gamectl (its overlay is under $C), or VIctory's when it started that
  if grep -q "^victory" "$STATE" 2>/dev/null; then
    powershell -NoProfile -c "Get-CimInstance Win32_Process -Filter \"Name='victory.exe'\" | Select-Object -ExpandProperty ProcessId" 2>/dev/null | tr -d '\r' | head -1
    return
  fi
  powershell -NoProfile -c "Get-CimInstance Win32_Process -Filter \"Name='gta6rt.exe'\" | Where-Object { \$_.CommandLine -like '*gamectl*' } | Select-Object -ExpandProperty ProcessId" 2>/dev/null | tr -d '\r' | head -1
}

case "$cmd" in
start)
  if [ "${1:-}" = "--victory" ]; then
    [ -n "$(gta_pid)" ] && { echo "already running; gamectl.sh stop first"; exit 1; }
    : > "$LIVE"; rm -f "$SHOT" "$SHOT.tmp"
    echo "victory started $(date +%H:%M:%S)" > "$STATE"
    nohup bash $G/ext/run_integ.sh gamectl ${GAMECTL_SECS:-3600} GAMELOCK_PRIO=${GAMELOCK_PRIO:-2}       "VICTORY_PAD_FILE=$(cygpath -w "$LIVE")" "VICTORY_LIVE_SHOT=$(cygpath -w "$SHOT")"       VICTORY_LIVE_SHOT_EVERY=${VICTORY_LIVE_SHOT_EVERY:-15} > "$LOG" 2>&1 &
    echo "starting VIctory (log $G/ext/run_gamectl.log); screenshots: $SHOT"
    exit 0
  fi
  WT=${1:-wt-boot}; D=$G/$WT
  [ -n "$(gta_pid)" ] && { echo "already running (pid $(gta_pid)); gamectl.sh stop first"; exit 1; }
  [ -x "$D/runtime/build/gta6rt.exe" ] || { echo "no $D/runtime/build/gta6rt.exe: build it first"; exit 1; }
  : > "$LIVE"; rm -f "$SHOT" "$SHOT.tmp"
  cd "$D"
  source $H/run_env.sh
  export LEONIDA_TITLE_HEAP_SYNC=${LEONIDA_TITLE_HEAP_SYNC:-1} LEONIDA_GRAPHICS_ROOT_LAYOUT=${LEONIDA_GRAPHICS_ROOT_LAYOUT:-console}
  export LEONIDA_FRAME_PACING=${LEONIDA_FRAME_PACING:-auto}
  export LEONIDA_INPUT_LIVE="$(cygpath -w "$LIVE")" LEONIDA_LIVE_SHOT="$(cygpath -w "$SHOT")"
  export LEONIDA_LIVE_SHOT_EVERY=${LEONIDA_LIVE_SHOT_EVERY:-15}
  unset LEONIDA_SKIP_ASSERTS
  echo "$WT $(git -C "$D" rev-parse --short HEAD) started $(date +%H:%M:%S)" > "$STATE"
  { echo "== gamectl $(date +%H:%M) $WT $(git -C "$D" rev-parse --short HEAD)"; env | grep "^LEONIDA_" | sort; } >> "$H/smoke_env.txt"
  GAMELOCK_PRIO=${GAMELOCK_PRIO:-2} nohup bash $H/gamelock.sh ./runtime/build/gta6rt.exe --run ../exe/game_scarlett_master.exe \
    --game-dir ../GTA6.Xbox.v1.0.2.1 --overlay "$C/overlay" --trace "$C/boot.jsonl" > "$LOG" 2>&1 &
  echo "starting $WT (log $LOG); screenshots: $SHOT once the title presents"
  ;;
press)
  [ $# -ge 1 ] || { echo "press <button> [ms]"; exit 2; }
  echo "${1}:${2:-150}" >> "$LIVE"; echo "sent ${1}:${2:-150}"
  ;;
hold)
  [ $# -ge 1 ] || { echo "hold <AXIS>=<v> [ms]"; exit 2; }
  echo "${1}:${2:-1000}" >> "$LIVE"; echo "sent ${1}:${2:-1000}"
  ;;
send)
  echo "$*" >> "$LIVE"; echo "sent $*"
  ;;
shot)
  TO=${1:-15}
  before=$(stat -c %Y.%s "$SHOT" 2>/dev/null || echo none)
  for _ in $(seq 1 $((TO * 4))); do
    now=$(stat -c %Y.%s "$SHOT" 2>/dev/null || echo none)
    if [ "$now" != "$before" ] && [ "$now" != none ]; then cygpath -w "$SHOT"; exit 0; fi
    sleep 0.25
  done
  [ -f "$SHOT" ] && { echo "$(cygpath -w "$SHOT") (not refreshed within ${TO}s)"; exit 0; }
  echo "no screenshot yet (title not presenting?)"; exit 1
  ;;
log)
  grep -a "gameinput\|LIVE_SHOT\|first DrawIndexed\|presents\|exception\|int3" "$LOG" 2>/dev/null | tail -n "${1:-20}"
  ;;
status)
  p=$(gta_pid); cat "$STATE" 2>/dev/null; echo "gta6rt pid: ${p:-not running}"
  grep -a -o "t=[0-9.]*s [0-9]* presents" "$LOG" 2>/dev/null | tail -1
  ;;
stop)
  p=$(gta_pid)
  if [ -n "$p" ]; then taskkill //PID "$p" //F > /dev/null && echo "stopped $p"; else echo "not running"; fi
  ;;
*)
  sed -n 2,16p "$0"; exit 2
  ;;
esac
