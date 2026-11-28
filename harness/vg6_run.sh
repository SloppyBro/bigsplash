#!/bin/bash
# OWNER: port lane (lead, 2026-11-26). Other lanes send changes to port; nobody else writes this file.
# victory-gta6 judged run (exclusive), successor of run_vg6.sh (same args, plus VG6_SAVE). usage: vg6_run.sh <label> [secs=240] [VAR=value ...]
# Uses the firewalled exe path ext/VIctory/target/release/victory.exe (the diag build is copied there when scripted keys
# are needed), config ext/victory_vg6.toml, captures to ext/shots/vg6_<label>. One line per run -> harness/vg6_history.txt.
# VG6_SAVE=<dir holding 7952987A/>: the run gets a FRESH COPY of that save folder (ext/victory_vg6/data_run) and its
#   own config (ext/victory_vg6_run.toml); the user's real data folder (ext/victory_vg6/data) is then never touched.
#   Without VG6_SAVE the old behaviour (real data folder) stays.
#   After the run: "vg6run-saves ..." in the log and ck=0|1 in the history line (save_versions.sh): did the title write
#   a save container during the run (ck=1 = a version bump; "(was vN,KBdiff)" = bytes of its data blob changed).
# VG6_WRAP="<cmd> --": put before the exe on the launch line (e.g. a RenderDoc capture); the exe stays the firewalled one.
# VG6_BUILD=diag|release (default diag): the build kind the run wants (vg6_build.sh); part of the match below.
# VG6_REF=<branch|commit>: the run carries its code. If the run exe was not built from that commit
#   (ext/VIctory/target/release/victory.ref), vg6_build.sh builds it first (inside this job, so nothing interleaves);
#   when it matches, no rebuild. The built ref + commit go into the log header and the history line.
# Resources: res_sampler.sh samples from game start to end: ext/res_<label>.csv (process/system/video memory, light
#   builds beside the run) and ext/pcie_<label>.txt (nvidia-smi dmon: sm%, power, PCIe MB/s, fb); builds=<s> in the
#   history line = seconds a light build (buildlock.sh, .slots/LIGHTBUILD_*) ran beside the game.
# VG6_RUN_ARGS='<args>': appended to `victory run ... --execute` (e.g. '--console series-s' for builds that take it).
# VG6_QUICK_KILL=<s> (vg6_try.sh VG6_QUICK=1): stop the game <s> seconds after the gameplay scene appears (quick_watch.py), and hold
#   .slots/NOBUILD_<pid> meanwhile so no build starts beside the run (buildlock.sh waits).
# VG6_UNTIL=frame: the same without a capsule (ends at VG6_MAX_FRAME, on a VG6_STALL stall or at VG6_UNTIL_CAP).
# VG6_UNTIL=capture (needs VICTORY_CAPSULE=<dir>): the run ends on progress, not on <secs>: capture_watch.py ends it
#   once the capsule is closed (capture done), at VG6_MAX_FRAME=<n> if set, or when no frame progress came for
#   VG6_STALL (default 180) s (stalled at frame N); <secs> is replaced by the hard cap VG6_UNTIL_CAP (default 3600).
#   The history line ends with "ENDED: capture done | max frame | stalled ... | cap".
# GPU resets: Windows System events of nvlddmkm / Display (TDR, id 153/4101) during the run are counted (tdr=N in the
#   history line, "vg6run-end tdr=N" at the end of the log; vg6_judge.py marks such a run INVALID).
set -u
{ # whole body parsed before it runs: editing this file cannot break a run in progress
label=$1; secs=${2:-240}; shift 2 2>/dev/null || shift $#
EXT=$HOME/gta/ext; H=$HOME/gta/harness; OUT=$EXT/shots/vg6_$label; rm -rf "$OUT"; mkdir -p "$OUT"
for kv in "$@"; do case $kv in [A-Za-z_]*=*) export "$kv";; *) echo "vg6_run: argument '$kv' is not VAR=value: left out";; esac; done
R=$EXT/VIctory/target/release
if [ -n "${VG6_REF:-}" ]; then
  WANT=$(git -C $EXT/victory-gta6 rev-parse --verify -q "$VG6_REF^{commit}") || { echo "vg6_run: unknown ref $VG6_REF"; exit 3; }
  WANT="$WANT ${VG6_BUILD:-diag}"; HAVE=$(awk '{print $2, ($3 == "" ? "diag" : $3)}' $R/victory.ref 2>/dev/null)
  if [ "$WANT" != "$HAVE" ]; then VG6_BUILD=${VG6_BUILD:-diag} bash $H/vg6_build.sh "$VG6_REF" || { echo "vg6_run: build of $VG6_REF failed"; exit 2; }; fi
