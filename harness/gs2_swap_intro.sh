#!/bin/bash
# OWNER: port. runq job (between gates, so no replay_gate has the frame open): the flawed gs2_intro (09082fe5,
# one streaming upload list missing) loses its capture-1; its folder is kept as gs2_intro_flawed (derived files);
# the re-record gs2_intro_r (609331b5, lists recorded from their reset) becomes gs2_intro.
R=$HOME/gta/ext/rec
[ -d $R/gs2_intro_r/capture-1 ] || { echo "no re-record in gs2_intro_r: nothing done"; exit 1; }
grep -q "not recorded whole" $R/gs2_intro_r/capture-1/notes.txt && { echo "the re-record also has a list not recorded whole: nothing done"; exit 1; }
rm -rf $R/gs2_intro/capture-1 && mv $R/gs2_intro $R/gs2_intro_flawed && mv $R/gs2_intro_r $R/gs2_intro && echo "swapped: gs2_intro is now the 609331b5 re-record; old capture deleted, its derived files in gs2_intro_flawed"
df -h /c | tail -1
