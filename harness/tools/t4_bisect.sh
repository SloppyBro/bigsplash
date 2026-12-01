#!/bin/bash
# Minimal subset of a switch set under which a T4 scenario passes (greedy: drop
# each switch, keep it dropped if the scenario still passes). Usage:
#   bash harness/tools/t4_bisect.sh <test filter> [env file]   (resident lane)
F=$1; ENVF=${2:-$HOME/gta/harness/ref/cgbase_env.txt}
cd $HOME/gta/ext/vg6-cgres || exit 1
mapfile -t S < <(grep -v CACHE_DIR "$ENVF" | grep "=")
pass() { env "$@" VICTORY_D3D12_WARP=1 timeout 600 cargo test --release --features diagnostics -p victory-gpu --lib --target-dir '%USERPROFILE%\gta\ext\vg6-cgres\target' "$F" -- --test-threads=1 2>&1 | grep -q "test result: ok. 1 passed"; }
pass "${S[@]}" || { echo "does not pass with the whole set"; exit 1; }
keep=("${S[@]}")
for s in "${S[@]}"; do
  try=(); for k in "${keep[@]}"; do [ "$k" != "$s" ] && try+=("$k"); done
  if pass "${try[@]}"; then keep=("${try[@]}"); echo "dropped $s"; else echo "needed  $s"; fi
done
echo "MINIMAL: ${keep[*]}"
