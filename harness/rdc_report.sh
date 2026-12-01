#!/bin/bash
# Report of a RenderDoc capture of the host D3D12 stream: per-event GPU durations (top 50), draws per pass, render
# targets, final image + the targets of the most expensive passes as PNG. Output dir <rdc>_report/ (report.txt,
# events.tsv, passes.tsv, *.png).   usage: rdc_report.sh <capture.rdc> [--out DIR] [--top N] [--targets N]
# Replays on the real GPU: takes a gamelock slot (it must not overlap a judged run); see rdc_report.py.
set -u
[ $# -ge 1 ] || { sed -n 2,5p "$0"; exit 1; }
GAMELOCK_LABEL="rdc_report $(basename "$1")" bash $HOME/gta/harness/gamelock.sh \
  $HOME/gta/tools-venv/Scripts/python.exe -I $HOME/gta/harness/rdc_report.py "$(cygpath -w "$1")" "${@:2}"
