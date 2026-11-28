#!/bin/bash
# offline_check.sh: the whole offline ladder for one commit, without anyone queuing it by hand (laptop lane).
#   bash harness/offline_check.sh run <ref>      T1 (lap.sh gate, laptop) and T4 (t4_check.sh, PC, WARP, Idle) now,
#                                                T3 (replay_gate.sh on the T3 frames) queued as an exclusive runq job;
#                                                each part refreshes the combined verdict when it ends
#   bash harness/offline_check.sh combine <sha>  rewrite harness/.gate/<sha>.all from the parts
#   bash harness/offline_check.sh watch          the watcher: every OC_EVERY (300) s, each ref in
#                                                harness/ref/offline_watch.txt (default local/cgbase) whose current
#                                                commit has no .all gets `run` (one check at a time)
# .gate/<sha>.all: first line "<PASS|CHANGED|FAIL|PENDING> <sha> <time>", then one line per tier:
#   T1 <verdict> .gate/<sha>        (lap.sh gate: validate, regress, dataflow, control)
#   T3 <verdict> .gate/<sha>.t3     (replay_gate: golden frames on the card; NONE until frames exist)
#   T4 <verdict> .gate/<sha>.t4     (t4_check: coherence scenarios on WARP)
# Overall: FAIL if any part fails, else PENDING if one is still running or queued, else CHANGED if one changed, else
# PASS. T3 frames: harness/ref/t3_frames.txt (one line of frame names under ext/rec).
set -u
H=$HOME/gta/harness; REPO=$HOME/gta/ext/victory-gta6; G=$H/.gate
mkdir -p "$G"

first_word() { [ -s "$1" ] && head -1 "$1" | cut -d' ' -f1; }

combine() {
    local sha=$1 t1 t3 t4 all
    t1=$(first_word "$G/$sha"); t3=$(first_word "$G/$sha.t3"); t4=$(first_word "$G/$sha.t4")
    [ -z "$t1" ] && t1=$(cat "$G/$sha.t1.state" 2>/dev/null)
    [ -z "$t3" ] && t3=$(cat "$G/$sha.t3.state" 2>/dev/null)
    [ -z "$t4" ] && t4=$(cat "$G/$sha.t4.state" 2>/dev/null)
    t1=${t1:-MISSING}; t3=${t3:-MISSING}; t4=${t4:-MISSING}
    all=PASS
    for v in "$t1" "$t3" "$t4"; do
        case "$v" in FAIL|BLIND) all=FAIL ;; esac
    done
    if [ $all != FAIL ]; then
        for v in "$t1" "$t3" "$t4"; do case "$v" in PENDING|RUNNING|QUEUED|MISSING|ERROR) all=PENDING ;; esac; done
    fi
    if [ $all = PASS ]; then
        for v in "$t1" "$t3" "$t4"; do [ "$v" = CHANGED ] && all=CHANGED; done
    fi
    { echo "$all $sha $(date +%FT%T)"
      echo "T1 $t1 .gate/$sha"
      echo "T3 $t3 .gate/$sha.t3"
      echo "T4 $t4 .gate/$sha.t4"; } > "$G/$sha.all.tmp" && mv "$G/$sha.all.tmp" "$G/$sha.all"
}

case "${1:-}" in
combine)
    combine "${2:?sha}" ;;
