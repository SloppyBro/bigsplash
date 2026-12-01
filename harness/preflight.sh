#!/bin/bash
# Pre-flight for a queued game run (ARCH_V2 P2), called by vg6_try.sh's job after the build, before the game starts:
#   preflight.sh <ref|-> [VAR=value ...]      (the run's switches, defaults included)
# Prints "PREFLIGHT OK|WARN|REFUSE: ..." lines; exit 3 if refused (VG6_PREFLIGHT=warn: never refuses, only warns).
#   exe     the run exe exists and was built from <ref> (release/victory.exe.commit)          refuse if not
#   gate    harness/.gate/<full sha> (written by lap.sh gate) says PASS                       warn if FAIL or missing
#   rules   harness/preflight_rules.txt, known-crash combinations (e.g. builder without thread-limit)  refuse
# REVIEW_CODE2 #12 (look lane, 2026-11-26): an exe of unknown commit or of the wrong build kind is refused; the rules
# also see VICTORY_*/VG6_* switches inherited from the environment; a "safe" column may combine conditions with
# ' && ' and ' || '; a rule line without three tab-separated fields is reported instead of silently never matching.
{ # whole body parsed before it runs
H=${HARNESS_TEST_DIR:-$HOME/gta/harness}; REPO=$HOME/gta/ext/victory-gta6; R=${PREFLIGHT_EXE_DIR:-$HOME/gta/ext/VIctory/target/release}
REF=$1; shift; ARGS=" $(env | grep -E '^(VICTORY|VG6)_[A-Z0-9_]*=' | tr '\n' ' ') $* "
bad=0
say() { echo "PREFLIGHT $*"; }
refuse() { if [ "${VG6_PREFLIGHT:-refuse}" = warn ]; then say "WARN: (would refuse) $*"; else say "REFUSE: $*"; bad=1; fi; }
[ -f $R/victory.exe ] || refuse "no run exe at $R/victory.exe"
HAVE=$(tr -d ' \r\n' 2>/dev/null < $R/victory.exe.commit)
[ -n "$HAVE" ] || refuse "the run exe's commit is unknown (no $R/victory.exe.commit)"
KIND=$(awk '{print ($3 == "" ? "diag" : $3)}' $R/victory.ref 2>/dev/null)
[ -z "$KIND" ] || [ "$KIND" = "${VG6_BUILD:-diag}" ] || refuse "the run exe is a $KIND build, the job wants ${VG6_BUILD:-diag}"
if [ "$REF" != - ]; then
  SHA=$(git -C $REPO rev-parse --verify -q "$REF^{commit}") || { refuse "unknown ref $REF"; SHA=; }
  [ -n "$SHA" ] && [ -n "$HAVE" ] && case "$SHA" in "$HAVE"*) ;; *) refuse "the run exe is $HAVE, not $REF (${SHA:0:9})";; esac
else
  SHA=$(git -C $REPO rev-parse --verify -q "$HAVE^{commit}")
fi
if [ -n "$SHA" ]; then
  V=$(cat $H/.gate/$SHA 2>/dev/null)
  case "$V" in
    PASS*) say "OK: gate passed for ${SHA:0:9} ($V)";;
    FAIL*) say "WARN: gate FAILED for ${SHA:0:9} ($V)";;
    *)     say "WARN: no gate verdict for ${SHA:0:9} (run: lap.sh gate ${REF/#-/$HAVE})";;
  esac
fi
cond() {   # one condition: code:<text> | env:<regex> | !env:<regex>
  case "$1" in
    code:*) [ -n "$SHA" ] && git -C $REPO grep -q -F "${1#code:}" "$SHA" -- crates apps;;
    '!env:'*) ! echo "$ARGS" | grep -qE "${1#!env:}";;
    env:*) echo "$ARGS" | grep -qE "${1#env:}";;
    *) say "WARN: unknown condition '$1' in preflight_rules.txt"; return 1;;
  esac
}
holds() {   # alternatives ' || ', each a conjunction ' && '
  local alt conj c ok rest=$1
  while :; do
    alt=${rest%% || *}; ok=1; conj=$alt
    while :; do c=${conj%% && *}; cond "$c" || { ok=0; break; }; [ "$c" = "$conj" ] && break; conj=${conj#* && }; done
    [ $ok = 1 ] && return 0
    [ "$alt" = "$rest" ] && return 1; rest=${rest#* || }
  done
}
n=0
while IFS= read -r line; do
  n=$((n + 1))
  case "$line" in ''|'#'*) continue;; esac
  IFS=$'\t' read -r pat safe why <<< "$line"
  if [ -z "$why" ]; then say "WARN: preflight_rules.txt line $n has not 3 tab-separated fields (a tab became spaces?): not applied"; continue; fi
  echo "$ARGS" | grep -qE "$pat" || continue
  holds "$safe" || refuse "$why [rule: $pat unless $safe]"
done < <(tr -d '\r' < $H/preflight_rules.txt)
[ $bad = 0 ] && say "OK: exe ${HAVE:-?} for $REF, rules passed"
[ $bad = 0 ] || exit 3
exit 0
}; exit
