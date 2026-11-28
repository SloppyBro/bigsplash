#!/bin/bash
# OWNER: dlss. Exclusive card job: `victory dlss-check` (no title) with local/dlss's diag exe.
#   usage (runq): bash harness/dlss_check.sh [mode]
#   mode crash (27 Nov): 1) VICTORY_SL_DROP_PROXY=1 (old behaviour, expected crash) 2) the fix (expected PASS)
#   mode ratio (default): frame generation's frames shown per rendered, paced at 20 fps and at 14 fps (the game's
#     rate in the smoke), Streamline's information lines in the log (VICTORY_STREAMLINE_LOG=2); PASS needs >= 1.8.
# The exclusive slot is taken once for all runs (gamelock waits outside the per-run timeout).
{
H=$HOME/gta/harness; E=$HOME/gta/ext/vg6-dlss/target/diag/victory.exe; MODE=${1:-ratio}
if [ "${DLSS_CHECK_INNER:-}" != 1 ]; then
  DLSS_CHECK_INNER=1 GAMELOCK_EXCLUSIVE=1 exec bash $H/gamelock.sh bash $H/dlss_check.sh "$MODE"
fi
export VICTORY_STREAMLINE_DIR='%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64' VICTORY_DLSS=quality VICTORY_FRAMEGEN=1
run() { # run <name> <frames> <fps> [env...]
  local name=$1 frames=$2 fps=$3; shift 3
  local s; s=$(date +%s)
  env "$@" timeout 240 "$E" dlss-check --frames "$frames" --fps "$fps" > $H/test_out/dlss_check_$name.log 2>&1
  local rc=$?
  local verdict; verdict=$(grep -aE "dlss-check: (PASS|FAIL)" $H/test_out/dlss_check_$name.log | tail -1)
  local crash; crash=$(grep -aoE "exception 0xc0000005 at [^ ]+" $H/test_out/dlss_check_$name.log | head -1)
  local ratio; ratio=$(grep -aE "frames shown per rendered over" $H/test_out/dlss_check_$name.log | tail -1)
  echo "$name: rc=$rc $(( $(date +%s) - s )) s ${verdict:-no verdict} ${crash} ${ratio}"
}
if [ "$MODE" = crash ]; then
  run old 120 0 VICTORY_SL_DROP_PROXY=1
  run fixed 120 0
else
  run fg20 300 20 VICTORY_STREAMLINE_LOG=2
  run fg14 200 14
fi
exit 0
}