run)
    ref=${2:?ref}
    sha=$(git -C "$REPO" rev-parse --verify "$ref^{commit}") || exit 2
    echo RUNNING > "$G/$sha.t1.state"; echo RUNNING > "$G/$sha.t4.state"
    # The whole T3 frame list goes into the job; replay_gate picks the frames at RUN time (recorded, with cuts).
    # (Filtering here on baseline.txt froze the list at queue time: c4efd54 ran gs_intro only, because the other
    # baselines were still being saved.) A frame without a baseline then shows up loudly ("no baseline": FAIL).
    # 2026-11-28 (lead): no T3 for a commit whose own change is test-only or docs-only (T3 replays shader translations
    # and cannot see a test file or a doc; three such gates cost ~1 h of GPU on 11-28). Tests inside a code file
    # (a #[cfg(test)] module) are not caught by name: park those gates by hand (TOOLS.md "Replay gate").
    t3skip=
    if par=$(git -C "$REPO" rev-parse --verify -q "$sha^"); then
        chg=$(git -C "$REPO" diff --name-only "$par" "$sha")
        if [ -n "$chg" ] && ! echo "$chg" | grep -qvE '(^|/)(tests?|benches|docs)/|_tests?\.rs$|\.md$|^harness/'; then
            t3skip="SKIPPED test/docs-only change since ${par:0:9}"
        fi
    fi
    frames=
    for f in $(cat "$H/ref/t3_frames.txt" 2>/dev/null); do
        d=$HOME/gta/ext/rec/$f
        [ -d "$d/capture-1" ] && { [ -s "$d/cuts_min.txt" ] || [ -s "$d/cuts.txt" ]; } && frames="$frames $f"
    done
    [ -n "$frames" ] && frames=$(cat "$H/ref/t3_frames.txt")
    if [ -n "$t3skip" ]; then
        echo "$t3skip" > "$G/$sha.t3.state"
    elif [ -n "$frames" ] && RG_FRAMES="$frames" bash "$H/replay_gate.sh" queue "$sha" > "$G/$sha.t3.queue.txt" 2>&1; then
        echo QUEUED > "$G/$sha.t3.state"
    else
        echo NONE > "$G/$sha.t3.state"
    fi
    combine "$sha"
    # T1 on the laptop and T4 on the PC (WARP, Idle) side by side; each refreshes .all when it ends.
    # A tier that ends without its verdict file (transport, build of the tool) is ERROR: rerun it, it is not a FAIL.
    ( bash "$H/lap.sh" gate "$sha" > "$G/$sha.t1.log" 2>&1
      if [ -s "$G/$sha" ]; then rm -f "$G/$sha.t1.state"; else echo ERROR > "$G/$sha.t1.state"; fi; combine "$sha" ) &
    ( bash "$H/t4_check.sh" "$sha" > "$G/$sha.t4.log" 2>&1
      if [ -s "$G/$sha.t4" ]; then rm -f "$G/$sha.t4.state"; else echo ERROR > "$G/$sha.t4.state"; fi; combine "$sha" ) &
    wait
    combine "$sha"
    cat "$G/$sha.all" ;;
watch)
    # One watcher (Git Bash has no flock): a live pid in .offline_watch.pid means one is running.
    p=$(cat "$H/.offline_watch.pid" 2>/dev/null)
    if [ -n "$p" ] && kill -0 "$p" 2>/dev/null; then echo "offline_check: a watcher is already running ($p)"; exit 1; fi
    echo $$ > "$H/.offline_watch.pid"
    while :; do
        for ref in $(grep -v '^#' "$H/ref/offline_watch.txt" 2>/dev/null || echo local/cgbase); do
            sha=$(git -C "$REPO" rev-parse --verify "$ref^{commit}" 2>/dev/null) || continue
            [ -e "$G/$sha.all" ] && continue
            echo "$(date +%FT%T) $ref $sha: offline check" >> "$H/offline_watch.log"
            bash "$H/offline_check.sh" run "$sha" >> "$H/offline_watch.log" 2>&1
        done
        # A T3 frame that is recorded and has cuts but no baseline yet gets its first baseline saved at
        # harness/ref/t3_baseline_ref.txt (one queued save per frame; .gate/t3save_<frame>.queued marks it).
        for f in $(cat "$H/ref/t3_frames.txt" 2>/dev/null); do
            d=$HOME/gta/ext/rec/$f
            [ -d "$d/capture-1" ] && { [ -s "$d/cuts_min.txt" ] || [ -s "$d/cuts.txt" ]; } || continue
            [ -s "$d/baseline.txt" ] || [ -e "$G/t3save_$f.queued" ] && continue
            # The first baseline is the recording's own commit (golden.txt), so the strict recording check binds;
            # else harness/ref/t3_baseline_ref.txt. The replay tool is local/cgbase (1d7a50f+: timing judgeable).
            bref=$(awk '$1 == "commit" {print $2}' "$d/golden.txt" 2>/dev/null)
            [ -n "$bref" ] && bref=$(git -C "$REPO" rev-parse --verify "$bref^{commit}" 2>/dev/null)
            [ -n "$bref" ] || bref=$(head -1 "$H/ref/t3_baseline_ref.txt" 2>/dev/null); bref=${bref:-local/cgbase}
            echo "$(date +%FT%T) T3 frame $f: first baseline at $bref" >> "$H/offline_watch.log"
            RG_FRAMES=$f bash "$H/replay_gate.sh" queue "$bref" --save >> "$H/offline_watch.log" 2>&1 && touch "$G/t3save_$f.queued"
        done
        sleep "${OC_EVERY:-300}"
    done ;;
*)
    sed -n '2,16p' "$0"; exit 2 ;;
esac
