#!/bin/bash
# Machine-wide build lock: one heavy build at a time (big TUs need ~7.5 GB per cl.exe).
#   usage: buildlock.sh <command...>     e.g. buildlock.sh cmake --build runtime/build -j 4
# Priority queue: BUILDLOCK_PRIO (default: GAMELOCK_PRIO, else 5; lower first, FIFO within a priority). Critical-path
# runs (combined_dump/checkpoints with GAMELOCK_PRIO=1) therefore build before lane gates.
# REVIEW_CODE2 fixes (look lane, 2026-11-26): markers carry the process start time (lib_live.sh), so a reused pid never
# holds the lock (#6); a signal cancels a waiter instead of leaving it spinning (#7); preemption kills only the holder's
# build command and the holder queues again and reruns it (#9); tickets are numbered with a 2-digit priority (#25).
{ # whole body parsed before it runs: replacing this file cannot break a waiter in progress
H=${HARNESS_TEST_DIR:-$HOME/gta/harness}; . $HOME/gta/harness/lib_live.sh
L=$H/.buildlock; Q=$H/.buildq; mkdir -p $Q
X=$H/.slots/EXCLUSIVE
W=$H/.slots/EXCL_WANT
MYP=${BUILDLOCK_PRIO:-${GAMELOCK_PRIO:-5}}
T=; HOLD=0; CHILD=
ticket() { T=$Q/$(printf %02d "$MYP")_$(date +%s%N | cut -c1-13)_$$_$(start_of $$); echo $$ > $T; }   # content = pid (older readers)
cleanup() {
  [ -n "$T" ] && rm -f "$T"
  [ -n "$CHILD" ] && { w=$(cat /proc/$CHILD/winpid 2>/dev/null); [ -n "$w" ] && taskkill //F //T //PID "$w" >/dev/null 2>&1; }
  [ $HOLD = 1 ] && rm -rf "$L"
  rm -f $H/.slots/LIGHTBUILD_$$
}
trap cleanup EXIT
trap 'exit 143' INT TERM
nap() { sleep "$1" & wait $!; }   # a signal is acted on at once (a foreground sleep would delay the trap)
tlive() {  # a ticket's process lives: name <prio>_<time>_<pid>[_<start>], content <pid>
  local n=${1##*/} p s
  p=$(cat "$1" 2>/dev/null); s=$(echo "$n" | awk -F_ 'NF>=4 {print $4}')
  alive_pid "$p" "$s"
}
first() { for t in $(ls $Q | sort); do if tlive "$Q/$t"; then echo $t; return; else rm -f $Q/$t; fi; done; }
nobuild() { for f in $H/.slots/NOBUILD_*; do case "$f" in *.start) continue;; esac; alive_file "$f" && return 0; done; return 1; }
steal() { mv "$L" "$L.dead.$$" 2>/dev/null && rm -rf "$L.dead.$$"; }   # only one contender's mv wins
acquire() {
  local since= HP c w hp
  ticket
  while :; do
    # A quick screening run (vg6_run.sh VG6_QUICK_KILL) holds .slots/NOBUILD_<pid>: no build starts beside it (~1-2 min).
    if nobuild; then since=; nap 5; continue; fi
    # During an exclusive game run, builds go ahead LIGHT (lowest priority) unless BUILDLOCK_STRICT=1. Timing runs
    # (t<N>, VG6_TIMING=1) and every run's loading phase hold .slots/NOBUILD_* instead, so their timings stay clean.
    if [ -n "${BUILDLOCK_STRICT:-}" ] && { alive_file "$X" || alive_file "$W"; }; then since=; nap 10; continue; fi
    if [ "$(first)" != "$(basename $T)" ]; then since=; nap 5; continue; fi
    [ -z "$since" ] && since=$(date +%s)   # preemption counts from the moment this ticket is first in line
    if mkdir "$L" 2>/dev/null; then mark "$L/pid"; echo "$MYP" > "$L/prio"; HOLD=1; rm -f "$T"; T=; return 0; fi
    if [ -s "$L/pid" ] && ! alive_file "$L/pid"; then steal; continue; fi
    # No pid for >20 s = stale: on Windows a holder's `rm -rf` can delete the pid file but fail to remove the directory
    # while another process has a handle on it (a waiter's cat/stat), leaving an empty lock that nobody owns.
    if [ ! -s "$L/pid" ] && [ $(( $(date +%s) - $(stat -c %Y "$L" 2>/dev/null || date +%s) )) -gt 20 ]; then steal; continue; fi
    # Preemption: a prio-1 (critical-path) build first in line for 30 s stops a running build of prio >= 4. Only the
    # holder's build command is killed; the holder finds $L/preempted, gives the lock back and queues again to rerun it
    # (ninja/cargo keep finished work). Holders older than this file have no $L/child and are not preempted.
    HP=$(cat "$L/prio" 2>/dev/null || echo 5)
    if [ "$MYP" -le 1 ] && [ "$HP" -ge 4 ] && [ $(( $(date +%s) - since )) -ge 30 ] && [ ! -f "$L/preempted" ] && [ -s "$L/child" ]; then
      c=$(cat "$L/child" 2>/dev/null); w=$(cat /proc/$c/winpid 2>/dev/null); hp=$(cat "$L/pid" 2>/dev/null); touch "$L/preempted"
      [ -n "$w" ] && taskkill //F //T //PID "$w" >/dev/null 2>&1
      echo "$(date +%H:%M) preempted the build of pid $hp (prio $HP) for prio $MYP" >> $H/.buildq.log
    fi
    nap 5
  done
}
while :; do
  acquire
  if alive_file "$X" || alive_file "$W"; then
    echo $$ > $H/.slots/LIGHTBUILD_$$; CARGO_BUILD_JOBS=6 nice -n 19 "$@" & CHILD=$!
  else "$@" & CHILD=$!; fi
  echo $CHILD > "$L/child"
  wait $CHILD; RC=$?; CHILD=; rm -f $H/.slots/LIGHTBUILD_$$   # (pid only: res_sampler counts these files)
  if [ -f "$L/preempted" ]; then
    echo "BUILDLOCK: preempted by a critical-path build; queued again to rerun" >&2
    rm -rf "$L"; HOLD=0
    continue
  fi
  exit $RC
done
}; exit
