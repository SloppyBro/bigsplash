#!/bin/bash
# Front-end A/B (exclusive, judged) on the integration tip (wt-boot), 2 rounds interleaved:
#   lazy0 (LEONIDA_LAZY_PIPELINES=0, T s) | default (T s) | nowd (LEONIDA_NO_TITLE_WATCHDOG=1, 240 s)
# All arms: CONSOLE_DEFAULTS=1, LEONIDA_WATCHDOG=5 (thread dumps when presents stop 5 s), THREAD_DUMP_AT_S=150 COUNT=3,
# the same u-script; checkpoint compare per run (harness/checkpoint_history.txt).   usage: ab_lazy.sh [T=200]
set -u
H=$HOME/gta/harness; T=${1:-200}
A=""; for t in $(seq 2 4 122); do A="$A${A:+,}u=$t:A:300"; done
run() {  # seconds, label, env assignments...
  local secs=$1 label=$2; shift 2
  env "$@" CP_SCRIPT="$A" CP_EVERY=10 LEONIDA_XG_CONSOLE_DEFAULTS=1 LEONIDA_WATCHDOG=5 LEONIDA_THREAD_DUMP_AT_S=150 \
    LEONIDA_THREAD_DUMP_COUNT=3 GAMELOCK_HEAVY=1 GAMELOCK_EXCLUSIVE=1 GAMELOCK_PRIO=1 \
    bash $H/checkpoints.sh wt-boot "$secs" "$label" > /dev/null 2>&1
  tail -1 $H/smoke_history.txt
}
for n in 1 2; do
  run "$T" "AB-lazy lazy0 #$n" LEONIDA_LAZY_PIPELINES=0
  run "$T" "AB-lazy default #$n" LEONIDA_AB_ARM=default
  run 240 "AB-lazy nowd #$n" LEONIDA_NO_TITLE_WATCHDOG=1
done
