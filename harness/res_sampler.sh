#!/bin/bash
# Per-run resource samplers (vg6_run.sh): start <label> | stop <label>
#   ext/res_<label>.csv  : 1 s timeline of process/system/video memory (res_sampler.ps1; columns in its header)
#   ext/pcie_<label>.txt : nvidia-smi dmon -s putm -d 1 -o T (sm%, mem%, power, rxpci/txpci MB/s, fb/bar1 MB)
# Light, token-free; both stop when "stop" is called (or within ~2 s after the stop file appears).
set -u
EXT=$HOME/gta/ext; H=$HOME/gta/harness; L=$2; ST=$H/test_out/.res_stop_$L; PIDS=$H/test_out/.res_pids_$L
case "$1" in
  start)
    rm -f "$ST"
    nvidia-smi dmon -s putm -d 1 -o T > $EXT/pcie_$L.txt 2>&1 & echo "$! $(cat /proc/$!/winpid 2>/dev/null)" > "$PIDS"
    powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w $H/res_sampler.ps1)" "$(cygpath -w $EXT/res_$L.csv)" \
      "$(cygpath -w "$ST")" "$(cygpath -w $H/.slots)" > /dev/null 2>&1 & echo $! >> "$PIDS";;
  stop)
    touch "$ST"; sleep 3
    W=$(head -1 "$PIDS" 2>/dev/null | awk '{print $2}')
    [ -n "$W" ] && taskkill //F //PID $W > /dev/null 2>&1   # dmon ignores the MSYS kill: its Windows pid
    for p in $(awk '{print $1}' "$PIDS" 2>/dev/null); do kill $p 2>/dev/null; done
    rm -f "$PIDS" "$ST";;
esac
