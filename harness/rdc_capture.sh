#!/bin/bash
# RenderDoc capture wrapper for vg6_run.sh (VG6_WRAP). Launches the run exe under RenderDoc and captures ONE frame of
# the host D3D12 stream (rdc_capture.py: RenderDoc's own Python API, ExecuteAndInject + QueueCapture).   VG6_WRAP="bash $HOME/gta/harness/rdc_capture.sh <out.rdc> <frame> --"
#   <frame> = present number (the frame numbers of the captures/log; ~1600 = the cell view with the skip keys).
# The game exe stays the firewalled release/victory.exe (it comes after "--" from vg6_run.sh).
# In a warm-up run (VG6_LABEL ends in _warm) the exe runs without RenderDoc and no capture is taken.
# Whatever happens (capture done, timeout, kill), the victory.exe started here is killed on exit, so no game is
# left running on the GPU. Output: the .rdc plus <out>.txt with rdc's own lines.
set -u
OUT=$1; FRAME=$2; shift 2; [ "${1:-}" = "--" ] && shift
if [[ "${VG6_LABEL:-}" == *_warm ]]; then exec "$@"; fi
mkdir -p "$(dirname "$OUT")"
# The game's stderr cannot go straight into the run log (vg6_run.sh holds it open; cmd's ">>" is refused): it goes to
# <out>.game.log and is appended to our stdout (= the run log) when we end.
GLOG="$OUT.game.log"; rm -f "$GLOG"; export VG6_LOG_W="$(cygpath -w "$GLOG")"
cleanup() { taskkill //F //IM victory.exe > /dev/null 2>&1; sleep 2; [ -f "$GLOG" ] && cat "$GLOG" && rm -f "$GLOG"; }
trap cleanup EXIT INT TERM
echo "rdc_capture: $(date +%T) capture frame $FRAME to $OUT"
EXE=$(cygpath -w "$1"); shift
$HOME/gta/tools-venv/Scripts/python.exe -I -u $HOME/gta/harness/rdc_capture.py "$(cygpath -w "$OUT")" "$FRAME" "$EXE" "$@" 2>&1 | tee "$OUT.txt"
RC=${PIPESTATUS[0]}
ls -la "$OUT" 2>/dev/null
echo "rdc_capture: $(date +%T) rc=$RC"
exit $RC
