#!/bin/bash
# Checkpoint regression run (token-free): build + boot <wt> through smoke.sh (run_env.sh: shaders, caches, BCPack
# tables) with the full combo and a scripted walk (A presses -> intro movie -> UI TEXT SIZE -> SUBTITLES -> BRIGHTNESS
# -> FINISH SETUP? -> LEGAL NOTICES), dump the presented frames, and compare them with the local references
# (harness/ref/checkpoints, see checkpoints.py).
#   usage: checkpoints.sh [wt=wt-boot] [seconds=200] [label]   (>= 300 s needs GAMELOCK_HEAVY=1)
# Output: one PASS/FAIL line per checkpoint appended to harness/checkpoint_history.txt, a contact sheet
# test_out/checkpoints/<run>/checkpoints.png (reference | chosen frame), timeline.png of every dumped frame.
# CP_CAPTURE=1: run + ingest + timeline only (to (re)pick references: python checkpoints.py setref <run> name=frame).
# Env: CP_SCRIPT (input script; default A every 4 s from u=2 to u=150, u counting from the title's steady pad polling),
# CP_EVERY (dump every n-th present after the first indexed draw, default 10), CP_COUNT (frames, default 400).
# Extra LEONIDA_* pass through to smoke.sh.
set -u
WT=${1:-wt-boot}; T=${2:-200}; LABEL=${3:-}
G=$HOME/gta; H=$G/harness
STAMP=$(date +%m%d_%H%M%S); RUN=$H/test_out/checkpoints/${WT}_$STAMP; mkdir -p "$RUN/frames"
HASH=$(git -C "$G/$WT" rev-parse --short HEAD)
A=""; for t in $(seq 2 4 150); do A="$A${A:+,}u=$t:A:300"; done
export LEONIDA_INPUT_SCRIPT=${CP_SCRIPT:-$A}
export LEONIDA_TITLE_HEAP_SYNC=1 LEONIDA_GRAPHICS_ROOT_LAYOUT=console LEONIDA_FRAME_PACING=auto
export LEONIDA_DUMP_PRESENT="$(cygpath -w "$RUN/frames")\p.bmp" LEONIDA_DUMP_PRESENT_SKIP=indexed
export LEONIDA_DUMP_PRESENT_EVERY=${CP_EVERY:-10} LEONIDA_DUMP_PRESENT_COUNT=${CP_COUNT:-400}
SMOKE=$(bash "$H/smoke.sh" "$WT" "$T" "CHECKPOINTS $LABEL" | tail -1)
echo "$SMOKE" > "$RUN/smoke.txt"
T0=$(echo "$SMOKE" | grep -o "first DrawIndexedInstanced at t=[0-9.]*" | grep -o "[0-9.]*$")
python "$H/checkpoints.py" ingest "$RUN" --first-t "${T0:-0}" > "$RUN/ingest.log" 2>&1
python "$H/checkpoints.py" sheet "$RUN" > /dev/null 2>&1
if [ -n "${CP_CAPTURE:-}" ]; then echo "captured: $RUN (timeline.png)"; exit 0; fi
STATUS=$(echo "$SMOKE" | grep -o "| [A-Z@0-9a-z=-]* presents" | head -1)
python "$H/checkpoints.py" compare "$RUN" --tag "$WT $HASH ${LABEL:-} [${STATUS:-?}]" 2>"$RUN/compare.log" | tee -a "$H/checkpoint_history.txt"
RC=${PIPESTATUS[0]}
echo "contact sheet: $RUN/checkpoints.png"
exit $RC
