#!/bin/bash
# One-screen state of the machine and the lanes (lead runs this instead of polling agents).
G=$HOME/gta; H=$G/harness
echo "== $(date +%H:%M)  avail $(powershell -NoProfile -c "[int]((Get-Counter '\Memory\Available MBytes').CounterSamples[0].CookedValue/1024)" 2>/dev/null | tr -d '\r') GB"
echo "procs: cl=$(tasklist 2>/dev/null | grep -c '^cl.exe') ctest=$(tasklist 2>/dev/null | grep -c '^ctest.exe') game=$(tasklist 2>/dev/null | grep -cE '^gta6rt.exe|^victory.exe')"
[ -d $H/.buildlock ] && echo "buildlock: pid $(cat $H/.buildlock/pid 2>/dev/null) $(ps -p $(cat $H/.buildlock/pid 2>/dev/null) -o args= 2>/dev/null | cut -c1-80)"
for f in EXCLUSIVE EXCL_WANT PAUSE; do [ -f $H/.slots/$f ] && echo "slot flag: $f $(cat $H/.slots/$f 2>/dev/null)"; done
echo "status: $(cut -c1-140 $H/.slots/STATUS 2>/dev/null)"
for w in ${BOARD_WT:-wt-boot wt-intake wt-io wt-ubiq wt-frame wt-pso}; do
  [ -d $G/$w ] || continue
  printf "%-10s %-18s %s  dirty=%s  %s\n" $w "$(git -C $G/$w branch --show-current)" "$(git -C $G/$w log -1 --format='%h %cr' )" \
    "$(git -C $G/$w status --porcelain -uno | wc -l)" "$(git -C $G/$w log -1 --format=%s | cut -c1-60)"
done
echo "-- runq: $(ls $H/.runq/*.job 2>/dev/null | wc -l) queued"; tail -2 $H/runq_history.txt 2>/dev/null | cut -c1-200
echo "-- ctest";       tail -3 $H/ctest_history.txt | cut -c1-150
echo "-- checkpoints"; tail -2 $H/checkpoint_history.txt | cut -c1-200
echo "-- smoke";       tail -2 $H/smoke_history.txt | cut -c1-200
