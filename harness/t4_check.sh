#!/bin/bash
# T4 check (drops lane, 2026-11-26): the coherence scenarios (TECH_PLAN 5.3, lanes/t4.md) of <ref>, without the game.
#   usage: bash harness/t4_check.sh <ref> [--keep]
# Checks <ref> out (detached) in ext/vg6-t4 (made as a worktree of ext/vg6-cgres the first time), builds the
# victory-gpu lib tests there (release + diagnostics, Idle priority, -j 2, through buildlock), and runs the T4 filter
# ("coherence remapland") on WARP, one thread, Idle, in two columns:
#   prod  no variables at all (the production defaults; the tests set relay stage 2 + VICTORY_THIN as a run gets them)
#   ship  harness/ref/cgbase_env.txt (minus VICTORY_CACHE_DIR), the shipping set
# plus an informational "testdef" column (VICTORY_T4_TEST_DEFAULTS=1: the crate's own test defaults; not judged).
# A failure listed in harness/ref/t4_known_failures.txt ("<column> <TAB> <test>") is known; any other fails T4.
# Output: harness/test_out/t4_<sha>.txt and the verdict in harness/.gate/<sha>.t4 (first line PASS/FAIL/NONE ...).
# A ref without the T4 tests (no "coherence_" test runs) gets NONE.
REF=${1:?usage: t4_check.sh <ref>}
H=$HOME/gta/harness; W=$HOME/gta/ext/vg6-t4; SRC=$HOME/gta/ext/vg6-cgres
if [ ! -d "$W" ]; then git -C "$SRC" worktree add -q --detach "$W" "$REF" || { echo "t4: worktree add failed"; exit 2; }; fi
cd "$W" || exit 2
git fetch -q "$SRC" 2>/dev/null
SHA=$(git -C "$SRC" rev-parse --verify "$REF^{commit}" 2>/dev/null) || { echo "t4: unknown ref $REF"; exit 2; }
git checkout -q --detach "$SHA" || { echo "t4: checkout $SHA failed"; exit 2; }
OUT=$H/test_out/t4_$SHA.txt; GATE=$H/.gate/$SHA.t4; KNOWN=$H/ref/t4_known_failures.txt
mkdir -p "$H/test_out" "$H/.gate"
echo "T4 $REF $(git log --oneline -1 | cut -c1-100)" > "$OUT"
START=$(date +%s)
BUILDLOCK_PRIO=9 bash $H/buildlock.sh cmd //c "start /low /b /wait cargo test --release --features diagnostics -p victory-gpu --lib --no-run -j 2" >> "$OUT" 2>&1 \
  || { echo "FAIL $REF $SHA build failed (test_out/t4_$SHA.txt)" | tee "$GATE"; exit 1; }
# One column: name, then "set" commands for cmd (each "set A=B&& ").
column() {
  local name=$1 sets=$2 log=$OUT.$1
  cmd //c "set VICTORY_D3D12_WARP=1&& ${sets}start /low /b /wait cargo test --release --features diagnostics -p victory-gpu --lib -j 2 -- --test-threads=1 coherence remapland" > "$log" 2>&1
  local ran; ran=$(grep -cE "^test .*(coherence_|remapland::)" "$log")
  local failed; failed=$(grep -E "^test .* FAILED$" "$log" | sed -E 's/^test ([^ ]+) .*/\1/' | sed 's/.*:://')
  echo "  $name: $ran tests, $(echo "$failed" | grep -c .) failed: $(echo $failed)" >> "$OUT"
  for t in $failed; do echo "$name	$t"; done
}
SHIP=""
while IFS= read -r line; do
  case "$line" in ''|\#*|VICTORY_CACHE_DIR=*) ;; *) SHIP="${SHIP}set ${line}&& ";; esac
done < "$H/ref/cgbase_env.txt"
FAILS=$( { column prod ""; column ship "$SHIP"; } )
column testdef "set VICTORY_T4_TEST_DEFAULTS=1&& " > /dev/null
RAN=$(grep -cE "^test .*coherence_" "$OUT.prod")
NEW=()
while IFS= read -r f; do
  [ -z "$f" ] && continue
  if [ -f "$KNOWN" ] && grep -qxF "$f" "$KNOWN"; then echo "  known: $f" >> "$OUT"; else NEW+=("${f//	/:}"); fi
done <<< "$FAILS"
SECS=$(( $(date +%s) - START ))
if [ "$RAN" -eq 0 ]; then VERDICT="NONE $REF $SHA: no T4 tests in this ref"
elif [ ${#NEW[@]} -eq 0 ]; then VERDICT="PASS $REF $SHA: T4 prod+ship green (${SECS} s)"
else VERDICT="FAIL $REF $SHA: ${NEW[*]} (${SECS} s)"; fi
{ echo "$VERDICT"; cat "$OUT"; } > "$GATE"
echo "$VERDICT"
