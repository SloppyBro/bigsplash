#!/bin/bash
# One command, the offline verification loop over a capsule (harness/TOOLS.md "Capsules"):
#   bash harness/capsule_check.sh <capsule dir> [out dir] [from-to]
# 1. interp (CPU, on the laptop: lap.sh, lane "capture" = local/capture's wave_interp): wave_interp diff
#    --dispatch S against the capsule's after events, every captured dispatch (names the divergent store).
#    LOCAL_INTERP=1 runs it on this PC instead.
# 2. card (GPU): every captured dispatch (or seq in from-to) replayed on the card in order, chained (each sees
#    what the replayed earlier ones wrote; CHAIN=0: each from the captured state), each against its after
#    events. Only this step holds gamelock (--heavy); NOCARD=1 skips it (e.g. while the GPU is someone else's).
# 3. <out>/summary.txt (one line per dispatch), <out>/view.html, and the first dispatch where either differs.
set -u
CAP=$(cygpath -m "$1"); OUT=$(cygpath -m "${2:-$1/check}"); RANGE=${3:-0-18446744073709551615}
[ -s "$CAP/events.jsonl" ] || { echo "CAPTURED NOTHING: $CAP has no events.jsonl (the capture's trigger was not reached?)"; exit 3; }
grep -q '"type":"dispatch"' "$CAP/events.jsonl" || { echo "CAPTURED NOTHING: $CAP holds no dispatch"; exit 3; }
H=$HOME/gta/harness; WT=${CAPSULE_WT:-$HOME/gta/ext/vg6-capture}; T=$WT/target-cr/release; NAME=$(basename "$CAP")
mkdir -p "$OUT/card" "$OUT/interp"
LO=${RANGE%-*}; HI=${RANGE#*-}
SEQS=$(python -c "
import json,sys
for l in open(sys.argv[1]+'/events.jsonl'):
    e=json.loads(l)
    if e['type']=='dispatch' and int(sys.argv[2])<=e['seq']<=int(sys.argv[3]): print(e['seq'])" "$CAP" "$LO" "$HI" | tr -d '\r' | tr '\n' ' ')
# 1. interp
if [ "${NOINTERP:-0}" = 1 ]; then
  :  # (NOINTERP=1: interp results already in <out>/interp)
elif [ "${LOCAL_INTERP:-0}" = 1 ]; then
  for s in $SEQS; do timeout 300 "$T/wave_interp.exe" diff "$CAP" --dispatch "$s" --out "$OUT/interp/$s" --approx > "$OUT/interp/$s.txt" 2>&1; done
else
  bash $H/lap.sh sync-cap "$1" > "$OUT/lap_sync.log" 2>&1 || { echo "lap: sync-cap failed ($OUT/lap_sync.log)"; exit 2; }
  LAP_LANE=capture bash $H/lap.sh run "rm -rf ~/sandbox/out/$NAME && mkdir -p ~/sandbox/out/$NAME && echo $SEQS | tr ' ' '\n' | grep . | xargs -P 16 -I{} sh -c 'timeout 300 wave_interp diff \$CAPS/$NAME --dispatch {} --out ~/sandbox/out/$NAME/{} --approx > ~/sandbox/out/$NAME/{}.txt 2>&1'" > "$OUT/lap_run.log" 2>&1
  bash $H/lap.sh get "out/$NAME" "$OUT/lap" > /dev/null 2>&1
  for s in $SEQS; do cp "$OUT/lap/$NAME/$s.txt" "$OUT/interp/$s.txt" 2>/dev/null || cp "$OUT/lap/$s.txt" "$OUT/interp/$s.txt" 2>/dev/null; done
fi
# 2. card (the test builds first, outside the lock)
if [ "${NOCARD:-0}" != 1 ]; then
  BUILDLOCK_PRIO=1 bash $H/buildlock.sh bash -c "cd $WT && cargo test --release -p victory-shader --features host --target-dir '$(cygpath -w $WT/target)' --no-run -q" >/dev/null 2>&1 || { echo "build failed"; exit 2; }
  EXE=$(ls -t $WT/target/release/deps/victory_shader-*.exe | head -1)
  VICTORY_CAPSULE_CHAIN=${CHAIN:-1} VICTORY_CAPSULE_REPLAY="$CAP;$RANGE;$OUT/card" timeout 1800 \
    bash $H/gamelock.sh --heavy "$EXE" --exact emit::capsule_replay::capsule_replay_dispatch --nocapture >"$OUT/card.log" 2>&1
  grep -q "test result: ok" "$OUT/card.log" || echo "card replay stopped: $(grep -m1 -o 'panicked.*' "$OUT/card.log" | cut -c1-200)"
fi
# 3. summary
: > "$OUT/summary.txt"; first=""
for s in $SEQS; do
  card="not replayed"; [ -f "$OUT/card/$s.txt" ] && card=$(grep -o "verdict: .*" "$OUT/card/$s.txt" | head -1)
  grep -q "verdict: 0 pieces equal the in-game after-state, 0 differ" <<<"$card" && card="no in-game after-state"
  f="$OUT/interp/$s.txt"; irc=0
  if [ ! -s "$f" ]; then interp="interp: not run"; irc=3
  elif grep -q "interpreter failed" "$f"; then irc=3; interp="interp: failed ($(grep -m1 -o 'interpreter failed: .*' "$f" | cut -c21-140))"
  elif grep -q "FIRST DIVERGENT" "$f"; then irc=1; interp="interp: differs ($(grep -A1 -m1 'FIRST DIVERGENT' "$f" | tail -1 | cut -c1-140))"
  else interp="interp: equal"; fi
  pipe=$(grep -m1 -o '"seq":'"$s"',"type":"dispatch"[^}]*"pipeline":"[^"]*"' "$CAP/events.jsonl" | grep -o '\[compute [0-9a-f]*\]')
  line="seq $s $pipe | card $card | $interp"
  echo "$line" >> "$OUT/summary.txt"
  if [ -z "$first" ] && { grep -q "[1-9][0-9]* differ" <<<"$card" || [ $irc = 1 ]; }; then first="$line"; fi
done
python $H/capsule_view.py "$CAP" "$OUT" "$OUT/view.html" >/dev/null
echo "summary: $OUT/summary.txt ($(wc -l < "$OUT/summary.txt") dispatches), view: $OUT/view.html"
echo "first divergent: ${first:-none}"