fi
# Warm-up: the first run of a new exe is cold (i1, main11: ~1100 host pipelines made at world start, 0.5-1 fps for
# ~100 s, anchor never reached), so after any build (vg6_build.sh removes release/victory.warm) one unjudged run
# <label>_warm of VG6_WARM_SECS (default 120) goes first, with the same switches. VG6_WARM=0 skips it.
# The warm marker counts only if it names THIS exe (sha256 prefix) and the shader cache dir of the config: a marker left
# by another exe, copied with a different one, or for another cache dir does not skip the warm-up (look lane,
# 2026-11-26; markers written before carry neither and so cost one warm-up run).
WARM_CD=$(sed -n "s/^cache_dir = '\(.*\)'/\1/p" $EXT/victory_vg6.toml | head -1)
WARM_ID="exe=$(sha256sum $R/victory.exe 2>/dev/null | cut -c1-16) cache=$WARM_CD"
warm_ok() { [ -f $R/victory.warm ] && grep -qF "$WARM_ID" $R/victory.warm; }
if [ "${VG6_WARM:-1}" != 0 ] && ! warm_ok; then
  echo "vg6_run: exe $(cat $R/victory.exe.commit 2>/dev/null) not warmed up yet: warm-up run ${label}_warm first"
  # (without a capsule capture or VG6_UNTIL: the warm-up would capture into the run's capsule and run to its cap)
  # (and without a shot trigger: a warm-up taking the shot would leave the real run without one)
  WARGS=(); for kv in "$@"; do case "$kv" in VICTORY_CAPSULE*|VG6_UNTIL*|VG6_MAX_FRAME*|VG6_SHOT_SCENE*|VG6_SHOT_EVENT*|VG6_TAKE_ON_LOG*) ;; *) WARGS+=("$kv");; esac; done
  env -u VICTORY_CAPSULE -u VG6_UNTIL -u VG6_MAX_FRAME -u VG6_SHOT_SCENE -u VG6_SHOT_EVENT -u VG6_TAKE_ON_LOG VG6_WARM=0 VG6_ANCHOR=0 bash $H/vg6_run.sh "${label}_warm" "${VG6_WARM_SECS:-120}" "${WARGS[@]}"
  WRC=$(grep -o "^vg6run-end rc=[0-9]*" $EXT/vg6_${label}_warm.log 2>/dev/null | cut -d= -f2)
  # warm only if the warm-up really ran the game (it reached the world): one that died at start leaves the exe cold and
  # the next run warms up again (REVIEW_CODE2 #16)
  if grep -q "first frame of 500 draws" $EXT/vg6_${label}_warm.log 2>/dev/null || [ "$WRC" = 124 ]; then echo "run ${label}_warm $(date +%FT%T) $WARM_ID $(cat $R/victory.ref 2>/dev/null)" > $R/victory.warm
    # the exe cache entry (vg6_build.sh) is warm from now on too
    read -r _n WFULL WKIND < $R/victory.ref 2>/dev/null; WFULL=${WFULL:-}; WE=$EXT/exe_cache/${WFULL:-none}-${WKIND:-diag}
    [ -n "${WFULL:-}" ] && [ -d "$WE" ] && cp $R/victory.warm "$WE/victory.warm" 2>/dev/null
  else echo "vg6_run: the warm-up ${label}_warm never reached the world: the exe stays marked cold"; fi
