#!/bin/bash
# User play session: makes sure the run exe is built from local/play (the last judged-good build), then plays.
# Called by PLAY_GTA6.cmd. Lane test runs swap the exe; this puts the play build back first (about 1 min if needed).
# PLAY_REF=<ref> (default local/play): another build for a launcher (PLAY_GTA6_RT.cmd: the correct-RT candidate).
R=$HOME/gta/ext/VIctory/target/release; H=$HOME/gta/harness
PREF=${PLAY_REF:-local/play}
WANT=$(git -C $HOME/gta/ext/victory-gta6 rev-parse "$PREF"); HAVE=$(awk '{print $2}' $R/victory.ref 2>/dev/null)
while [ -e $H/.slots/EXCLUSIVE ]; do sleep 10; done   # a test run is on: wait for it to end
if [ "$WANT" != "$HAVE" ]; then echo "Preparing the play build ($PREF $(echo $WANT | cut -c1-7))..."; bash $H/vg6_build.sh "$PREF" || { echo "build failed"; exit 2; }; fi
export VICTORY_TITLE="${VICTORY_TITLE:-GTA VI | Your play build ($PREF $(echo $WANT | cut -c1-7))}"
# A play build on cgbase (CGBJ, a descendant of f4b48ad; since 26 Nov): CGBJ's launcher switch set without its ambient
# stand-in (ref/cgbase_env.txt, the cache dir included) and the Series S profile (VG6_PLAY_CONSOLE=series-x for X).
# The old fxceless play build is local/play-fx.
ARGS=()
if git -C $HOME/gta/ext/victory-gta6 merge-base --is-ancestor f4b48ad "$PREF" 2>/dev/null; then
  while IFS= read -r kv; do export "$kv"; done < <(grep -vE '^\s*(#|$)' $H/ref/cgbase_env.txt | tr -d '\r')
  ARGS=(--console "${VG6_PLAY_CONSOLE:-series-s}")
fi
echo $$ > $H/.slots/PLAYING   # lead 11-29: runq_stop never kills a game while the user plays (exec keeps this pid)
exec bash $H/gamelock.sh --heavy $R/victory.exe run '%USERPROFILE%\gta\ext\victory_game\game_scarlett_master.exe' --execute "${ARGS[@]}"
