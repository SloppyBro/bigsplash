#!/bin/bash
# runq_stop.sh <label>: stop a queued/running job COMPLETELY (lead, 2026-11-26).
# Killing only vg6_try leaves its vg6_run child orphaned; vg6_run then retries and relaunches the game
# (cgsoak1 held the gamelock 20 min after a "stop" on 09:49). So: park the job file, kill every runner
# process for the label (vg6_try --job, vg6_run <label>N, anchor/res watchers), THEN the game.
# 2026-11-27: replay-gate jobs (LABEL=rgate-<sha>) too: a stopped rgate kept replaying beside the next job.
# 2026-11-28: parking a QUEUED job killed a running rgate's replay exe (taskkill //IM victory.exe). The game is now
# killed only if this label had a running job or live runners, and never a replay exe (command line "replay").
L="$1"; [ -z "$L" ] && { echo "usage: runq_stop.sh <label>"; exit 2; }
cd $HOME/gta/harness/.runq || exit 1
for f in p*.job; do [ -f "$f" ] && head -3 "$f" | grep -qE "(vg6try[\ ]+|LABEL=)${L}([\ ]|\$)" && mv "$f" parked/ && echo "parked $f"; done
case "$L" in rgate-*)
  S=${L#rgate-}; S8=${S:0:8}
  pids=$(ps -ef | grep -E "replay_gate.sh run ${S8}" | grep -v grep | awk '{print $2}')
  for p in $pids; do pkill -P $p 2>/dev/null; done
  [ -n "$pids" ] && kill $pids 2>/dev/null && echo "killed gate runners: $pids"
  # the replay exes of this gate: their command line names the candidate's shader dir (shaders/<sha9>)
  powershell.exe -NoProfile -Command "Get-CimInstance Win32_Process -Filter \"Name='victory.exe'\" | Where-Object { \$_.CommandLine -like '*shaders/${S8}*' } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force; 'killed replay ' + \$_.ProcessId }"
  echo "$(date +%H:%M) runq_stop $L" >> ../runq_history.txt; exit 0;;
esac
was_running=0
for f in running/*.job; do [ -f "$f" ] && head -3 "$f" | grep -qE "(vg6try[\ ]+|LABEL=)${L}([\ ]|\$)" && was_running=1; done
pids=$(ps -ef | grep -E "vg6_try.sh --job [0-9a-f]+ $L |vg6_run.sh ${L}[0-9]+ |vg6_${L}[0-9]+\.log|res_${L}[0-9]+" | grep -v grep | awk '{print $2}')
[ -n "$pids" ] && was_running=1 && kill $pids 2>/dev/null && echo "killed runners: $pids"
sleep 2
pids=$(ps -ef | grep -E "vg6_run.sh ${L}[0-9]+ " | grep -v grep | awk '{print $2}'); [ -n "$pids" ] && kill -9 $pids 2>/dev/null
# 2026-11-29: never kill the user's play session (play_vg6.sh writes .slots/PLAYING with its pid; it killed a user game at 17:08).
if [ -f "$HOME/gta/harness/.slots/PLAYING" ] && kill -0 "$(head -1 "$HOME/gta/harness/.slots/PLAYING")" 2>/dev/null; then was_running=0; echo "the user is playing (.slots/PLAYING): game left alone"; fi
if [ "$was_running" = 0 ]; then echo "job was only queued: game left alone"
elif [ -n "$(ps -ef | grep -E 'vg6_run.sh ' | grep -v grep)" ]; then echo "another vg6_run is live: NOT killing victory.exe"; ps -ef | grep -E 'vg6_run.sh ' | grep -v grep | cut -c50-120
else
  powershell.exe -NoProfile -Command "Get-CimInstance Win32_Process -Filter \"Name='victory.exe'\" | Where-Object { \$_.CommandLine -notlike '* replay *' } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force; 'killed game ' + \$_.ProcessId }"
fi
echo "$(date +%H:%M) runq_stop $L" >> ../runq_history.txt
