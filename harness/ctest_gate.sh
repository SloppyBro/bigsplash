#!/bin/bash
# ctest gate (rung 1 of the test ladder): run the runtime's ctest in a worktree's build, excluding the quarantined
# label, and print ONE summary line (also appended to harness/ctest_history.txt). Needs a built tree (all targets).
#   usage: ctest_gate.sh [wt=wt-boot] [extra ctest args...]     e.g. ctest_gate.sh wt-io -R xg_
# Quarantined tests (real bugs, tracked in harness/TEST_QUARANTINE.md) carry the ctest label 'quarantine'; run them
# with CTEST_GATE_ALL=1. Skipped tests (no game files, no host device) are not failures.
set -u
WT=${1:-wt-boot}; shift || true
G=$HOME/gta; B=$G/$WT/runtime/build
CTEST="/c/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/ctest.exe"
LOG=$G/harness/test_out/ctest_${WT}_$(date +%m%d_%H%M%S).log
EXCL=(-LE quarantine); [ -n "${CTEST_GATE_ALL:-}" ] && EXCL=()
CMAKE="${CTEST%/ctest.exe}/cmake.exe"
# Build every target first (tests included) so the gate never reports on missing test executables.
if [ "${CTEST_GATE_BUILD:-1}" = 1 ]; then
  # Same build environment as smoke.sh (vcvars64 + Vulkan SDK), but every target.
  WIN_W=$(cygpath -w "$G/$WT")
  bash $HOME/gta/harness/buildlock.sh powershell -NoProfile -c "\$env:VULKAN_SDK='C:\VulkanSDK\1.4.363.0'; Set-Location '$WIN_W'; \$vc='C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat'; cmd /c \"\`\"\$vc\`\" >nul 2>&1 && cmake --build runtime/build -j ${CTEST_GATE_BUILD_J:-2} ${CTEST_GATE_TARGETS:+--target $CTEST_GATE_TARGETS} 2>&1\"" > "${LOG%.log}_build.log" 2>&1
  if grep -q "BUILDLOCK: PREEMPTED" "${LOG%.log}_build.log"; then
    echo "$(date +%H:%M) $WT PREEMPTED (critical-path build took the lock; rerun the gate)" | tee -a "$G/harness/ctest_history.txt"; exit 75
  fi
  if grep -qE " error |FAILED:|fatal error" "${LOG%.log}_build.log"; then
    echo "$(date +%H:%M) $WT BUILD-FAIL (see ${LOG%.log}_build.log)" | tee -a "$G/harness/ctest_history.txt"; exit 2
  fi
fi
X=$G/harness/.slots/EXCLUSIVE   # never run the tests during an exclusive judged game run
W=$G/harness/.slots/EXCL_WANT
while { [ -f "$X" ] && kill -0 "$(cat "$X" 2>/dev/null)" 2>/dev/null; } || { [ -f "$W" ] && kill -0 "$(cat "$W" 2>/dev/null)" 2>/dev/null; }; do sleep 10; done
# Memory guard: kill any single test process past CTEST_GATE_MAX_GB (default 16) private bytes; a runaway test once
# took the machine to 131 GB. Killed tests show up as failures, and the kill is logged.
( while sleep 2; do
    powershell -NoProfile -c "Get-Process | ? { \$_.Path -like '*\runtime\build\*' -and \$_.Name -ne 'gta6rt' -and \$_.PrivateMemorySize64 -gt ${CTEST_GATE_MAX_GB:-16}GB } | % { Write-Output (\$_.Name+' '+[int](\$_.PrivateMemorySize64/1GB)+'GB'); Stop-Process -Id \$_.Id -Force }" 2>/dev/null | sed "s/^/$(date +%H:%M) MEMGUARD killed /" >> "${LOG%.log}_memguard.log"
  done ) & GUARD=$!
cd "$B" && "$CTEST" -j "${CTEST_GATE_J:-6}" --timeout "${CTEST_GATE_TIMEOUT:-600}" "${EXCL[@]}" "$@" > "$LOG" 2>&1
RC=$?
kill $GUARD 2>/dev/null
SUM=$(grep -E "tests passed" "$LOG" | tail -1)
FAILS=$(sed -n '/The following tests FAILED:/,$p' "$LOG" | grep -E '^[[:space:]]+[0-9]+ - ' | sed 's/^ *[0-9]* - //; s/ (.*//' | tr '\n' ' ')
SKIPS=$(sed -n '/The following tests did not run:/,/The following tests FAILED:/p' "$LOG" | grep -cE '^[[:space:]]+[0-9]+ - ')
LINE="$(date +%H:%M) $WT $(git -C "$G/$WT" rev-parse --short HEAD) | ${SUM:-no summary (rc=$RC)} | skipped ${SKIPS} | failed: ${FAILS:-none} | $LOG"
echo "$LINE" | tee -a "$G/harness/ctest_history.txt"
exit $RC
