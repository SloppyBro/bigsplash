#!/bin/bash
echo "Copilot is disabled (user decision 2026-11-25); use Fable/Claude agents"; exit 1
# Feedback loop with a sandboxed Copilot job: hand it what we found when testing its deliverable, it iterates.
#   usage: xr_iter.sh <name> <feedback-file>
#   -> copies the feedback into %USERPROFILE%\xresearch\<name>\FEEDBACK_<n>.md and starts a new Copilot run in the
#      same folder (its code, NOTES/REPORT and earlier feedback are its memory). It must answer in CHANGES_<n>.md.
# The feedback goes into the sandbox, so it gets the same check as a prompt: no project-identifying words. Write it
# generically ("a translator running console RDNA2 workloads"): test results, failing cases, error text, small
# synthetic repros. Never paste title data, dumps, addresses from captures or our code.
set -u
N=$1; F=$2; D=$HOME/xresearch/$N
[ -d "$D" ] || { echo "no sandbox job $N"; exit 1; }
if grep -qiE "(^|[^a-z])gta|rockstar|scarlett|leonida|vice ?city|grand theft|lucia|victory" "$F"; then echo "REFUSED: $F contains project-identifying words"; exit 1; fi
if pgrep -f "copilot.*xresearch.$N" >/dev/null 2>&1; then echo "REFUSED: $N is still running"; exit 1; fi
I=1; while [ -f "$D/FEEDBACK_$I.md" ]; do I=$((I+1)); done
cp "$F" "$D/FEEDBACK_$I.md"
P="Iteration $I of this task. Your original brief is PROMPT.md; your earlier work (code, NOTES.md, REPORT.md, any CHANGES_*.md) is in this folder. An integrator tested your deliverable and wrote FEEDBACK_$I.md. Read it, reproduce each problem with a test where you can, fix it, re-run all tests, and write CHANGES_$I.md: per feedback item what you changed, the test that covers it, and anything you could not fix and why. Keep REPORT.md current. Same constraints as the original brief."
cd "$D" && nohup copilot -p "$P" -C "$(cygpath -w "$D")" \
  --model "${XR_MODEL:-claude-opus-5.5}" --reasoning-effort "${XR_EFFORT:-high}" \
  --sandbox --allow-tool write --allow-tool 'shell' --allow-all-urls --no-custom-instructions --no-ask-user --disable-client-telemetry \
  --share "$(cygpath -w "$D")\session_$I.md" > "$D/session_$I.log" 2>&1 &
echo "iteration $I of $N started (pid $!); answer will be $D/CHANGES_$I.md"