fi
if [ -n "${VG6_SAVE:-}" ]; then
  [ -d "$VG6_SAVE/7952987A" ] || { echo "run_vg6: VG6_SAVE=$VG6_SAVE has no 7952987A folder"; exit 3; }
  D=$EXT/victory_vg6/data_run; rm -rf "$D"; mkdir -p "$D"; cp -a "$VG6_SAVE/7952987A" "$D/"
  sed "s#^data_dir = .*#data_dir = '$(cygpath -m "$D")'#" $EXT/victory_vg6.toml > $EXT/victory_vg6_run.toml
  export VICTORY_CONFIG="$(cygpath -w $EXT/victory_vg6_run.toml)"
fi
export VICTORY_CONFIG=${VICTORY_CONFIG:-'%USERPROFILE%\gta\ext\victory_vg6.toml'}
export VICTORY_CAPTURE="$(cygpath -w "$OUT")"
export VICTORY_CAPTURE_FRAMES=${VICTORY_CAPTURE_FRAMES:-$(seq -s, 300 300 30000)}
export NO_COLOR=1
export VG6_LABEL=$label
LOG=$EXT/vg6_$label.log; T0=$(date +%s); export VG6_LOG_W=$(cygpath -w $LOG)   # for wrappers (rdc_capture.sh) that cannot pass the game's stderr on
EXE=$R/victory.exe; COMMIT=$(cat $EXE.commit 2>/dev/null || echo unknown); BREF=$(awk '{print $1 "/" ($3 == "" ? "diag" : $3)}' $R/victory.ref 2>/dev/null || echo unknown)
# Window caption: "GTA VI | <purpose>" from purposes.txt (label without its run number; lanes add a line when queuing).
if [ -z "${VICTORY_TITLE:-}" ]; then
  P=$(awk -F'	' -v l="$(echo "$label" | sed 's/_*[0-9]*$//')" '$1==l {print $2; exit}' $H/purposes.txt 2>/dev/null)
  export VICTORY_TITLE="GTA VI | ${P:-Test run $label} | ${BREF%/*} $COMMIT"
