#!/bin/bash
# Lead's stall watcher: exits (which wakes the lead) on the first problem; the lead re-arms it after acting.
#   - runq has queued jobs but no game (victory.exe) and no build (cargo/rustc) has run for STALL_GAME_MIN minutes (12)
#   - the exclusive GPU slot (.slots/EXCLUSIVE) is held by a live process for more than STALL_HOLD_MIN minutes (10) with
#     no victory.exe running
#   - a lock marker (.slots/NOBUILD_*, EXCLUSIVE, EXCL_WANT, a game slot, .buildlock) names a dead process
#   - the runq daemon is gone (its daemon.pid, not any runq.sh)
#   - every STALL_REPORT_MIN minutes (default 30) a routine check-up line, then exit, so the lead looks anyway
# REVIEW_CODE2 #6/#20 (look lane, 2026-11-26): liveness by pid AND start time (lib_live.sh); the hold rule is checked; a
# cold build inside a job is not a stall.
{ # whole body parsed before it runs
H=$HOME/gta/harness; G=${STALL_GAME_MIN:-12}; HM=${STALL_HOLD_MIN:-10}; R=${STALL_REPORT_MIN:-180}
. $H/lib_live.sh
start=$(date +%s); lastgame=$(date +%s); heldsince=
declare -A orph
while :; do
  now=$(date +%s); TL=$(tasklist 2>/dev/null)
  if echo "$TL" | grep -qi "^victory.exe"; then lastgame=$now; fi
  if echo "$TL" | grep -qiE "^(cargo|rustc)\.exe"; then lastgame=$now; fi   # a (cold) build inside a job is progress
  q=$(ls $H/.runq/p*.job 2>/dev/null | wc -l)
  if [ "$q" -gt 0 ] && [ $(( (now - lastgame) / 60 )) -ge $G ]; then
    echo "STALL: $q queued jobs, no game or build for $(( (now - lastgame) / 60 )) min"; ls $H/.runq/p*.job | xargs -n1 sed -n 1p | cut -c1-70
    ps -ef | grep -E "gamelock|vg6_try.sh --job" | grep -v grep | cut -c50-200 | head -6; exit 1
  fi
  # the exclusive slot held with no game in it
  if alive_file $H/.slots/EXCLUSIVE && ! echo "$TL" | grep -qi "^victory.exe"; then
    heldsince=${heldsince:-$now}
    if [ $(( (now - heldsince) / 60 )) -ge $HM ]; then echo "STALL: .slots/EXCLUSIVE held by pid $(cat $H/.slots/EXCLUSIVE) for $(( (now - heldsince) / 60 )) min with no victory.exe"; exit 1; fi
  else heldsince=; fi
  # markers naming dead processes (a reused pid no longer counts as alive)
  for f in $H/.slots/NOBUILD_* $H/.slots/EXCLUSIVE $H/.slots/EXCL_WANT $H/.slots/a/pid $H/.slots/b/pid $H/.buildlock/pid; do
    case "$f" in *.start|*'*'*) continue;; esac
    [ -s "$f" ] || continue
    if ! alive_file "$f" && [ $(( now - $(stat -c %Y "$f" 2>/dev/null || echo $now) )) -gt 120 ]; then
      echo "STALL: stale marker $f (pid $(cat "$f") is gone or reused)"; exit 1
    fi
  done
  # A build lock dir with no pid file for >60 s is stale (holder died between mkdir and writing its pid): clear it.
  BL=$H/.buildlock; if [ -d $BL ] && [ ! -s $BL/pid ] && [ $(( now - $(stat -c %Y $BL) )) -gt 60 ]; then
    mv $BL $BL.dead.$$ 2>/dev/null && rm -rf $BL.dead.$$; echo "$(date +%H:%M) stallwatch: cleared a stale build lock (no pid)" >> $H/runq_history.txt; fi
  # T-reaper (11-28): a vg6_try waiter (no --job) whose label has no queued or running job for ORPHAN_MIN (30)
  # consecutive minutes is an orphan (one sat from 02:36 to 08:17 after runq_stop). Reported, not killed.
  for wp in $(ps -ef | grep "[v]g6_try.sh " | grep -v -- "--job" | awk '{print $2}'); do
    wl=$(ps -ef | awk -v p=$wp '$2==p{for(i=1;i<=NF;i++) if($i ~ /vg6_try.sh$/){print $(i+2); exit}}')
    [ -n "$wl" ] || continue
    if grep -lq -- " $wl " $H/.runq/p*.job $H/.runq/running/*.job 2>/dev/null; then unset "orph[$wp]"; continue; fi
    orph[$wp]=${orph[$wp]:-$now}
    if [ $(( (now - ${orph[$wp]}) / 60 )) -ge ${ORPHAN_MIN:-30} ]; then
      echo "ORPHAN: vg6_try waiter pid $wp label $wl has had no queued or running job for $(( (now - ${orph[$wp]}) / 60 )) min (kill it if its job was stopped)"; exit 1; fi
  done
  # Keep-awake (SetThreadExecutionState, non-persistent) must live while the effort runs: the PC slept 03:16-08:11.
  KA=$H/.slots/KEEPAWAKE; if ! tasklist //FI "PID eq $(cat $KA 2>/dev/null || echo 0)" 2>/dev/null | grep -qi powershell; then
    echo "STALL: keep-awake process gone (PC may sleep)"; exit 1; fi
  if ! alive_file $H/.runq/daemon.pid; then echo "STALL: runq daemon not running (.runq/daemon.pid)"; exit 1; fi
  if [ "$q" -eq 0 ] && [ $(( (now - lastgame) / 60 )) -ge ${STALL_IDLE_MIN:-40} ]; then echo "IDLE: queue empty, no game or build for $(( (now - lastgame) / 60 )) min (lanes stalled?)"; exit 1; fi
  if [ $(( (now - start) / 60 )) -ge $R ]; then echo "CHECKUP: $q queued; last game or build $(( (now - lastgame) / 60 )) min ago"; exit 0; fi
  sleep 60
done
}; exit
