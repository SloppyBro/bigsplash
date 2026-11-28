#!/bin/bash
# Machine-wide game-run slots (RAM: 64 GB). Normal run = 1 slot, RenderDoc/heavy run = 2 slots; 2 slots total.
# A run also waits until free RAM >= MIN_FREE_GB (default 30). Slots are taken only after the memory check passes,
# and never held while waiting.   usage: gamelock.sh [--heavy] <command...>
# GAMELOCK_EXCLUSIVE=1: all slots, and no compiler (cl.exe), ctest, other game or offline victory.exe may run; Rust
# builds are NOT waited for: they go ahead LIGHT beside an exclusive run (buildlock.sh), by design.
# REVIEW_CODE2 fixes (look lane, 2026-11-26): markers carry the process start time (lib_live.sh, #6); one cleanup for
# every exit and a signal cancels a waiter (#7); a slot folder is reclaimed only when its owner is gone or it has had
# no pid for 10 s, so a slot cannot be taken twice; exclusive takes all slots; an unreadable RAM counter waits (#8).
{ # whole body parsed before it runs: replacing this file cannot break a waiter in progress
H=${HARNESS_TEST_DIR:-$HOME/gta/harness}; . $HOME/gta/harness/lib_live.sh
SLOTS_DIR=$H/.slots; mkdir -p "$SLOTS_DIR"
SLOTS="a b"; [ "${GAMELOCK_SLOTS:-2}" = "1" ] && SLOTS="a"   # 2 runs by default since pipeline sharing (peak ~28 GB per run)
NSLOTS=$(echo $SLOTS | wc -w)
NEED=1; [ "${1:-}" = "--heavy" ] && { NEED=$NSLOTS; shift; }
[ -n "${GAMELOCK_EXCLUSIVE:-}" ] && NEED=$NSLOTS   # exclusive = every slot: two exclusive requests cannot both run
taken=(); MY_TICKET=""; WANT_MINE=0; EXCL_MINE=0
release() { for s in "${taken[@]}"; do rm -rf "$SLOTS_DIR/$s"; done; taken=(); }
cleanup() {
  release
  [ -n "$MY_TICKET" ] && rm -f "$MY_TICKET"
  [ $WANT_MINE = 1 ] && unmark "$SLOTS_DIR/EXCL_WANT"
  [ $EXCL_MINE = 1 ] && unmark "$SLOTS_DIR/EXCLUSIVE"
  rm -f "$SLOTS_DIR/status.d/$$"
}
trap cleanup EXIT
trap 'exit 143' INT TERM
nap() { sleep "$1" & wait $!; }   # a signal is acted on at once
reclaim() {  # drop slots whose owner is gone; a folder without a pid is another taker's, unless it is 10 s old
  local s age
  for s in a b; do
    [ -d "$SLOTS_DIR/$s" ] || continue
    if [ -s "$SLOTS_DIR/$s/pid" ]; then alive_file "$SLOTS_DIR/$s/pid" || rm -rf "$SLOTS_DIR/$s"
    else age=$(( $(date +%s) - $(stat -c %Y "$SLOTS_DIR/$s" 2>/dev/null || date +%s) )); [ $age -gt 10 ] && rm -rf "$SLOTS_DIR/$s"; fi
  done
}
# A waiting --heavy request (NEED=2) registers itself; single-slot requests then don't start until it has run,
# so it can't be starved by runs that keep taking whichever slot frees up first.
# Each heavy waiter registers its own ticket (heavy_q/<prio>_<epoch-ns>_<pid>, content = its start time); the OLDEST
# live ticket goes first, and single-slot requests wait while any live ticket exists. Tickets of dead PIDs are dropped.
HEAVY_Q="$SLOTS_DIR/heavy_q"; mkdir -p "$HEAVY_Q"; rm -f "$SLOTS_DIR/heavy_wait"
if [ "$NEED" -gt 1 ]; then MY_TICKET="$HEAVY_Q/${GAMELOCK_PRIO:-5}_$(date +%s%N)_$$"; start_of $$ > "$MY_TICKET"; fi
live_tickets() {  # prints live tickets, oldest first; removes dead ones
  local t p
  for t in $(ls "$HEAVY_Q" 2>/dev/null | sort); do
    p=${t##*_}
    if alive_pid "$p" "$(cat "$HEAVY_Q/$t" 2>/dev/null)"; then echo "$t"; else rm -f "$HEAVY_Q/$t"; fi
  done
}
CMDLINE="$*"
# Why this request waits (or that it runs), one line per gamelock process in .slots/status.d/<pid>; .slots/STATUS is
# their concatenation, refreshed by every waiter (cat .slots/STATUS to see the queue).
STATUS_D="$SLOTS_DIR/status.d"; mkdir -p "$STATUS_D"
status() {
  echo "$(date +%H:%M:%S) pid $$ need=$NEED prio=${GAMELOCK_PRIO:-5} $*: ${GAMELOCK_LABEL:-$(echo "$CMDLINE" | cut -c1-80)}" > "$STATUS_D/$$"
  for f in "$STATUS_D"/*; do p=${f##*/}; kill -0 "$p" 2>/dev/null || rm -f "$f"; done
  cat "$STATUS_D"/* > "$SLOTS_DIR/STATUS" 2>/dev/null
}
# An exclusive waiter announces itself so that NEW builds and ctest runs yield (buildlock.sh BUILDLOCK_STRICT,
# ctest_gate.sh); without this, lanes building back to back starved judged runs.
if [ -n "${GAMELOCK_EXCLUSIVE:-}" ]; then mark "$SLOTS_DIR/EXCL_WANT"; WANT_MINE=1; fi
while :; do
  if [ -f "$SLOTS_DIR/PAUSE" ] && [ "${GAMELOCK_PRIO:-5}" != 0 ]; then status "waiting: PAUSE"; nap 15; continue; fi   # lead paused agent runs (prio 0 = user play still starts)
  reclaim
  free_slots=0; for s in $SLOTS; do [ -d "$SLOTS_DIR/$s" ] || free_slots=$((free_slots+1)); done
  first=$(live_tickets | head -1)
  if [ "$NEED" -eq 1 ] && [ -n "$first" ]; then status "waiting: heavy ticket $first queued"; nap 5; continue; fi
  if [ "$NEED" -gt 1 ] && [ -n "$first" ] && [ "$HEAVY_Q/$first" != "$MY_TICKET" ]; then status "waiting: behind heavy ticket $first"; nap 5; continue; fi
  [ $free_slots -lt $NEED ] && status "waiting: $free_slots free slot(s), need $NEED"
  if [ -n "${GAMELOCK_EXCLUSIVE:-}" ] && { tasklist 2>/dev/null | grep -q "^cl.exe\|^ctest.exe\|^gta6rt.exe\|^victory.exe"; }; then
    status "waiting: exclusive (compiler, ctest or another game / victory.exe running)"; nap 10; continue
  fi
  if [ $free_slots -ge $NEED ]; then
    FREE=$(powershell -NoProfile -c "[int]((Get-Counter '\Memory\Available MBytes').CounterSamples[0].CookedValue/1024)" 2>/dev/null | tr -d '\r')
    if [ -z "$FREE" ]; then
      status "waiting: the available-memory counter could not be read"; nap 10; continue
    elif [ "$FREE" -ge "${MIN_FREE_GB:-30}" ]; then
      for s in $SLOTS; do
        [ ${#taken[@]} -ge $NEED ] && break
        if mkdir "$SLOTS_DIR/$s" 2>/dev/null; then mark "$SLOTS_DIR/$s/pid"; taken+=("$s"); fi
      done
      [ ${#taken[@]} -ge $NEED ] && break
      release   # lost a race for a slot: give back what we took and retry
    else
      echo "[gamelock] waiting: ${FREE} GB free RAM < ${MIN_FREE_GB:-30} GB" >&2
      status "waiting: ${FREE} GB available < ${MIN_FREE_GB:-30} GB"
    fi
  fi
  nap 5
done
status "running (${FREE:-?} GB available at start)"
[ -n "${GAMELOCK_AVAIL_FILE:-}" ] && echo "${FREE:-?}" > "$GAMELOCK_AVAIL_FILE"   # smoke.sh: avail@start
if [ -n "${GAMELOCK_EXCLUSIVE:-}" ]; then mark "$SLOTS_DIR/EXCLUSIVE"; EXCL_MINE=1; unmark "$SLOTS_DIR/EXCL_WANT"; WANT_MINE=0; fi   # buildlock goes LIGHT while this exists
[ -n "$MY_TICKET" ] && { rm -f "$MY_TICKET"; MY_TICKET=; }
"$@"
exit $?
}; exit
