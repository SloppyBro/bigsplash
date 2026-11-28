#!/bin/bash
# Build a victory-gta6 ref (branch/commit from ext/victory-gta6 or a lane worktree) as the RUN exe
# ext/VIctory/target/release/victory.exe (the firewalled path).   usage: [VG6_BUILD=diag|release] vg6_build.sh <ref>
#   diag (default): cargo --profile diag --features diagnostics, the diag exe is copied over release/victory.exe.
#   release: cargo --release --features scripted (keys + saved frames in a release build; feature from local/perf
#            d4ac43e on), release/victory.exe used as built.
# The previous run exe is kept as release/victory_prev.exe. The commit goes to release/victory.exe.commit and
# "<ref> <full hash> <kind>" to release/victory.ref (vg6_run.sh puts both into every log and history line, and
# rebuilds when a run's VG6_REF or VG6_BUILD differs).
# Waits while a victory.exe runs (it would swap the exe under a live run); run it from a runq job to serialize.
# EXE CACHE (look lane, 2026-11-26): every built run exe is kept in ext/exe_cache/<full sha>-<kind>/ (victory.exe,
# victory.exe.commit, and victory.warm once the exe is warm); a later build of the same sha and kind copies it in
# instead of building (seconds instead of 5-8 min plus the warm-up). The 8 most recently used entries are kept
# (VG6_EXE_CACHE_KEEP). VG6_EXE_CACHE=0 always builds. vg6_run.sh copies a later warm marker into the entry.
# Note: release/victory.exe is copied as a NEW file (rm, then cp): cargo hard-links it to deps/, and writing through
# the link would also overwrite cargo's own copy.
set -u
{ # whole body parsed before it runs: editing this file cannot break a run in progress
REF=$1; KIND=${VG6_BUILD:-diag}; B=$HOME/gta/ext/vg6-build; T='%USERPROFILE%\gta\ext\VIctory\target'; R=${VG6_TEST_TARGET:-$HOME/gta/ext/VIctory/target}
LOGB=$HOME/gta/harness/test_out/vg6_build_last.log
case "$KIND" in diag|release) ;; *) echo "BUILD $REF: VG6_BUILD=$KIND is not diag or release"; exit 1;; esac
EXC=${VG6_EXE_CACHE_DIR:-$HOME/gta/ext/exe_cache}
keep() { cp $R/release/victory.exe $R/release/victory_prev.exe.tmp 2>/dev/null && mv -f $R/release/victory_prev.exe.tmp $R/release/victory_prev.exe
  cp $R/release/victory.exe.commit $R/release/victory_prev.exe.commit 2>/dev/null; cp $R/release/victory.ref $R/release/victory_prev.ref 2>/dev/null; }
waitgame() { for i in $(seq 60); do tasklist 2>/dev/null | grep -qi "^victory.exe" || return 0; sleep 10; done; echo "BUILD $REF: a victory.exe still runs after 10 min, exe not replaced"; exit 4; }
FULL=$(git -C $B rev-parse --verify -q "$REF^{commit}")
E=$EXC/$FULL-$KIND
if [ -n "$FULL" ] && [ "${VG6_EXE_CACHE:-1}" != 0 ] && [ -s $E/victory.exe ] && [ -s $E/victory.exe.commit ]; then
  waitgame; keep
  rm -f $R/release/victory.exe; cp $E/victory.exe $R/release/victory.exe || exit 3
  cp $E/victory.exe.commit $R/release/victory.exe.commit && echo "${VG6_REF_NAME:-$REF} $FULL $KIND" > $R/release/victory.ref
  if [ -f $E/victory.warm ]; then cp $E/victory.warm $R/release/victory.warm; else rm -f $R/release/victory.warm; fi
  touch $E   # least recently used goes first
  echo "BUILD $REF -> ${FULL:0:7} $KIND from the exe cache ($([ -f $E/victory.warm ] && echo warm || echo cold))"; exit 0
fi
cd $B && git checkout -q -- Cargo.lock 2>/dev/null; git checkout -q -f --detach "$REF" || { echo "BUILD $REF: checkout failed"; exit 1; }
C=$(git rev-parse --short HEAD)
# Readable window caption (VICTORY_TITLE, local/main e061c23): older refs get the small patch so every build shows it.
grep -q VICTORY_TITLE crates/victory-gpu/src/host.rs || git apply $HOME/gta/harness/patches/title.diff 2>/dev/null || true
if [ "$KIND" = diag ]; then
  BUILDLOCK_PRIO=1 bash $HOME/gta/harness/buildlock.sh cargo build --profile diag -p victory --features diagnostics --target-dir "$T" > $LOGB 2>&1 || { echo "BUILD $REF: FAILED (see test_out/vg6_build_last.log)"; exit 2; }
  NEW=$R/diag/victory.exe