fi
{ echo "vg6run label=$label commit=$COMMIT ref=$BREF save=${VG6_SAVE:-real} start=$(date +%FT%T) env=$*"; } > "$LOG"
T1F=$H/test_out/.vg6_run_t1_$$; echo $T0 > $T1F   # the time the game really started (after the gamelock wait)
ENDF=$H/test_out/.vg6_run_end_$$; rm -f $ENDF
# REVIEW_CODE2 #1/#10/#19 (look lane, 2026-11-26): the game command writes $T1F.pid (its own pid) once the gamelock wait
# is over; watchers start only then (waitstart) and stop THIS run's game by that pid (killgame: the process tree of the
# `timeout` that runs it), never every victory.exe by image name. The NOBUILD markers are taken at the same moment, not
# while the run is still queued, and watcher pythons are stopped at the end (no orphans).
. $H/lib_live.sh; rm -f $T1F.pid $T1F.w*
waitstart() { while [ ! -f $T1F.pid ]; do [ -f $T1F ] || return 1; sleep 2; done; }
killgame() { local p w; p=$(cat $T1F.pid 2>/dev/null) || return 1; w=$(cat /proc/$p/winpid 2>/dev/null); [ -n "$w" ] && taskkill //F //T //PID "$w" > /dev/null 2>&1; }
# REVIEW_CODE2 #2: a capsule or shot folder left by an earlier run is moved aside (<dir>.prev.<time>), so the capture
# does not refuse it and no check passes on its old files; a leftover `take` cannot fire at the first frame.
for v in VICTORY_CAPSULE VICTORY_SHOT; do
  d=${!v:-}; [ -n "$d" ] || continue; d=$(cygpath -u "$d" 2>/dev/null || echo "$d")
  if [ -d "$d" ] && [ -n "$(ls -A "$d" 2>/dev/null)" ]; then mv "$d" "$d.prev.$(date +%s)" && echo "vg6_run: the old $v folder was moved aside to $d.prev.*"; fi
  [ "$v" = VICTORY_CAPSULE ] && rm -f "$d.progress"
done
if [ "${VG6_UNTIL:-}" = capture ] || [ "${VG6_UNTIL:-}" = frame ]; then
  # VG6_UNTIL=frame: the same watcher without a capsule (VG6_MAX_FRAME / VG6_STALL / VG6_UNTIL_CAP only)
  if [ "$VG6_UNTIL" = capture ]; then
    [ -n "${VICTORY_CAPSULE:-}" ] || { echo "vg6_run: VG6_UNTIL=capture needs VICTORY_CAPSULE"; exit 3; }
    WCAP=$VICTORY_CAPSULE
  else WCAP=$(cygpath -w $H/test_out/.nocapsule_$label); fi
  secs=${VG6_UNTIL_CAP:-3600}
  ( waitstart || exit 0
    python $H/capture_watch.py "$WCAP" "$(cygpath -w "$LOG")" "$(cygpath -w "$ENDF")" "${VG6_STALL:-180}" "${VG6_MAX_FRAME:-0}" >> "$LOG.watch" 2>&1 &
    echo $! > $T1F.wcap; wait $!
    [ -s $ENDF ] && [ -f $T1F ] && killgame ) &
  WATCH=$!
fi
# Anchor or abort (ARCH_V2 P3, anchor_watch.py): a run that stalls, never reaches the world, or cannot reach the judge's
# anchor at its own ms/frame is stopped early ("vg6run-abort ..." in the log, "ENDED: ABORT ..." in history). VG6_ANCHOR=0: off.
AEND=$ENDF.anchor; rm -f $AEND
if [ "${VG6_ANCHOR:-1}" != 0 ]; then
  ( waitstart || exit 0
    python $H/anchor_watch.py "$(cygpath -w "$LOG")" "$(cygpath -w "$AEND")" "$secs" "$(cygpath -w "$T1F")" >> "$LOG.watch" 2>&1
    [ -s $AEND ] && [ -f $T1F ] && killgame ) &
fi
# Every run: no new build starts during the first VG6_LOAD_NOBUILD s (default 180) of the GAME so loading isn't starved
# (lrec1: builds ran 275 of 305 s and the world never loaded). Marker taken when the game starts (below).
NBL=$H/.slots/NOBUILD_load_$$; NB=
# Timing runs (VG6_TIMING=1, or train confirmations labelled t<N>): no build starts beside them, so ms/frame is clean.
if [ "${VG6_TIMING:-0}" = 1 ] || echo "$label" | grep -qE '^t[0-9]'; then NB=$H/.slots/NOBUILD_$$; fi
if [ -n "${VG6_QUICK_KILL:-}" ]; then
  NB=$H/.slots/NOBUILD_$$
  # stop VG6_QUICK_KILL s after the gameplay scene appears (quick_watch.py: after the loading screen), at most
  # world+VG6_QUICK_CAP (default 150) s
  ( waitstart || exit 0
    python $H/quick_watch.py "$(cygpath -w "$LOG")" "$(cygpath -w "$OUT")" "$VG6_QUICK_KILL" "${VG6_QUICK_CAP:-150}" >> "$LOG.watch" 2>&1 &
    echo $! > $T1F.wquick; wait $!
    [ -f $T1F ] && killgame ) &
fi
# VG6_STOP_AT=f<frame> | world+<s> (lead 11-28, early exit): the run ends cleanly once its verdict has what it needs
# (stop_watch.py; e.g. latch runs f2900, smokes world+150); judged as a capped run on what was captured.
STOPF=$T1F.stop
if [ -n "${VG6_STOP_AT:-}" ]; then
  ( waitstart || exit 0
    python $H/stop_watch.py "$(cygpath -w "$LOG")" "$(cygpath -w "$OUT")" "$VG6_STOP_AT" "$(cygpath -w "$STOPF")" >> "$LOG.watch" 2>&1 &
    echo $! > $T1F.wstop; wait $!
    [ -s $STOPF ] && [ -f $T1F ] && killgame ) &
fi
# VG6_SHOT_SCENE=<scene of ref/scenes.tsv>[,<scene>...] or VG6_SHOT_EVENT=loading-end, with VICTORY_SHOT=<dir>: shot_trigger.py
#   watches the saved frames and drops <dir>/take when the scene is recognised (VG6_SHOT_FRAMES, default 2, in a row) or
#   at the event: a content trigger instead of VICTORY_SHOT_AT counts, which drift between runs. Log: <log>.trigger.
#   On cgbase with VICTORY_RECORD=<dir> instead: the same trigger drops <dir>/go (CGBJ's recorder; docs/tools/shot.md).
TRIGP=; if [ -n "${VICTORY_SHOT:-}${VICTORY_RECORD:-}" ] && [ -n "${VG6_SHOT_SCENE:-}${VG6_SHOT_EVENT:-}" ]; then
  if [ -n "${VG6_SHOT_SCENE:-}" ]; then TRIG=(--scene "$VG6_SHOT_SCENE" --frames "${VG6_SHOT_FRAMES:-2}"); else TRIG=(--event "$VG6_SHOT_EVENT"); fi
  if [ -n "${VICTORY_SHOT:-}" ]; then TDIR=$VICTORY_SHOT; else TDIR=$VICTORY_RECORD; TRIG+=(--file go); fi
  python $H/shot_trigger.py "$TDIR" "$(cygpath -w "$OUT")" "$(cygpath -w "$LOG")" "${TRIG[@]}" > "$LOG.trigger" 2>&1 &
  TRIGP=$!
fi
# VG6_TAKE_ON_LOG=<extended regex> with VICTORY_SHOT=<dir> (or VICTORY_RECORD=<dir>): the first log line that matches
#   drops <dir>/take (<dir>/go for a record alone), for moments a log line marks better than a picture, e.g. the
#   first water read-back: VG6_TAKE_ON_LOG='texture readback: a new title address' (drops, 2026-11-26). The harness's own
#   vg6run* lines are skipped (the header carries the env, regex included: gs_water1 fired on it at once).
TAKEP=; if [ -n "${VG6_TAKE_ON_LOG:-}" ] && [ -n "${VICTORY_SHOT:-}${VICTORY_RECORD:-}" ]; then
  if [ -n "${VICTORY_SHOT:-}" ]; then TKDIR=$(cygpath -u "$VICTORY_SHOT"); TKF=take; else TKDIR=$(cygpath -u "$VICTORY_RECORD"); TKF=go; fi
  mkdir -p "$TKDIR"
  # awk writes the take file the moment the line comes (a grep pipeline would wait for tail's next write).
  ( tail -n +1 -F "$LOG" 2>/dev/null | awk -v re="$VG6_TAKE_ON_LOG" -v seen="$LOG.take" -v take="$TKDIR/$TKF" \
      '!/^vg6run/ && $0 ~ re { print > seen; close(seen); print "log line: " $0 > take; close(take); exit }' ) &
  TAKEP=$!
fi
export VG6_NB=$NB VG6_NBL=$NBL VG6_RUNPID=$$
GAMELOCK_EXCLUSIVE=1 GAMELOCK_PRIO=1 bash $H/gamelock.sh --heavy bash -c '. $HOME/gta/harness/lib_live.sh; date +%s > "$0"
  [ -n "$VG6_NB" ] && mark "$VG6_NB" $VG6_RUNPID; mark "$VG6_NBL" $VG6_RUNPID; ( sleep ${VG6_LOAD_NOBUILD:-180}; unmark "$VG6_NBL" ) &
  bash $HOME/gta/harness/res_sampler.sh start "$VG6_LABEL"; echo $$ > "$0.pid"; exec "$@"' $T1F timeout -k 20 $secs \
  ${VG6_WRAP:-} $EXE run '%USERPROFILE%\gta\ext\victory_game\game_scarlett_master.exe' --execute ${VG6_RUN_ARGS:-} >> "$LOG" 2>&1
RC=$?; [ -n "$NB" ] && unmark $NB; unmark $NBL
for w in $T1F.wcap $T1F.wquick $T1F.wstop; do [ -s $w ] && kill $(cat $w) 2>/dev/null; done; rm -f $T1F.pid $T1F.w*
# VG6_UNTIL=capture: why the run ended (the watcher's reason, the hard cap = timeout's 124/137, or the game's own exit)
ENDED=""; if [ -n "${WATCH:-}" ]; then
  if [ -s $ENDF ]; then ENDED=" ENDED: $(tr -d '\r\n' < $ENDF)"
  else kill $WATCH 2>/dev/null; case $RC in 124|137) ENDED=" ENDED: cap (${secs}s)";; *) ENDED=" ENDED: game exit rc=$RC";; esac; fi
  rm -f $ENDF
