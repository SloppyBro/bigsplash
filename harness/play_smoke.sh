#!/bin/bash
# OWNER: port. SMOKE START (lead 11-27, STATUS): before a build goes to the user, the exact launcher env must reach
# gameplay in a ~2-min harness run.
#   usage: bash harness/play_smoke.sh [ref (default local/play)] [VAR=value ...]
# The run goes through vg6_try.sh (queued, exclusive, p1): a cgbase-descended ref gets cgbase_env.txt and the
# Series S profile there, as play_vg6.sh gives the player; add the launcher's other switches (DLSS, ...) as VAR=value.
# Verdict from the run's JUDGE/SCORE lines: SMOKE PASS = alive, the world reached (world=f<n>, or <n> on a NOANCHOR line), no device loss.
# Ends at world+150 s (VG6_STOP_AT, override with VG6_STOP_AT=...; cap VG6_SECS 240). Exit 0 on PASS, 1 on FAIL. Writes harness/test_out/psmoke_<sha7>.txt.
H=$HOME/gta/harness
REF=${1:-local/play}; [ $# -gt 0 ] && shift
SHA=$(git -C $HOME/gta/ext/victory-gta6 rev-parse --verify -q "$REF^{commit}") || { echo "smoke: no ref $REF"; exit 1; }
L=psmoke_${SHA:0:7}
# A second smoke of the same commit gets its own label (same-label runs overwrote each other's logs).
grep -qE "^[0-9:]+ vg6 ${L}1 " $H/vg6_history.txt 2>/dev/null && L=${L}_$(date +%H%M)
printf '%s\tSMOKE START of %s (%s): the play launcher env must reach gameplay in ~2 min before the build goes to the user\n' "$L" "$REF" "${SHA:0:9}" >> $H/purposes.txt
VG6_PRIO=${PSMOKE_PRIO:-1} VG6_SECS=${VG6_SECS:-240} VG6_PREFLIGHT=warn bash $H/vg6_try.sh "$SHA" "$L" 1 "VG6_STOP_AT=${VG6_STOP_AT:-world+150}" "$@" > $H/test_out/$L.try.txt 2>&1
J=$(grep -E "^[0-9:]+ JUDGE ${L}1 " $H/vg6_history.txt | tail -1)
S=$(grep -E "^[0-9:]+ SCORE ${L}1 " $H/vg6_history.txt | tail -1)
V=$(grep -E "^[0-9:]+ vg6 ${L}1 " $H/vg6_history.txt | tail -1)
alive=$(grep -o ' alive=[0-9]*' <<<"$S" | cut -d= -f2); world=$(grep -o 'world=[^ ]*' <<<"$J" | head -1 | cut -d= -f2)
dev=$(grep -o ' devlost=[0-9]*' <<<"$S" | cut -d= -f2)
# A NOANCHOR judge line (user saves) prints "world=1017@42.0s" without the "f" (fgpace lane 11-29, lead OK).
if [ "$alive" = 1 ] && [[ "$world" =~ ^f?[0-9]+@ ]] && [ "${dev:-0}" = 0 ]; then R="SMOKE PASS"; rc=0; else R="SMOKE FAIL"; rc=1; fi
{ echo "$R $REF ${SHA:0:9} alive=${alive:-?} world=${world:-none} devlost=${dev:-?}"; echo "$V"; echo "$J" | cut -c1-300; } | tee $H/test_out/$L.txt
exit $rc
