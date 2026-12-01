#!/bin/bash
# Token-free judged-run queue. Jobs run one at a time; each leaves ONE line in runq_history.txt.
#   runq.sh add [-p 0-9] "<label>" <command...>   queue a job (e.g. runq.sh add -p 3 "w1" bash harness/vg6_run.sh w1 300
#                                    VG6_REF=local/perf VICTORY_RELAY=2). Priority 0 runs first, default 5; FIFO within one.
#   Order = file name order: p<N>_<date>_<time>_<pid>.job. Older names (0000_..., 1124_...) sort before all p* jobs.
#   A run that needs a particular build should carry it (vg6_run.sh VG6_REF=<ref> builds it if the exe differs) instead
#   of relying on a build job queued before it.
#   runq.sh daemon                       process the queue forever (start once, in the background)
#   runq.sh ls                           show queued jobs (and the one running)
# A job file is two lines: LABEL=<label> and the command. REVIEW_CODE2 fixes (look lane, 2026-11-26): a malformed job is
# moved to .runq/bad with a history line instead of "running" an empty command with rc 0 (#5); a second daemon refuses
# to start, a job is claimed by moving it to .runq/running, and a job left there by a daemon that died is reported (#14).
# Batching (look lane, 2026-11-26): among the jobs of the first job's priority, one built from the commit the run exe
# already has (or keeping the exe, `--job -`) goes first, so alternating commits do not rebuild for every job; the first
# job is never passed over once it has waited RUNQ_BATCH_MAX_WAIT s (default 1800).
{ # whole body parsed before it runs: replacing this file cannot break the daemon or a caller
H=${HARNESS_TEST_DIR:-$HOME/gta/harness}; Q=$H/.runq; mkdir -p "$Q/done" "$Q/running" "$Q/bad"
. $HOME/gta/harness/lib_live.sh
case "${1:-}" in
  add) shift; P=5; if [ "${1:-}" = "-p" ]; then P=$2; shift 2; fi
       case "$P" in [0-9]) ;; *) echo "runq: priority must be 0-9"; exit 1;; esac
       [ $# -ge 2 ] || { echo "runq: add needs a label and a command"; exit 1; }
       L=$1; shift; f=$Q/p${P}_$(date +%y%m%d_%H%M%S)_$$.job   # (with the year: #25)
       { printf 'LABEL=%q\n' "$L"; printf '%q ' "$@"; echo; } > "$f.tmp" && mv "$f.tmp" "$f"; echo "queued $(basename "$f")";;
  ls)  for f in "$Q"/*.job; do [ -f "$f" ] && echo "$(basename "$f"): $(head -1 "$f")"; done
       for f in "$Q"/running/*.job; do [ -f "$f" ] && echo "RUNNING $(basename "$f"): $(head -1 "$f")"; done;;
  daemon)
    if alive_file "$Q/daemon.pid"; then echo "runq: a daemon already runs (pid $(cat $Q/daemon.pid))"; exit 1; fi
    mark "$Q/daemon.pid"
    for f in "$Q"/running/*.job; do   # left by a daemon that died mid-job: reported, not rerun (it may have half run)
      [ -f "$f" ] || continue
      echo "$(date +%H:%M) LOST JOB $(basename "$f") ($(head -1 "$f")): its daemon died while it ran; moved to done/, not rerun" >> $H/runq_history.txt
      mv "$f" "$Q/done/"
    done
    pick() {   # the job to run next (see "Batching" above)
      local jobs first p cur j
      jobs=$(ls "$Q"/*.job 2>/dev/null); [ -n "$jobs" ] || return
      first=$(echo "$jobs" | head -1)
      if [ $(( $(date +%s) - $(stat -c %Y "$first" 2>/dev/null || date +%s) )) -lt "${RUNQ_BATCH_MAX_WAIT:-1800}" ]; then
        p=$(basename "$first" | cut -d_ -f1)
        cur=$(awk '{print $2}' "${RUNQ_EXE_REF:-$HOME/gta/ext/VIctory/target/release/victory.ref}" 2>/dev/null)
        for j in $(echo "$jobs" | grep "/${p}_"); do
          if [ -n "$cur" ] && grep -qE -- "--job ($cur|-) " "$j"; then echo "$j"; return; fi
        done
      fi
      echo "$first"
    }
    while :; do
      f=$(pick); [ -z "$f" ] && { sleep 15; continue; }
      b=$(basename "$f")
      # claim it: only one mv wins (a second daemon, or `runq ls` racing, cannot run it twice)
      mv "$f" "$Q/running/$b" 2>/dev/null || continue
      LINES=$(grep -cv '^\s*$' "$Q/running/$b"); LABEL=$(sed -n 1p "$Q/running/$b"); CMD=$(sed -n 2p "$Q/running/$b")
      if [ "$LINES" != 2 ] || [ "${LABEL#LABEL=}" = "$LABEL" ] || [ -z "${CMD// /}" ]; then
        echo "$(date +%H:%M) BAD JOB $b: not two lines LABEL=<label> / <command> (runq.sh add writes them); moved to .runq/bad" >> $H/runq_history.txt
        mv "$Q/running/$b" "$Q/bad/"; continue
      fi
      LABEL=${LABEL#LABEL=}
      OUT=$Q/done/${b%.job}.out; S=$(date +%H:%M)
      (cd $HOME/gta && RUNQ_INSIDE=1 eval "$CMD") > "$OUT" 2>&1; RC=$?
      mv "$Q/running/$b" "$Q/done/"
      echo "$S-$(date +%H:%M) rc=$RC $(eval echo "$LABEL") | $(grep -v '^\s*$' "$OUT" | tail -1 | cut -c1-220) | $OUT" >> $H/runq_history.txt
      # A failed merge (or any failing non-run job) holds the rest of the queue: later runs would test the wrong code.
      if [ $RC -ne 0 ] && echo "$CMD" | grep -q merge_batch; then
        mkdir -p "$Q/held"; mv "$Q"/*.job "$Q/held/" 2>/dev/null
        echo "$(date +%H:%M) QUEUE HELD after failed merge; jobs moved to .runq/held (move back to release)" >> $H/runq_history.txt
      fi
    done;;
  *) sed -n 2,9p "$0";;
esac
}; exit
