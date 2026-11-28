#!/bin/bash
# Card attempt 1 of 2 (lead, 2026-11-26): recp's LOAD only on the desktop card, to name the step that loses the device.
# --until 0:0 turns every command after the frame's first into barriers, so the frame itself does almost nothing.
# With --breadcrumbs + --debug-layer (cgbase 5889099+): step lines, and on loss DRED's fault + stopped op + messages.
# Exclusive runq job only.   usage: bash harness/rec_card1.sh
EXE=$HOME/gta/ext/vg6-cg/target/diag/victory.exe; OUT=$HOME/gta/ext/records/recp/card1
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
mkdir -p $OUT; s=$(date +%s)
timeout 600 "$EXE" replay %USERPROFILE%/gta/ext/records/recp --loops 1 --until 0:0 --breadcrumbs --debug-layer > $OUT/card1.txt 2>&1
rc=$?; echo "card1 rc=$rc took $(( $(date +%s) - s )) s" | tee -a $OUT/steps.txt
grep -E "^replay: |removed reason|debug layer|page fault|inside|stopped at op|Error" $OUT/card1.txt | head -40