fi
if [ -s $AEND ]; then ABR=$(tr -d '\r\n' < $AEND); ENDED="$ENDED ENDED: ABORT $ABR"; echo "vg6run-abort $ABR" >> "$LOG"; fi; rm -f $AEND
if [ -s $STOPF ]; then ENDED="$ENDED ENDED: $(tr -d '\r\n' < $STOPF)"; fi; rm -f $STOPF
DUR=$(( $(date +%s) - T0 )); RUN=$(( $(date +%s) - $(cat $T1F) )); rm -f $T1F
bash $H/res_sampler.sh stop "$label"
BUILDS=$(awk -F, 'NR>1 && $16>0' $EXT/res_$label.csv 2>/dev/null | wc -l)   # seconds with a light build running beside the game
TDR=$(powershell -NoProfile -c "@(Get-WinEvent -FilterHashtable @{LogName='System'; StartTime=(Get-Date).AddSeconds(-$RUN-5)} -ErrorAction SilentlyContinue | Where-Object { \$_.ProviderName -in 'Display','nvlddmkm' -or \$_.Id -eq 4101 }).Count" 2>/dev/null | tr -d '\r')
echo "vg6run-end rc=$RC dur=$DUR ran=$RUN tdr=${TDR:-?} builds=${BUILDS}" >> "$LOG"
# "Did we checkpoint": save container versions after the run (data_run vs VG6_SAVE; the real folder is only read).
SAVES=$(bash $H/save_versions.sh "$( [ -n "${VG6_SAVE:-}" ] && echo $EXT/victory_vg6/data_run || echo $EXT/victory_vg6/data)" ${VG6_SAVE:-} 2>/dev/null)
echo "vg6run-$SAVES" >> "$LOG"; CK=$(echo "$SAVES" | grep -o 'ck=[01]' | cut -d= -f2)
# Scene saves (lead 11-28): a run that wrote a save (ck=1) keeps it in ext/save_harvest/<label>_<time>/ with
# info.txt (the newest save file's time and the saved frame shot closest to it), to promote by hand into
# harness/ref/save_<scene>_<date> (game data: never in git). Runs from such a save start at that scene.
if [ "${CK:-0}" = 1 ] && [ -n "${VG6_SAVE:-}" ] && [ -d "$EXT/victory_vg6/data_run/7952987A" ]; then
  HV=$EXT/save_harvest/${label}_$(date +%m%d_%H%M); mkdir -p "$HV" && cp -a "$EXT/victory_vg6/data_run/7952987A" "$HV/"
  NEWEST=$(find "$HV/7952987A" -type f -printf '%T@ %p\n' 2>/dev/null | sort -n | tail -1)
  NT=${NEWEST%% *}; NT=${NT%.*}
  NEAR=$(for f in "$OUT"/frame-*.png; do [ -f "$f" ] && echo "$(stat -c %Y "$f") $(basename "$f")"; done | awk -v t="$NT" '{d=$1-t; if (d<0) d=-d; if (best=="" || d<best) {best=d; f=$2}} END {print f}')
  { echo "label $label"; echo "commit $COMMIT"; echo "base save ${VG6_SAVE}"; echo "newest save file $(date -d @${NT:-0} +%FT%T 2>/dev/null) ${NEWEST#* }"
    echo "shot nearest that time $NEAR"; echo "$SAVES"; } > "$HV/info.txt"
  echo "vg6run-save-harvest $HV ($NEAR)" >> "$LOG"
