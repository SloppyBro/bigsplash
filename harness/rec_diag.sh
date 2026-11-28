#!/bin/bash
# Why a replay of a CGBJ record loses the device (port lane, 2026-11-26: recp's --timing and --pixel replays ended
# in 0x887A0006 within seconds). Every hang is a GPU timeout + driver reset on the user's desktop machine, so:
# each mode is tried ONCE, in this order, and the script STOPS at the first mode that works. No retries.
# The modes that name the hanging command come first (debug layer, breadcrumbs), then the memory modes.
# Under gamelock --heavy with GAMELOCK_EXCLUSIVE=1 (queued through runq).   usage: bash harness/rec_diag.sh <rec> <out>
REC=$1; OUT=$2; EXE=$HOME/gta/ext/vg6-cg/target/diag/victory.exe
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
mkdir -p "$OUT"
t() {   # t <name> <args...>: one replay; returns its rc
  local name=$1; shift; local s=$(date +%s)
  "$EXE" replay "$REC" "$@" > "$OUT/$name.txt" 2>&1; local rc=$?
  echo "$name rc=$rc took $(( $(date +%s) - s )) s: replay $*" | tee -a "$OUT/steps.txt"; return $rc
}
# The retranslate check needs no card time beyond a device query.
t retranslate --retranslate "$OUT/retranslated"
t debuglayer  --loops 1 --debug-layer && exit 0
t breadcrumbs --loops 1 --breadcrumbs && exit 0
t sysmem      --loops 1 --no-restore --buffers sysmem && exit 0
t norestore   --loops 1 --no-restore && exit 0
echo "no mode worked; stopping (no retries)" | tee -a "$OUT/steps.txt"
