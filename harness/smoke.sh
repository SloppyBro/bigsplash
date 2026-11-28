#!/bin/bash
# Smoke gate: build gta6rt in a worktree (Vulkan forced), boot the retail exe for N seconds, print ONE line, append it
# to harness/smoke_history.txt.   usage: smoke.sh <worktree-dir-name> [seconds=90] [label]
# Extra env passes through (e.g. LEONIDA_TITLE_HEAP_SYNC=1). No SKIP_ASSERTS. Logs: %USERPROFILE%\gta\smoke_runs\<wt>_<time>
set -u
WT=$1; T=${2:-90}; LABEL=${3:-}
G=$HOME/gta; H=$G/harness; D=$G/$WT
STAMP=$(date +%m%d_%H%M%S); R=$G/smoke_runs/${WT}_$STAMP; mkdir -p "$R"
HASH=$(git -C "$D" rev-parse --short HEAD)
DIRTY=$(git -C "$D" status --short | grep -v '^??' | wc -l)
# --- build (Vulkan forced; a build without the Vulkan device fails the gate) ---
# SMOKE_BUILD_DIR=<dir, relative to the worktree or absolute> (e.g. $HOME/gta/wt-frame/runtime/build-asan): run that build's gta6rt.exe as it is,
# without building (a sanitizer or other special build made beforehand through buildlock).
WIN_D=$(cygpath -w "$D")
BUILD_DIR=${SMOKE_BUILD_DIR:-runtime/build}
case "$BUILD_DIR" in /*|?:*) EXE="$BUILD_DIR/gta6rt.exe" ;; *) EXE="./$BUILD_DIR/gta6rt.exe" ;; esac
if [ -n "${SMOKE_BUILD_DIR:-}" ]; then
  echo "SMOKE_BUILD_DIR=$SMOKE_BUILD_DIR: prebuilt, not built here" > "$R/build.log"
else
bash $HOME/gta/harness/buildlock.sh powershell -NoProfile -c "\$env:VULKAN_SDK='C:\VulkanSDK\1.4.363.0'; Set-Location '$WIN_D'; \$vc='C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat'; cmd /c \"\`\"\$vc\`\" >nul 2>&1 && cmake -S runtime -B runtime/build -G Ninja -DCMAKE_BUILD_TYPE=RelWithDebInfo -DLEONIDA_REQUIRE_VULKAN=ON -DLEONIDA_SDL3_FETCH=ON -DFETCHCONTENT_SOURCE_DIR_SDL3=%USERPROFILE%/gta/Leonida/runtime/build/_deps/sdl3-src >nul 2>&1 && cmake --build runtime/build -j 4 --target gta6rt gta6rt_tls_host 2>&1\"" > "$R/build.log" 2>&1
if ! grep -q "LEONIDA_VULKAN_DEVICE\|VULKAN" "$D/runtime/build/CMakeCache.txt" || grep -q " error \|FAILED" "$R/build.log"; then
  LINE="$(date +%H:%M) $WT $HASH dirty=$DIRTY $LABEL BUILD-FAIL (see $R/build.log)"
  echo "$LINE" | tee -a "$H/smoke_history.txt"; exit 1
fi
fi
# --- boot ---
cd "$D"
source $HOME/gta/harness/run_env.sh
unset LEONIDA_SKIP_ASSERTS
# Run conditions: a sampler records, every 10 s while this run is up, how many gta6rt.exe run (another game run
# overlapping this one makes it INVALID for judging) and whether a compiler runs; RAM available when it starts.
( : > "$R/samples.txt"; while [ ! -f "$R/.done" ]; do
    n=$(tasklist 2>/dev/null | grep -c "^gta6rt.exe"); c=$(tasklist 2>/dev/null | grep -c "^cl.exe")
    echo "$(date +%s) $n $c" >> "$R/samples.txt"; sleep 10; done ) &
SAMPLER=$!
GAMELOCK_AVAIL_FILE="$R/avail_start" bash $HOME/gta/harness/gamelock.sh ${GAMELOCK_HEAVY:+--heavy} timeout "$T" "$EXE" --run ../exe/game_scarlett_master.exe --game-dir ../GTA6.Xbox.v1.0.2.1 \
  --overlay "$R/overlay" --trace "$R/boot.jsonl" ${SMOKE_TRACE:+--trace-d3d12} > "$R/out.log" 2>&1
RC=$?
touch "$R/.done"; wait $SAMPLER 2>/dev/null
AVAIL_START=$(cat "$R/avail_start" 2>/dev/null)   # gamelock measured it right before the start
L="$R/out.log"
VK=$(grep -c "^\[rt\] d3d12: subgroup sizes" "$L")
PRES=$(grep -o "t=[0-9.]*s [0-9]* presents" "$L" | tail -1 | awk '{print $2}'); LASTT=$(grep -o "t=[0-9.]*s [0-9]* presents" "$L" | tail -1 | awk '{print $1}')
[ -n "${SMOKE_TRACE:-}" ] && PRES=$(grep -c "PresentX ok" "$L")
DRAWS=$([ -n "${SMOKE_TRACE:-}" ] && grep -c "Draw[A-Za-z]* called" "$L" || echo "n/a")
IDX=$(grep -o "first DrawIndexedInstanced[^;]*" "$L" | head -1 | cut -c1-40)
P57=$(grep -o "slot 57 pipelines: [0-9]* calls, [0-9]* real" "$L" | tail -1 | grep -o "[0-9]* real")
EXC=$(python -I tools/boot_trace.py "$R/boot.jsonl" 2>/dev/null | grep -A1 "exceptions:" | grep "code" | grep -v 0x406d1388 | head -1 | sed 's/^ *code //' | cut -c1-70)
[ -z "$EXC" ] && EXC=$(python -I tools/boot_trace.py "$R/boot.jsonl" 2>/dev/null | grep "code 0x" | grep -v 0x406d1388 | tail -1 | sed 's/^ *code //' | cut -c1-70)
REF=$(grep -o "slot [0-9]*[^;]*E_NOTIMPL\|refused[^)]*" "$L" | head -1 | cut -c1-60)
MEAN=$(grep -o "mean BGR [0-9]* [0-9]* [0-9]*" "$L" | sort | uniq -c | sort -rn | head -1 | sed 's/^ *//')
STATUS=$([ $RC -eq 124 ] && echo "ALIVE@${T}s" || echo "exit=$RC")
[ "$VK" = "0" ] && STATUS="NO-VULKAN-DEVICE $STATUS"
# Conditions and stall metrics: concurrent runs (max seen while ours ran), compilers, RAM available at start (the
# first line the runtime logs is close to its start), peak private bytes, longest silence between timed log lines,
# VkPipelines made by t=60 s and t=90 s. A compiler seen while the game ran (cl-samples>0) also makes it INVALID.
CONC=$(awk '$2>=1 {if ($2>m) m=$2} END {print m+0}' "$R/samples.txt" 2>/dev/null)
CL=$(awk '$2>=1 && $3>0 {n++} END {print n+0}' "$R/samples.txt" 2>/dev/null)
PEAK=$(grep -a -o "memory: [0-9]* MB private" "$L" | awk '{if ($2>m) m=$2} END {print m+0}')
GAP=$(grep -a -o "t=[0-9]*\.[0-9]s" "$L" | tr -d 't=s' | awk 'NR>1 && $1-p>g {g=$1-p; at=p} {p=$1} END {printf "%.1fs@%.0fs", g, at}')
VKP() { grep -a -o "t=[0-9.]*s memory:.* [0-9]* VkPipelines made" "$L" | awk -v t="$1" '{v=$1; gsub(/[ts=]/,"",v); if (v+0 <= t) n=$(NF-2)} END {print n+0}'; }
COND="conc=${CONC:-?} cl-samples=${CL:-0} avail@start=${AVAIL_START:-?}GB peak=${PEAK}MB gap=${GAP} vkp60/90=$(VKP 60)/$(VKP 90)"
[ "${CONC:-1}" -gt 1 ] && COND="INVALID(overlap) $COND"
[ "${CL:-0}" -gt 0 ] && [ "${CONC:-1}" -le 1 ] && COND="INVALID(build) $COND"
LINE="$(date +%H:%M) $WT $HASH dirty=$DIRTY $LABEL | $STATUS presents=${PRES:-0}@${LASTT:-?} draws=$DRAWS ${IDX:+idx:$IDX} slot57=${P57:-?} | exc: ${EXC:-none} | first-refusal: ${REF:-none} | frames: ${MEAN:-no dump} | $COND"
echo "$LINE" | tee -a "$H/smoke_history.txt"
{ echo "== $(date +%H:%M) $WT $HASH ${LABEL:-}"; env | grep "^LEONIDA_" | sort; } >> "$H/smoke_env.txt"   # full run settings per history line
# keep logs small: drop the d3d12 trace body, keep [rt] lines and the tail
grep -v "^\[d3d12-trace\]" "$L" > "$R/rt.log"; tail -200 "$L" > "$R/tail.log"; rm -f "$L"
