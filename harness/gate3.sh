#!/bin/bash
# Judged gate for one change: build boot/stable + <ref> in wt-boot as boot/gate, run it N times (default 3) for
# SECS (default 90), print "GATE <ref> <label>: K/N alive" and return wt-boot to boot/stable. Exclusive runs via
# combined_dump.sh. Extra env (A/B switches) passes through.   usage: gate3.sh <ref> <label> [N] [SECS]
set -u
REF=$1; LABEL=$2; N=${3:-3}; SECS=${4:-90}; G=$HOME/gta; H=$G/harness
cd $G/wt-boot || exit 1
git checkout -q -B boot/gate boot/stable && git merge --no-ff -q "$REF" -m "gate: stable + $REF" || { git merge --abort; git checkout -q boot/stable; echo "GATE $REF $LABEL: MERGE CONFLICT"; exit 1; }
cd $G; ALIVE=0
for i in $(seq 1 $N); do
  L=$(bash $H/combined_dump.sh $SECS "gate_${LABEL}_$i" | tail -1)
  echo "$L" | grep -q "ALIVE@" && ALIVE=$((ALIVE+1))
  echo "  run $i: $(echo "$L" | grep -oE '(ALIVE@[0-9]+s|exit=[0-9]+) presents=[^ ]*')"
done
cd $G/wt-boot && git checkout -q boot/stable
echo "GATE $REF $LABEL: $ALIVE/$N alive"
echo "$(date +%H:%M) GATE $REF $LABEL: $ALIVE/$N alive ($SECS s each)" >> $H/gate_history.txt
