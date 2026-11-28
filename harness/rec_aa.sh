#!/bin/bash
# rec_aa.sh <capture> <out> [every=25]: the replay's own noise for rec_diff.py (look lane, 2026-11-26). Runs rec2shot.py
# twice on one capture with the same exe and the same cuts (the end of every <every>-th list, plus the frame's end),
# then rec_diff.py A vs A'. Queue it with runq (it uses the card; never beside a game run):
#   bash harness/runq.sh add -p 2 "rec-aa recp" bash harness/rec_aa.sh ext/records/recp/capture-1 ext/records/recp/aa
{ # whole body parsed before it runs
set -u
H=$HOME/gta/harness; CAP=$1; OUT=$2; EVERY=${3:-25}
mkdir -p "$OUT/A"
python $H/rec2shot.py "$CAP" "$OUT/A" --no-timing --no-flow --cuts end >/dev/null || { echo "rec_aa: listing failed"; exit 2; }
CUTS=$(python - "$OUT/A/events.tsv" "$EVERY" <<'EOF'
import sys
last = {}
for i, line in enumerate(open(sys.argv[1], encoding='utf-8')):
    if i == 0:
        continue
    f = line.split('\t')
    last[int(f[0])] = int(f[1])
lists = sorted(last)
print(','.join(f'{l}:{last[l]}' for l in lists[::int(sys.argv[2])]))
EOF
)
echo "rec_aa: cuts $CUTS,end"
python $H/rec2shot.py "$CAP" "$OUT/A" --cuts "$CUTS,end" || exit 2
mkdir -p "$OUT/B"; cp "$OUT/A/listing.txt" "$OUT/B/" 2>/dev/null
python $H/rec2shot.py "$CAP" "$OUT/B" --cuts "$CUTS,end" || exit 2
python $H/rec_diff.py "$OUT/A" "$OUT/B" --out "$OUT/diff"
}; exit
