#!/bin/bash
# gprep.sh <frame>...: listing (replay tool = local/cgbase gate exe), cuts_min/cuts_full, control.txt for new golden frames.
# Run inside an exclusive runq job (the listing loads the capture on the card).
set -u
H=$HOME/gta/harness; GOLD=$HOME/gta/ext/rec
TOOL=$HOME/gta/ext/records/gate_exe/b086a69fc/victory.exe
export VICTORY_CONFIG=%USERPROFILE%/gta/ext/victory_vg6.toml
for f in "$@"; do
    D=$GOLD/$f; [ -f "$D/capture-1/frame.bin" ] || { echo "$f: no capture-1/frame.bin"; continue; }
    mkdir -p "$D/out"
    t=$(date +%s)
    "$TOOL" replay "$D/capture-1" --listing 0..9999 > "$D/out/listing.txt" 2> "$D/out/listing.err"
    echo "$f: listing rc=$? $(wc -l < "$D/out/listing.txt") lines $(( $(date +%s) - t )) s"
    python "$H/golden_cuts.py" "$(cygpath -w "$D/out/listing.txt")" --min --out "$(cygpath -w "$D/cuts_min.txt")" > "$D/out/cuts_min.log" 2>&1
    python "$H/golden_cuts.py" "$(cygpath -w "$D/out/listing.txt")" --out "$(cygpath -w "$D/cuts_full.txt")" > "$D/out/cuts_full.log" 2>&1
    echo 2dc364df5d3278b8 > "$D/control.txt"
    echo "$f: cuts_min $(cat "$D/cuts_min.txt" 2>/dev/null); FinalGather in listing: $(grep -c 2dc364df5d3278b8 "$D/out/listing.txt")"
done
