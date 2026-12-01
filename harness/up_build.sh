#!/bin/bash
# Build the latest upstream sources for RUN_GTA6.cmd (lead 12-01). Read-only for the sources; one at a time.
#   usage: bash harness/up_build.sh [name ...]   (default: all)
# Sources: ext/up/<name> (detached worktrees at origin/main, refreshed by `up_build.sh --fetch`),
#          ext/whiplash_src/Whiplash-NVIDIA (local copy, no remote).
# Output: the exe path is written to ext/up/<name>.exe.path; log ext/up/<name>.build.log.
E=$HOME/gta/ext; U=$E/up
if [ "$1" = "--fetch" ]; then
  shift
  for n in foxhound trustno1 dexnom kelvaroq; do
    git -C $E/$n fetch -q origin && git -C $U/$n checkout -q --detach origin/main && echo "$n $(git -C $U/$n log -1 --format='%h %ad' --date=short)"
  done
fi
names=${*:-"foxhound trustno1 dexnom kelvaroq whiplash"}
for n in $names; do
  case $n in
    foxhound)  d=$U/foxhound;  cmd="cargo build --release --locked -p victory"; exe=target/release/victory.exe ;;
    trustno1)  d=$U/trustno1;  cmd="cargo build --release --locked -p victory"; exe=target/release/victory.exe ;;
    dexnom)    d=$U/dexnom;    cmd="cargo build --locked --release -p victory --bins"; exe=target/release/victory.exe ;;
    kelvaroq)  d=$U/kelvaroq;  cmd="cargo build --release --locked"; exe=target/release/kelvaroq.exe ;;
    whiplash)  d=$E/whiplash_src/Whiplash-NVIDIA; cmd="cargo build --release --locked --bin whiplash-nvidia"; exe=target/release/whiplash-nvidia.exe ;;
    *) echo "unknown $n"; continue ;;
  esac
  log=$U/$n.build.log
  echo "== $n: $cmd ($(date +%H:%M))" | tee $log
  ( cd $d || exit 1
    if [ $n = dexnom ] && [ -f Initialize-FormatTables.ps1 ]; then powershell -NoProfile -ExecutionPolicy Bypass -File Initialize-FormatTables.ps1 >> $log 2>&1; fi
    nice -n 19 $cmd >> $log 2>&1 ) && [ -f "$d/$exe" ] && echo "$d/$exe" > $U/$n.exe.path && echo "   OK $d/$exe" | tee -a $log || echo "   FAILED (see $log)" | tee -a $log
done
