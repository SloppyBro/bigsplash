#!/bin/bash
# OWNER: port lane (lead, 2026-11-26). Other lanes send changes to port; nobody else writes this file.
# One command from code to verdict for victory-gta6.
#   vg6_try.sh <ref|-> <label> [N=3] [VAR=value ...]
# Queues ONE runq job that builds <ref> (vg6_build.sh; "-" = keep the current run exe) and then makes N runs
# <label>1..<label>N back to back (vg6_run.sh), each from a fresh copy of the reference save (VG6_SAVE, default
# harness/ref/save_menu_v1) with the fixed key script (harness/ref/vg6_keys.txt) and VICTORY_CAPTURE_WORLD=1; then waits
# for the job and runs vg6_judge.py on the N runs (verdict lines + summary, also appended to vg6_history.txt).
# Build + runs sit in one job, so no other lane's build can swap the exe between our runs.
# Extra VAR=value go to every run (switches under test). VG6_SECS (default from ref/vg6_secs.txt) = run length.
# VG6_BUILD=release: build with cargo --release --features scripted instead of the diag profile (see vg6_build.sh).
# Default switches: ref/vg6_default_env.txt (read at job start; VG6_NO_DEFAULTS=1 leaves them out).
# VG6_QUICK=1: screening mode (~2 min a run instead of ~5): keys ref/vg6_keys_quick.txt (Enter taps through the start
#   screens, Enter holds from the first 3D frame to skip the opening cutscene, camera turn + step back at world+16 s),
#   game stopped 25 s after the gameplay scene shows (quick_watch.py: first bright frame after the loading screen that
#   follows the skipped cutscene, ~world+65..80 s; cap world+150) (VG6_QUICK_KILL), no builds start beside it, warm-up runs 90 s; judged with --quick
#   (perf, still vs moved frame, real-ref score of the scene reached; no anchor). Full 290 s mode stays for final judging.
# VG6_QUICK=credits: a New Game run for the opening credits (use VG6_SAVE=$H/ref/save_empty: no save, a scratch copy):
#   Enter taps 8..150 s through the first-run setup screens (taps never skip the cutscene), stopped at world+210 s; the judge's "credits" scores it vs ref/real/credits.
# Keep N <= 5 (the run slot is shared). VG6_PRIO=0-9 = runq priority (default 5).
# Deliverables (deliverable_check.py, after the judge): VG6_EXPECT=<list> (env, or as a VAR=value argument) of
#   capsule:<dir> | shot:<dir>[:one] | scene:<name>[:<n>] | frames:<n>; defaults from the switches: VICTORY_CAPSULE ->
#   capsule, VICTORY_SHOT -> shot (":one" with VICTORY_SHOT_ONE_FRAME=1), VG6_SCENES_UPTO -> scene. A miss appends
#   "DELIVERABLE MISSING <kind> <why> (<label>)" to vg6_history.txt and the job exits rc 4.
# VG6_LIVE_AT="f1900:VICTORY_PLACED_FILLS=0;f2600:VICTORY_PLACED_FILLS=1": switches changed at those frames inside each run
#   (same as a VICTORY_LIVE_AT=... argument); the judge then prints LIVE lines per side (TOOLS.md "In-run A/B").
set -u
{ # whole body parsed before it runs: editing this file cannot break a run in progress
H=$HOME/gta/harness
if [ "${1:-}" = "--job" ]; then   # inside the runq job
  shift; REF=${1:-}; LABEL=${2:-}; N=${3:-}; shift 3 2>/dev/null || shift $#
  # REVIEW_CODE2 #5 (look lane, 2026-11-26): whatever ends the job (an error, an unset variable under set -u, a signal),
  # the caller's wait loop is released; a malformed job fails loudly instead of running nothing with rc 0.
  [ -n "$LABEL" ] || { echo "TRY: --job without a label"; exit 2; }
  trap 'touch $H/.runq/try_$LABEL.done' EXIT
  case "$N" in [1-5]) ;; *) echo "TRY $LABEL: N='$N' is not 1-5 (job line: --job <ref> <label> <N> [VAR=value ...])"; exit 2;; esac
  QUICK=${QUICK:-0}; KEYS=${KEYS:-@ref}; SECS=${SECS:-@ref}; SAVE=${SAVE:-$H/ref/save_menu_v1}; EXPECT=${EXPECT:-}
  : > $H/test_out/try_$LABEL.txt   # #16: this job's lines only (an earlier try's JUDGE lines are not this one's)
  QX=(); if [ "$QUICK" != 0 ]; then QK=25; QC=150; QF=quick; [ "$QUICK" = credits ] && { QK=9999; QC=210; QF=credits; }
    QX=(VG6_QUICK_KILL=$QK VG6_QUICK_CAP=$QC); export VG6_WARM_SECS=${VG6_WARM_SECS:-90}
    [ "$KEYS" = "@ref" ] && KEYS=$(tr -d ' \r\n' < $H/ref/vg6_keys_$QF.txt); [ "$SECS" = "@ref" ] && SECS=$((QC + 190)); fi
  [ "$KEYS" = "@ref" ] && KEYS=$(tr -d ' \r\n' < $H/ref/vg6_keys.txt)
  [ "$SECS" = "@ref" ] && SECS=$(tr -d ' \r\n' < $H/ref/vg6_secs.txt)
  DEFS=(); [ "${NODEFS:-0}" != 1 ] && mapfile -t DEFS < <(grep -vE '^\s*(#|$)' $H/ref/vg6_default_env.txt 2>/dev/null | tr -d '\r')
  # Diagnostic runs (a capsule or a frame shot asked for): the title's hang watchdog off, as their long frames trip it.
  # Play and timing runs keep it. An explicit VICTORY_TITLE_WATCHDOG=... among the switches wins (it comes later).
  case " $* " in *" VICTORY_CAPSULE"*|*" VICTORY_SHOT="*|*" VICTORY_RECORD="*) DEFS+=(VICTORY_TITLE_WATCHDOG=0);; esac
  # Frame recordings record every direct list from its reset, not only once armed (lead 11-27: gs2_intro missed a
  # 323-texture streaming upload list that was open across the arming). An explicit VICTORY_RECORD_ALWAYS=0 wins.
  case " $* " in *" VICTORY_RECORD="*) DEFS+=(VICTORY_RECORD_ALWAYS=1);; esac
  # CGBJ-based refs (local/cgbase, descendants of f4b48ad): CGBJ's launcher switch set and its own cache dir
  # (ref/cgbase_env.txt; no ambient) and the Series S profile by default (VG6_RUN_ARGS='--console series-x' for X).
  if [ "$REF" != "-" ] && git -C $HOME/gta/ext/victory-gta6 merge-base --is-ancestor f4b48ad "$REF" 2>/dev/null; then
    mapfile -t CGDEFS < <(grep -vE '^\s*(#|$)' $H/ref/cgbase_env.txt | tr -d '\r'); DEFS=("${CGDEFS[@]}" "${DEFS[@]}")
    # The profile: Series S unless the switches name one (VG6_RUN_ARGS='--console series-x' for X; lead 11:50:
    # cgpair1 ran on X by default and was compared with Series S runs).
    case " $* " in *" VG6_RUN_ARGS="*) ;; *) DEFS+=('VG6_RUN_ARGS=--console series-s');; esac
  fi
  # The shader corpus refresh (laptop lane): builds that write only new programs (856956b) save every shader to
  # ext/shader_dumps; older ones would rewrite all ~2,700 files, so they are left out.
  if [ "$REF" != "-" ] && { git -C $HOME/gta/ext/victory-gta6 merge-base --is-ancestor 856956b "$REF" 2>/dev/null || git -C $HOME/gta/ext/victory-gta6 merge-base --is-ancestor 52e63e3 "$REF" 2>/dev/null; }; then
    case " $* " in *" VICTORY_SHADER_SAVE="*) ;; *) DEFS+=('VICTORY_SHADER_SAVE=%USERPROFILE%/gta/ext/shader_dumps');; esac
  fi
  if [ "$REF" != "-" ]; then VG6_BUILD=${VG6_BUILD:-diag} bash $H/vg6_build.sh "$REF" || { echo "TRY $LABEL: build failed"; exit 2; }; fi
  # Pre-flight (ARCH_V2 P2, preflight.sh): the exe is the ref's, the gate verdict, known-crash rules. Refused = no game.
  bash $H/preflight.sh "$REF" "${DEFS[@]}" "$@" | tee -a $H/test_out/try_$LABEL.txt
  if [ "${PIPESTATUS[0]}" = 3 ]; then echo "TRY $LABEL: refused by pre-flight (VG6_PREFLIGHT=warn to run anyway)" | tee -a $H/test_out/try_$LABEL.txt; exit 3; fi
  # runargs <i>: the job's switches for run i. With N > 1 every run gets its own capsule and shot folder (<dir>_r<i>), so
  # run i is never checked against another run's files (REVIEW_CODE2 #2).
  runargs() {
    local a; RA=()
    for a in "$@"; do
      if [ "$N" -gt 1 ]; then case "$a" in VICTORY_CAPSULE=*|VICTORY_SHOT=*|VICTORY_INPUT_LOG=*) a="${a}_r$RI";; esac; fi
      RA+=("$a")
    done
  }
  REFUSED=0
  for RI in $(seq $N); do
    runargs "$@"
    bash $H/vg6_run.sh "$LABEL$RI" "$SECS" VG6_SAVE="$SAVE" VICTORY_KEYS="$KEYS" VICTORY_CAPTURE_WORLD=1 VICTORY_CAPTURE_FRAMES=1 "${QX[@]}" "${DEFS[@]}" "${RA[@]}"
    RRC=$?
    # #16: a run refused at once (2: build, 3: bad ref or save folder) is not judged as if it ran
    case $RRC in 2|3) echo "TRY $LABEL: run $LABEL$RI refused by vg6_run.sh (rc $RRC); no more runs" | tee -a $H/test_out/try_$LABEL.txt; N=$((RI - 1)); REFUSED=1; break;; esac
  done
  [ "$N" -ge 1 ] || exit 3
  # judge here, inside the job, so every queued run gets its verdict however it was queued
  python $H/vg6_judge.py $([ "$QUICK" != 0 ] && echo --quick) $(for i in $(seq $N); do printf "%s%s " "$LABEL" "$i"; done) >> $H/test_out/try_$LABEL.txt 2>&1
  grep "^JUDGE " $H/test_out/try_$LABEL.txt | tail -$N
  # deliverables: what the run was for must exist (deliverable_check.py; rc 4 on a miss)
  MISS=0
  for RI in $(seq $N); do
    runargs "$@"
    EXP=(); [ -n "$EXPECT" ] && EXP+=("$EXPECT")
    ONE=; for a in "${RA[@]}"; do [ "$a" = VICTORY_SHOT_ONE_FRAME=1 ] && ONE=:one; done
    # A capsule run uses VICTORY_SHOT only as the scene trigger (capture builds take no frame shot):
    # its deliverable is the capsule, not a shot.
    CAPRUN=; for a in "${RA[@]}"; do case "$a" in VICTORY_CAPSULE=*) CAPRUN=1;; esac; done
    for a in "${RA[@]}"; do case "$a" in
      VG6_EXPECT=*) EXP+=("${a#VG6_EXPECT=}");;
      # console-inputs capsules (VICTORY_CAPSULE_AFTER=0, the golden set) owe no after events: capsule:<dir>:inputs
      VICTORY_CAPSULE=*) case " ${RA[*]} " in *" VICTORY_CAPSULE_AFTER=0 "*) EXP+=("capsule:${a#VICTORY_CAPSULE=}:inputs");; *) EXP+=("capsule:${a#VICTORY_CAPSULE=}");; esac;;
      VICTORY_SHOT=*) [ -n "$CAPRUN" ] || EXP+=("shot:${a#VICTORY_SHOT=}$ONE");;
      VG6_SCENES_UPTO=*) EXP+=("scene:${a#VG6_SCENES_UPTO=}");;
    esac; done
    [ ${#EXP[@]} -gt 0 ] || continue
    OUTD=$(python $H/deliverable_check.py "$LABEL$RI" "${EXP[@]}" 2>&1) || MISS=1
    echo "$OUTD" | tee -a $H/test_out/try_$LABEL.txt | grep "^DELIVERABLE MISSING" | while read -r l; do echo "$(date +%H:%M) $l ($LABEL$RI)" >> $H/vg6_history.txt; done
  done
  if [ $MISS = 1 ]; then echo "TRY $LABEL: $N runs done, DELIVERABLE MISSING (vg6_history.txt)"; exit 4; fi
  # VICTORY_CAPSULE runs: a capture whose trigger was never reached leaves no events.jsonl.
  # Said loudly (history + job line, rc 3) so a silent miss cannot pass as a capture (cap3b, cap3c).
  runargs "$@"   # (the last run's folders)
  CAPDIR=""; for a in "${RA[@]}"; do case "$a" in VICTORY_CAPSULE=*) CAPDIR=$(cygpath -u "${a#VICTORY_CAPSULE=}");; esac; done
  # (VICTORY_CAPSULE_TRACE runs write trace.txt, not dispatches.)
  if [ -n "$CAPDIR" ] && [ ! -s "$CAPDIR/trace.txt" ] && ! grep -q '"type":"dispatch"' "$CAPDIR/events.jsonl" 2>/dev/null; then
    WHY="no dispatch event in $CAPDIR/events.jsonl"; [ -s "$CAPDIR/events.jsonl" ] || WHY="no events.jsonl in $CAPDIR (trigger not reached?)"
    echo "$(date +%H:%M) CAPTURED NOTHING $LABEL: $WHY" >> $H/vg6_history.txt
    echo "TRY $LABEL: $N runs done, CAPTURED NOTHING ($WHY)"; exit 3
  fi
  # A capsule the game never closed (it died or was killed mid-capture): no index, read-backs lost (cap3f).
  if [ -n "$CAPDIR" ] && [ ! -s "$CAPDIR/trace.txt" ] && [ ! -f "$CAPDIR/index.json" ]; then
    echo "$(date +%H:%M) CAPTURE INCOMPLETE $LABEL: $CAPDIR was never closed (no index.json)" >> $H/vg6_history.txt
    echo "TRY $LABEL: $N runs done, CAPTURE INCOMPLETE ($CAPDIR never closed)"; exit 3
  fi
  [ $REFUSED = 1 ] && { echo "TRY $LABEL: $N runs done, then a run was refused (rc 3)"; exit 3; }
  echo "TRY $LABEL: $N runs done"; exit 0
fi
[ $# -ge 2 ] || { sed -n 2,10p "$0"; exit 1; }
REF=$1; LABEL=$2; shift 2; N=3; case "${1:-}" in [0-9]*) N=$1; shift;; esac
# VG6_LIVE_AT (in-run A/B): passed to every run as VICTORY_LIVE_AT (the build must have victory-gpu live.rs, local/cg-live)
[ -n "${VG6_LIVE_AT:-}" ] && set -- "$@" "VICTORY_LIVE_AT=$VG6_LIVE_AT"
# Pin the ref to its commit now: a branch moved while the job waits must not change what it builds (cap3f). The job
# carries the SHA; the branch name stays in the label and goes to the build as VG6_REF_NAME (logs, history).
REFNAME=$REF
if [ "$REF" != "-" ]; then
  REF=$(git -C $HOME/gta/ext/victory-gta6 rev-parse --verify -q "$REF^{commit}") || { echo "vg6_try: unknown ref $REFNAME"; exit 1; }
fi
[ "$N" -le 5 ] || { echo "N=$N > 5: split it"; exit 1; }
# queued as a plain vg6_try line: the daemon is already running it, so run the job here (else it would wait on itself);
# the arguments are parsed and the ref pinned as for a queued job (REVIEW_CODE2 #5).
if [ -n "${RUNQ_INSIDE:-}" ]; then env VG6_REF_NAME="$REFNAME" EXPECT="${VG6_EXPECT:-}" QUICK="${VG6_QUICK:-0}" SAVE="${VG6_SAVE:-$H/ref/save_menu_v1}" KEYS="${VG6_KEYS:-@ref}" SECS="${VG6_SECS:-@ref}" NODEFS="${VG6_NO_DEFAULTS:-0}" VG6_BUILD="${VG6_BUILD:-diag}" bash "$0" --job "$REF" "$LABEL" "$N" "$@"
  exit $?; fi
# #25: a second try of a label whose job still waits would share its done marker and try file
if grep -lq -- "--job [^ ]* $LABEL [0-9]" $H/.runq/*.job 2>/dev/null; then echo "vg6_try: a job for label $LABEL is already queued (runq.sh ls)"; exit 1; fi
export SAVE=${VG6_SAVE:-$H/ref/save_menu_v1}
export KEYS=${VG6_KEYS:-@ref}   # @ref: read ref/vg6_keys.txt when the job starts
export SECS=${VG6_SECS:-@ref}
rm -f $H/.runq/try_$LABEL.done
# runq stores the command line (printf %q), the environment goes in as an env prefix
bash $H/runq.sh add -p "${VG6_PRIO:-5}" "vg6try $LABEL x$N ($REFNAME$([ "$REF" != - ] && echo " @${REF:0:9}"))" env VG6_REF_NAME="$REFNAME" EXPECT="${VG6_EXPECT:-}" QUICK="${VG6_QUICK:-0}" SAVE="$SAVE" KEYS="$KEYS" SECS="$SECS" NODEFS="${VG6_NO_DEFAULTS:-0}" VG6_BUILD="${VG6_BUILD:-diag}" bash $H/vg6_try.sh --job "$REF" "$LABEL" "$N" "$@"
echo "waiting for the job (runq.sh ls shows the queue)..."
while [ ! -f $H/.runq/try_$LABEL.done ]; do sleep 20; done
grep "^JUDGE " $H/test_out/try_$LABEL.txt | tail -$N   # judged inside the job
}; exit