else
  # cargo writes release/victory.exe itself: keep the old one first, never while a game runs, and remove the exe and
  # its deps/ twin so cargo links afresh (an older diag copy may have been written through the hard link).
  waitgame; keep
  rm -f $R/release/victory.exe $R/release/deps/victory-*.exe
  BUILDLOCK_PRIO=1 bash $HOME/gta/harness/buildlock.sh cargo build --release -p victory --features scripted --target-dir "$T" > $LOGB 2>&1 || { cp $R/release/victory_prev.exe $R/release/victory.exe; echo "BUILD $REF: FAILED (see test_out/vg6_build_last.log; the previous run exe was put back)"; exit 2; }
  NEW=$R/release/victory.exe
  [ -f "$NEW" ] || { echo "BUILD $REF: release exe missing after the build"; exit 2; }
fi
[ "$KIND" = diag ] && { waitgame; keep; }
if [ "$(cygpath -u "$NEW")" != "$R/release/victory.exe" ]; then rm -f $R/release/victory.exe; cp "$NEW" $R/release/victory.exe || exit 3; fi
echo "$C" > $R/release/victory.exe.commit && echo "${VG6_REF_NAME:-$REF} $(git rev-parse HEAD) $KIND" > $R/release/victory.ref
rm -f $R/release/victory.warm   # a new exe is cold (driver shader cache): vg6_run.sh warms it up before its first judged run
# Offline shader warm-up (local/main 8dd30ab on: translations are keyed on the translator, and `victory translate
# --warm` fills the run's shader cache from a list of shader hashes, CPU only, no game), so a translator change need
# not make the next run cold. Hashes: ref/vg6_shader_hashes.txt (the 16-hex words of a full run log); host facts of
# this PC from the log ("host wave lanes max=32", "host view heaps hold 1000000 views"). Older refs lack --warm and
# just fail here (then vg6_run.sh makes a warm-up run instead). VG6_OFFLINE_WARM=0 skips it. Measured: cold
# local/rt-diag2 build, 2687 shaders translated in 65 s on 4 threads; its next run's warm-up then made at most 9
# pipelines at a time (a cold run: ~1100), so the offline warm-up replaces the warm-up run.
if [ "${VG6_OFFLINE_WARM:-1}" != 0 ]; then
  W0=$(date +%s); WL=$HOME/gta/harness/test_out/vg6_warm_last.log
  VICTORY_CONFIG='%USERPROFILE%\gta\ext\victory_vg6.toml' VICTORY_HOST_WAVE=32 VICTORY_VIEW_LIMIT=999999 NO_COLOR=1 \
    timeout 1200 $R/release/victory.exe translate --jobs 12 --warm "$(cygpath -w $HOME/gta/harness/ref/vg6_shader_hashes.txt)" > $WL 2>&1
  # warm: vg6_run.sh skips its warm-up run, but only for THIS exe (its hash) and this shader cache dir
  WRC=$?
  WCD=$(sed -n "s/^cache_dir = '\(.*\)'/\1/p" $HOME/gta/ext/victory_vg6.toml | head -1)
  [ $WRC = 0 ] && echo "offline $(date +%FT%T) exe=$(sha256sum $R/release/victory.exe | cut -c1-16) cache=$WCD" > $R/release/victory.warm
  echo "BUILD $REF: offline shader warm-up rc=$WRC in $(( $(date +%s) - W0 )) s: $(grep -v '^\s*$' $WL | tail -1 | cut -c1-160)"
fi
# into the exe cache (a temp folder renamed into place), then keep the newest VG6_EXE_CACHE_KEEP (8) entries
if [ "${VG6_EXE_CACHE:-1}" != 0 ]; then
  FULL=$(git rev-parse HEAD); E=$EXC/$FULL-$KIND; mkdir -p $EXC; rm -rf $E.tmp.$$; mkdir -p $E.tmp.$$
  if cp $R/release/victory.exe $R/release/victory.exe.commit $E.tmp.$$/ 2>/dev/null; then
    [ -f $R/release/victory.warm ] && cp $R/release/victory.warm $E.tmp.$$/
    rm -rf $E; mv $E.tmp.$$ $E
  else rm -rf $E.tmp.$$; fi
  ls -dt $EXC/*-diag $EXC/*-release 2>/dev/null | tail -n +$(( ${VG6_EXE_CACHE_KEEP:-8} + 1 )) | xargs -r rm -rf
fi
echo "BUILD $REF -> $C $KIND OK"
}; exit
