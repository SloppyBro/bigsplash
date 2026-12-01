#!/bin/bash
# Thin wrapper kept for old job lines: run_vg6.sh <label> [secs] [VAR=value ...] == vg6_run.sh with the same arguments,
# plus VG6_SAVE defaulting to the reference save copy (the user's real save folder is no longer used by runs).
# New jobs: call vg6_run.sh directly (VG6_REF=<ref> carries the build, see its header).
exec env VG6_SAVE="${VG6_SAVE:-$HOME/gta/harness/ref/save_menu_v1}" bash $HOME/gta/harness/vg6_run.sh "$@"
