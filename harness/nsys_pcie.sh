#!/bin/bash
# Nsight Systems wrapper for one victory run (vshader lane): DX12 workloads with their markers, WDDM, and GPU metrics
# (PCIe read/write throughput, SM activity) sampled at 10 kHz for NSYS_DUR s (default 5), starting NSYS_DELAY s
# (default 200: steady cell play) after launch. The app is ended when the collection ends (the report is written
# before the run's timeout). Output: ext/caps/<NSYS_OUT, default pcie1>.nsys-rep.
#   use: VG6_WRAP="bash $HOME/gta/harness/nsys_pcie.sh" (vg6_run.sh puts it before the exe and its args)
# GPU metrics need access to the GPU performance counters: an elevated run, or the NVIDIA setting "allow access to
# the GPU performance counters to all users" (ERR_NVGPUCTRPERM). Without it nsys stops at start with that error.
# NSYS_METRICS=0: without the GPU metrics (no counter access needed; DX12 workloads and markers only).
# The WDDM trace needs elevation or Performance Log Users; without it nsys drops it with a warning.
N="/c/Program Files/NVIDIA Corporation/Nsight Systems 2026.6.1/target-windows-x64/nsys.exe"
mkdir -p $HOME/gta/ext/caps
M=(--gpu-metrics-devices=all --gpu-metrics-set=ad10x --gpu-metrics-frequency=10000)
[ "${NSYS_METRICS:-1}" = 0 ] && M=()
exec "$N" profile --trace=dx12-annotations,wddm --dx12-gpu-workload=individual "${M[@]}" \
  --sample=none --cpuctxsw=none --delay="${NSYS_DELAY:-200}" --duration="${NSYS_DUR:-5}" --kill=true \
  -f true -o "%USERPROFILE%/gta/ext/caps/${NSYS_OUT:-pcie1}" "$@"
