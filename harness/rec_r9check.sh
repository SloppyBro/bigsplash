#!/bin/bash
# OWNER: port. dataflow's card check for the purple notes (recp, draw 198:170): are the R9G9B9E5 alias copies
# (r1694 <- r1695 at 198:28/30, r1675 <- r1676 at 198:34/36) faithful? Dumps the four textures' raw values just
# before 198:170 (one --images replay), then compares the texel under the notes and the control. Exclusive job.
EXE=$HOME/gta/ext/vg6-cg/target/diag/victory.exe; OUT=$HOME/gta/ext/records/recp/r9check
export VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml'
mkdir -p $OUT
"$EXE" replay %USERPROFILE%/gta/ext/records/recp --images $OUT --texture 1694 --texture 1695 --texture 1675 --texture 1676 --raw --until 198:169 > $OUT/images.txt 2>&1
echo "images rc=$?"; grep -E "^#|^replay: adapter" $OUT/images.txt | head -8
python $HOME/gta/harness/r9compare.py $OUT
