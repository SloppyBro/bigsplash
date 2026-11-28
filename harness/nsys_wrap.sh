#!/bin/bash
# VG6_WRAP target: runs the game under Nsight Systems for a short steady-state window with GPU metrics (PCIe, SM
# occupancy, memory) and DX12/WDDM tracing. Output: ext/caps/nsys_<time>.nsys-rep. Delay/duration via NSYS_DELAY/NSYS_DUR.
N="/c/Program Files/NVIDIA Corporation/Nsight Systems 2026.6.1/target-windows-x64/nsys.exe"
mkdir -p $HOME/gta/ext/caps
exec "$N" profile --trace=dx12,wddm,osrt --gpu-metrics-devices=all --gpu-metrics-frequency=10000 \
  --delay=${NSYS_DELAY:-215} --duration=${NSYS_DUR:-6} --kill=none \
  -o "%USERPROFILE%\gta\ext\caps\nsys_$(date +%H%M%S)" "$@"