fi
SHOTS=$(ls "$OUT" 2>/dev/null | wc -l); LOST=$(grep -ciE "device (removed|lost|hung)|DEVICE_REMOVED|DXGI_ERROR_DEVICE" "$LOG")
# A frame shot asked for (VICTORY_SHOT) that left no complete shot in its folder fails loudly.
if [ -n "${VICTORY_SHOT:-}" ] && [ -z "${VICTORY_CAPSULE:-}" ]; then   # (with a capsule, VICTORY_SHOT is only its scene trigger)
  SHOTDIR=$(cygpath -u "$VICTORY_SHOT" 2>/dev/null || echo "$VICTORY_SHOT")
  if ! ls "$SHOTDIR"/shot-*/done >/dev/null 2>&1; then ENDED="$ENDED SHOT_NOT_TAKEN(${VICTORY_SHOT_AT:-take})"; fi
fi
# The same for a CGBJ record (VICTORY_RECORD): capture-*/frame.bin = taken, failed.txt = it failed.
if [ -n "${VICTORY_RECORD:-}" ]; then
  RECDIR=$(cygpath -u "$VICTORY_RECORD" 2>/dev/null || echo "$VICTORY_RECORD")
  if ls "$RECDIR"/capture-*/frame.bin >/dev/null 2>&1; then ENDED="$ENDED RECORDED($(ls -d "$RECDIR"/capture-* | tail -1 | xargs basename))"
  else ENDED="$ENDED RECORD_NOT_TAKEN(${VICTORY_RECORD_AT:-go}$(ls "$RECDIR"/capture-*/failed.txt >/dev/null 2>&1 && echo ',failed'))"; fi
