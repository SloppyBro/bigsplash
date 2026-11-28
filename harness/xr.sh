#!/bin/bash
echo "Copilot is disabled (user decision 2026-11-25); use Fable/Claude agents"; exit 1
# Launch a Copilot CLI research agent in its own sandbox folder (outside the project; no project context).
#   usage: xr.sh <name> <prompt-file>     -> %USERPROFILE%\xresearch\<name>\{REPORT.md, session.log}
# Model runs remotely; local footprint is one light process. Shell commands are OS-sandboxed (--sandbox).
set -u
N=$1; P=$2; D=$HOME/xresearch/$N
if grep -qiE "(^|[^a-z])gta|rockstar|scarlett|leonida|vice ?city|grand theft" "$P"; then echo "REFUSED: $P contains project-identifying words"; exit 1; fi
mkdir -p "$D"; cp "$P" "$D/PROMPT.md"
cd "$D" && nohup copilot -p "$(cat PROMPT.md)" -C "$(cygpath -w "$D")" \
  --model "${XR_MODEL:-claude-opus-5.5}" --reasoning-effort "${XR_EFFORT:-high}" \
  --sandbox --allow-tool write --allow-tool 'shell' --allow-all-urls --no-custom-instructions --no-ask-user --disable-client-telemetry \
  --share "$(cygpath -w "$D")\session.md" > "$D/session.log" 2>&1 &
echo "started $N (pid $!) in $D"