fi
if [ -n "$TAKEP" ]; then   # the log trigger: whether its line came
  for c in $(ps -ef | awk -v p=$TAKEP '$3==p{print $2}'); do kill $c 2>/dev/null; done; kill $TAKEP 2>/dev/null   # tail + grep
  if [ -s "$LOG.take" ]; then ENDED="$ENDED TAKE_ON_LOG(seen)"; else ENDED="$ENDED TAKE_ON_LOG(never)"; fi
fi
if [ -n "$TRIGP" ]; then   # the content trigger: where it fired, or that it never did
  kill $TRIGP 2>/dev/null
  TF=$(grep -o 'take at frame [0-9]*' "$LOG.trigger" 2>/dev/null | sed 's/take at frame /f/' | paste -sd, -)
  ENDED="$ENDED TRIGGER(${VG6_SHOT_SCENE:-$VG6_SHOT_EVENT}: ${TF:-never})"   # takes in order, e.g. corridor,office: f2160,f3180
fi
# The console profile the run used (cgbase: --console series-s|series-x in VG6_RUN_ARGS; none = the build's default, X).
case " ${VG6_RUN_ARGS:-} " in *series-s*) PROF=S;; *series-x*) PROF=X;; *) PROF="X(default)";; esac
echo "$(date +%H:%M) vg6 $label rc=$RC dur=${DUR}s commit=$COMMIT ref=$BREF tdr=${TDR:-?} builds=${BUILDS}s shots=$SHOTS devlost_lines=$LOST ck=${CK:--} last=$(ls -t "$OUT" 2>/dev/null | head -1) log=$LOG profile=$PROF$ENDED" | tee -a $H/vg6_history.txt
python $H/res_plot.py "$label" > /dev/null 2>&1   # ext/shots/vg6_<label>/resources.png
}; exit
