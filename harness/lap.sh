#!/bin/bash
# lap.sh: the Linux laptop as an offline worker (ssh laptop; everything under ~/sandbox there).
# Each lane gets its own worktree ~/sandbox/wt/<lane> and target dir ~/sandbox/tgt/<lane>; LAP_LANE=<name>
# (default: the ref's name for sync-src/gate, "linux-tools" otherwise). A lock per lane around sync/build/gate.
#   lap.sh sync-src [ref]        bundle <ref> (default local/linux-tools) from ext/victory-gta6, check it out in the
#                                lane's worktree (detached; edits there are discarded), apply the Linux gates the ref
#                                lacks (LAP_GATES, see GATES below; a gate that does not fit is skipped and the build
#                                names what is left), build victory + capsule/wave_interp/trace_view. LAP_NOBUILD=1.
#   lap.sh gate-full [--save] <ref>  the full-title stage: translate --validate over ~/sandbox/data/shaders_all
#                                (25,889 containers) vs ~/sandbox/baseline_full; on demand and nightly (farm).
#   lap.sh test <ref> [args...]  sync <ref> (no build) and `cargo test <args>` in the lane's worktree (default
#                                --release -p victory-shader -p victory-core -p victory-formats -p victory-pipeline:
#                                the crates that test on Linux). Log ~/sandbox/tgt/<lane>.test.log.
#   lap.sh gate [--save] <ref>   sync-src + build, then translate --validate over the gate corpus
#                                (~/sandbox/data/gate_corpus.txt: shaders_v1 + the 52 builder containers), wave_interp
#                                regress (golden capsules, data/golden-<base>.txt), dataflow index; PASS/FAIL vs the
#                                baseline of the ref's base line (cgbase or tools6c, by ancestry; LAP_BASELINE=)
#                                against ~/sandbox/baseline (--save makes this run the baseline: do it on local/main).
#                                Verdict per commit in harness/.gate/<sha> for vg6_try's pre-flight.
#   lap.sh replay <cap> [seq...] card replay on the laptop's 4070 (Wine + vkd3d-proton) with the lane's translator,
#                                each dispatch alone (CHAIN=0); lane must hold capsule_replay (capture branches).
#                                Summary: ~/sandbox/replay/<lane>/<cap>/summary.txt. Compare: harness/lap/replay_cmp.py
#   lap.sh corpus                refresh ~/sandbox/data/shaders_v2 = shaders_v1 + title programs v1 lacks, from the
#                                VICTORY_SHADER_SAVE dumps of runs (LAP_DUMPS, default ext/shader_dumps: only new
#                                *.cdxil are sent) and the golden capsules' pipelines. Then re-save the baseline.
#   lap.sh farm start|stop|status   the differential farm (harness/lap/farm.py): every golden-capsule dispatch on the
#                                4070 (Wine) vs wave_interp, while the laptop is idle, nice 19; ranked divergences in
#                                ~/sandbox/farm/summary.md (`lap.sh get farm/summary.md`).
#   lap.sh sync-cap <dir>        copy a capsule (or another small data dir) to ~/sandbox/data/caps/<name>
#   lap.sh run <cmd...>          run in the lane's worktree with ~/sandbox/env.sh: PATH has the lane's victory,
#                                wave_interp, capsule; VICTORY_DXIL, VICTORY_DATAFLOW, $CAPS = ~/sandbox/data/caps,
#                                $CARGO_TARGET_DIR = the lane's. One quoted argument = a shell line run there
#                                ('wave_interp regress $CAPS/cap3d | tail'); several = argv.
#   lap.sh get <remote> [local]  copy a file or dir back (remote paths are relative to ~/sandbox)
#   lap.sh status                lanes (commit, binaries), data, load
# Builds and tests take one of LAP_SLOTS (2) machine-wide slots, -j LAP_JOBS (10) each, so lanes cannot starve
# each other; gate steps take locks/cpu.lock, replays locks/gpu.lock.
# Rules (laptop lane): touch nothing outside ~/sandbox, no sudo, never game binaries/keys/xvd or the game dumps,
# never run the game there. Caps are ~250 MB; the guard refuses dirs over LAP_MAX_MB (default 2048).
set -euo pipefail
HOST=${LAP_HOST:-laptop}
GTA=$HOME/gta
REPO=$GTA/ext/victory-gta6
HARNESS=$GTA/harness
TMP=${TMPDIR:-/tmp}
# Linux gate commits, applied in order where the ref lacks them (laptop commits, gone at the next sync):
# 737b0d0 the gates for the cgbase tree (local/linux-gates-cg; applies only to that lineage, skipped elsewhere),
# 4d57209 the gates on local/main (local/linux-gates-main), 392e22e parallel translate --validate,
# 44be099 + 0630513 the capsule-branch gates (local/linux-tools), 6e75f61 thread-limit's impl Translated.
GATES=${LAP_GATES:-737b0d0 4d57209 392e22e 44be099 0630513 6e75f61}
JOBS=${LAP_JOBS:-10}; SLOTS=${LAP_SLOTS:-2}
# Gate baselines, one per base line, picked by the ref's ancestry: a ref containing CGBJ f4b48ad compares with
# ~/sandbox/baseline-cgbase (golden capsules data/golden-cgbase.txt), any other (the fxceless/tools6c line) with
# baseline-tools6c (data/golden-tools6c.txt); LAP_BASELINE=<name> overrides. The full stage: baseline_full-<name>.
CGBJ=f4b48ad
base_of() { # base_of <sha>: the base line the commit belongs to
    if [ -n "${LAP_BASELINE:-}" ]; then echo "$LAP_BASELINE"
    elif git -C "$REPO" merge-base --is-ancestor "$CGBJ" "$1" 2>/dev/null; then echo cgbase
    else echo tools6c; fi
}

gate_env() { # the caller's VICTORY_* switches for a gate run (values without spaces); host wave and paths excluded
    env | grep -E '^VICTORY_[A-Z0-9_]+=[^ ]*$' | grep -vE '^VICTORY_(DXIL|DATAFLOW|EMIT_DUMP|HOST_MAX_WAVE|HOST_WAVE)=' | sort | xargs || true
}

lane_of() { local l=${LAP_LANE:-${1#local/}}; l=${l//[^A-Za-z0-9._-]/-}; case "$l" in cpu|data|git|gpu|slot*) l="lane-$l";; esac; echo "${l:-linux-tools}"; }  # lead 11-29: lane names must not match the machine-wide lock files (cpu.lock self-deadlock)

remote() { # remote <bash script>: run under bash on the laptop with the sandbox env and the lane's paths
    ssh "$HOST" "bash -c $(printf '%q' "cd ~/sandbox && . ./env.sh && LANE=$(printf '%q' "$LANE") && \
WT=\$HOME/sandbox/wt/\$LANE TGT=\$HOME/sandbox/tgt/\$LANE && export LANE WT CARGO_TARGET_DIR=\$TGT \
PATH=\$TGT/release:\$TGT/cr/release:\$PATH CAPS=\$HOME/sandbox/data/caps JOBS=$JOBS SLOTS=$SLOTS && \
mkdir -p locks tmp && take_slot() { while :; do for n in \$(seq 0 \$((SLOTS - 1))); do exec 6>\$HOME/sandbox/locks/slot\$n.lock; \
flock -n 6 && return 0; done; sleep 3; done; } && $1")"
}

sync_src() { # sync_src <ref> [tail]: bundle, check out exactly <ref>'s commit in the lane's worktree, commit the gates
    # it lacks on top (laptop-local commits "lap gate <sha>"), build, then run <tail> (a bash script, cwd ~/sandbox)
    # in the SAME session under the lane lock, so nothing can re-sync the worktree between the build and the tail.
    # Exit: 3 = transport/checkout (no verdict), 4 = build failed, else the tail's status.
    local ref=$1 tail=${2:-} b g i=0 grefs=()
    SHA=$(git -C "$REPO" rev-parse --verify "$ref^{commit}") || return 3
    git -C "$REPO" update-ref "refs/lap/$LANE/sync" "$SHA" || return 3
    for g in $GATES; do
        git -C "$REPO" update-ref "refs/lap/$LANE/gate$i" "$(git -C "$REPO" rev-parse --verify "$g^{commit}")" || return 3
        grefs+=("refs/lap/$LANE/gate$i"); i=$((i + 1))
    done
    b=$(mktemp "$TMP/lap_sync.XXXXXX.bundle") || return 3
    git -C "$REPO" bundle create "$b" "refs/lap/$LANE/sync" "${grefs[@]}" 2>/dev/null || { rm -f "$b"; return 3; }
    ssh "$HOST" "mkdir -p ~/sandbox/dl" || { rm -f "$b"; return 3; }
    scp -q "$b" "$HOST:sandbox/dl/sync-$LANE-$SHA.bundle" || { rm -f "$b"; return 3; }
    rm -f "$b"
    echo "lap[$LANE]: $ref = ${SHA:0:9}"
    # On a conflict (the ref's code differs where a gate goes) the ref's side is kept; the build then tells.
    remote "GATES='${grefs[*]}' NOBUILD=${LAP_NOBUILD:-0} SHA=$SHA; $(cat <<'EOS'
exec 9>locks/$LANE.lock; flock 9
[ -d git ] || git init -q --bare git
B=$HOME/sandbox/dl/sync-$LANE-$SHA.bundle
flock locks/git.lock git -C git fetch -q "$B" "+refs/lap/$LANE/*:refs/lap/$LANE/*" || exit 3
rm -f "$B"
[ "$(git -C git rev-parse "refs/lap/$LANE/sync")" = "$SHA" ] || { echo "lap: fetched ref is not $SHA"; exit 3; }
if [ ! -d "$WT" ]; then
    flock locks/git.lock git -C git worktree add -q --detach "$WT" "$SHA" || exit 3
fi
cd "$WT" && git checkout -q -f --detach "$SHA" && git clean -qfdx || exit 3
[ "$(git rev-parse HEAD)" = "$SHA" ] || { echo "lap: HEAD is not $SHA"; exit 3; }
git log --oneline -1
for g in $GATES; do
    if git merge-base --is-ancestor "$g" HEAD; then
        echo "lap: $(git rev-parse --short "$g") in the ref"
    elif git cherry-pick -n -X ours "$g" >/dev/null 2>&1; then
        if git diff --cached --quiet; then
            echo "lap: $(git rev-parse --short "$g") already in the ref's code"
        else
            git -c user.name=lap -c user.email=lap@localhost commit -q --no-verify -m "lap gate $(git rev-parse "$g")" || exit 3
            echo "lap: $(git rev-parse --short "$g") applied (laptop commit)"
        fi
    else
        git cherry-pick --abort 2>/dev/null; git reset -q --hard HEAD; git clean -qfdx
        echo "lap: $(git rev-parse --short "$g") does not apply here (skipped)"
    fi
done
# What is built is $SHA plus laptop gate commits only.
git rev-list "$SHA..HEAD" --format=%s | grep -v '^commit ' | grep -qv '^lap gate ' && { echo "lap: worktree is not $SHA + gates"; exit 3; }
if [ "$NOBUILD" != 1 ]; then
    mkdir -p "$TGT"
    take_slot
    ok=1
    cargo build --release -p victory -j $JOBS --message-format short > "$TGT.build.log" 2>&1 || ok=0
    grep -E '^(error|warning: unused)|error\[|Finished' "$TGT.build.log" | tail -20
    if [ -d tools/capture_replay ]; then
        (cd tools/capture_replay && CARGO_TARGET_DIR=$TGT/cr cargo build --release -j $JOBS \
            -p capsule -p wave_interp -p trace_view --message-format short) > "$TGT.build-cr.log" 2>&1 || ok=0
        grep -E 'error|Finished' "$TGT.build-cr.log" | tail -20
    fi
    exec 6>&-
    [ $ok = 1 ] || { echo "lap: BUILD FAILED (log ~/sandbox/tgt/$LANE.build*.log)"; exit 4; }
fi
EOS
)
cd \$HOME/sandbox || exit 3
$tail"
}

cmd=${1:-}; shift || true
case "$cmd" in
sync-src)
    ref=${1:-local/linux-tools}; LANE=$(lane_of "$ref")
    sync_src "$ref"
    ;;
gate)
    save=0; [ "${1:-}" = --save ] && { save=1; shift; }
    ref=${1:?usage: lap.sh gate [--save] <ref>}; LANE=$(lane_of "$ref")
    began=$(date +%s)
    scp -q "$HARNESS/lap_gate.py" "$HOST:sandbox/dl/lap_gate.py" || { echo "GATE $ref: no verdict (scp)"; exit 3; }
    SHA=$(git -C "$REPO" rev-parse --verify "$ref^{commit}") || { echo "GATE $ref: no such commit"; exit 3; }
    BASE=$(base_of "$SHA"); BL=baseline-$BASE
    echo "lap[$LANE]: base line $BASE -> ~/sandbox/$BL"
    # The baseline this run is compared with (read before a --save can advance it), with its own link in the chain.
    BASE0=$(ssh "$HOST" "cat ~/sandbox/$BL/ref.txt 2>/dev/null; tail -n 1 ~/sandbox/$BL/chain.txt 2>/dev/null | sed 's/.* gated against /<-/; s/: .*//'" | tr ' ' '@' | paste -sd, -)
    out=$(mktemp "$TMP/lap_gate.XXXXXX")
    set +e
    # Build and gate run in one remote session under the lane lock (sync_src's tail): the verdict is for exactly
    # the commit checked out there ($SHA, plus laptop gate commits), verified before the build.
    sync_src "$ref" "SAVE=$save REF=$(printf '%q' "$ref") GATE_ENV=$(printf '%q' "$(gate_env)") BL=$BL BASE=$BASE; $(cat <<'EOS'
G=$HOME/sandbox/gate/$LANE; rm -rf "$G"; mkdir -p "$G/caps"
echo "$REF ${SHA:0:9}" > "$G/ref.txt"
git -C "$WT" log --format='%H %s' "$SHA^..HEAD" > "$G/tested.txt"
# Host wave 32 (NVIDIA) under both spellings (trees read one or the other), plus the caller's VICTORY_*
# switches (GATE_ENV); recorded in env.txt. Emitted-code hashes: the tree's own `emitted <hash>` list lines,
# else VICTORY_EMIT_DUMP files (lap_gate.py hashes them).
export VICTORY_HOST_MAX_WAVE=32 VICTORY_HOST_WAVE=32
[ -n "$GATE_ENV" ] && export $GATE_ENV
env | grep '^VICTORY_' | sort > "$G/env.txt"
DUMP=; grep -q '  emitted ' "$WT/apps/victory/src/translate.rs" || { DUMP=1; mkdir -p "$G/emit" "$G/control/emit"; }
# The heavy steps take the machine-wide CPU lock: two gates run one after the other, not interleaved.
exec 8>locks/cpu.lock; flock 8
t=$(date +%s)
corpus=$(grep -v '^#' data/gate_corpus.txt 2>/dev/null | xargs); corpus=${corpus:-data/shaders_v1}
echo "$corpus" > "$G/corpus.txt"
env ${DUMP:+VICTORY_EMIT_DUMP=$G/emit} victory translate --validate --list $corpus > "$G/validate.txt" 2> "$G/validate.err"
echo "validate $(( $(date +%s) - t )) s" >> "$G/times.txt"
# Control: the same corpus at host wave 64 must change translations (else the gate is blind to changes).
mkdir -p "$G/control"
env VICTORY_HOST_MAX_WAVE=64 VICTORY_HOST_WAVE=64 ${DUMP:+VICTORY_EMIT_DUMP=$G/control/emit}     victory translate --list $corpus > "$G/control/validate.txt" 2>/dev/null
t=$(date +%s); caps=()
GOLD=data/golden-$BASE.txt; [ -f "$GOLD" ] || GOLD=data/golden.txt
echo "$GOLD: $(grep -v '^#' "$GOLD" | xargs)" > "$G/golden.txt"
for c in $(grep -v '^#' "$GOLD" 2>/dev/null); do
    (exec 7>locks/data.lock; flock -s 7; cp -r "data/caps/$c" "$G/caps/$c"); rm -rf "$G/caps/$c/interp"; caps+=("$G/caps/$c")
done
# wave_interp and dataflow: the ref's own if it has them, else the linux-tools lane's (sync-src local/linux-tools).
# wave_interp is the CPU reference: its verdicts change only with wave_interp itself, not with the ref's translator.
# Regress verdicts depend on the wave_interp version, not on the ref's translation: always the same one (the
# linux-tools lane, capture-lab tip), and compared with the baseline only when it is the same binary.
WI=${LAP_GATE_WI:-tgt/linux-tools/cr/release/wave_interp}
DF=victory; victory dataflow --help >/dev/null 2>&1 || DF=tgt/linux-tools/release/victory
echo "tools     wave_interp $WI, dataflow $DF" > "$G/tools.txt"
sha256sum "$WI" 2>/dev/null | cut -c1-16 > "$G/wave_interp.sha"
if [ ${#caps[@]} -gt 0 ] && [ -x "$WI" ]; then
    base=(); [ -f $BL/regress.save ] && [ "$SAVE" != 1 ] && cmp -s "$G/wave_interp.sha" $BL/wave_interp.sha && base=(--baseline $BL/regress.save)
    "$WI" regress "${caps[@]}" --approx --save "$G/regress.save" "${base[@]}" > "$G/regress.txt" 2>&1
    echo "rc=$?" >> "$G/regress.txt"
fi
echo "regress $(( $(date +%s) - t )) s" >> "$G/times.txt"
t=$(date +%s)
"$DF" dataflow index $corpus --index "$G/df" --jobs 20 > "$G/dataflow.log" 2>&1
echo "dataflow $(( $(date +%s) - t )) s" >> "$G/times.txt"
# The Windows builds compile (cargo check, x86_64-pc-windows-gnu with mingw: the cfg(windows) code the Linux build
# skips): the play build (default features: capsule off, its no-op stubs) and the diagnostics build. A ref that
# breaks either FAILs T1 (vrt's e5d6798 broke the play build's stubs unseen).
t=$(date +%s)
rustup target add x86_64-pc-windows-gnu >/dev/null 2>&1
: > "$G/wincheck.txt"
for fs in "play:" "diagnostics:--features diagnostics"; do
    name=${fs%%:*}; feat=${fs#*:}
    (cd "$WT" && CARGO_TARGET_DIR=$TGT/wincheck cargo check --release --target x86_64-pc-windows-gnu -p victory $feat \
        -j $JOBS --message-format short) > "$G/wincheck_$name.log" 2>&1
    rc=$?
    errs=$(grep -c "error" "$G/wincheck_$name.log")
    echo "$name $([ $rc = 0 ] && echo PASS || echo FAIL) rc=$rc $(grep -m1 -E "^(crates|apps)/.*error" "$G/wincheck_$name.log" | cut -c1-200)" >> "$G/wincheck.txt"
done
echo "wincheck $(( $(date +%s) - t )) s" >> "$G/times.txt"
exec 8>&-
# Compare with the current baseline first; --save advances it only after a PASS against it (the chain: baseline N
# was gated against N-1, in $BL/chain.txt), or when there is none yet.
if [ -d $BL ]; then python3 -I dl/lap_gate.py "$G" $BL; rc=$?
else echo "GATE $REF ${SHA:0:9}: FIRST BASELINE for $BL (nothing to compare)"; rc=0; fi
if [ "$SAVE" = 1 ]; then
    if [ $rc = 0 ]; then
        prev=$(cat $BL/ref.txt 2>/dev/null || echo first)
        rm -rf $BL.new && mkdir $BL.new && cp -r "$G"/ref.txt "$G"/corpus.txt "$G"/tested.txt "$G"/env.txt "$G"/wave_interp.sha "$G"/validate.txt "$G"/regress.* "$G"/times.txt $BL.new/ 2>/dev/null
        [ -f "$G/df/dataflow.tsv" ] && sort "$G/df/dataflow.tsv" > $BL.new/dataflow.sorted.tsv
        [ -d "$G/emit" ] && cp -r "$G/emit" $BL.new/
        cp $BL/chain.txt $BL.new/ 2>/dev/null
        echo "$(date +%FT%T) $REF ${SHA:0:9} gated against $prev: PASS" >> $BL.new/chain.txt
        rm -rf $BL && mv $BL.new $BL
        echo "lap: $BL advanced to $REF ${SHA:0:9} (gated against $prev)"
    else
        echo "lap: $BL NOT advanced: $REF did not pass against $(cat $BL/ref.txt 2>/dev/null)"
    fi
fi
exit $rc
EOS
)" | tee "$out"; rc=${PIPESTATUS[0]}
    set -e
    echo "lap[$LANE]: gate took $(( $(date +%s) - began )) s"
    # The verdict per commit, for vg6_try.sh's pre-flight (preflight.sh reads the first word): .gate/<full sha> =
    # "PASS|FAIL <ref> <time> <sha> baseline=<ref sha>", then the gate's summary lines. Only for a verdict on
    # exactly that commit: 0 = PASS, 1 = FAIL (gate), 4 = FAIL (build). 3 (transport/checkout), 255 (ssh) and
    # anything else write nothing.
    case $rc in
    0|1|4)
        v=$([ $rc = 0 ] && echo PASS || echo FAIL)
        base=$BASE:${BASE0:-none}
        mkdir -p "$HARNESS/.gate"
        # A run with switches is a different test: its verdict goes to .gate/<sha>.sw-<hash of the switches>.
        sw=$(gate_env); mk=$SHA; [ -n "$sw" ] && mk=$SHA.sw-$(printf '%s' "$sw" | sha1sum | cut -c1-8)
        { echo "$v $ref $(date +%FT%T) $SHA baseline=${base:-none}${sw:+ switches=${sw// /,}}"
          [ $rc = 4 ] && echo "  build failed on the laptop (tgt/$LANE.build*.log)"
          sed -n '/^GATE /,$p' "$out"; } > "$HARNESS/.gate/$mk.tmp" && mv "$HARNESS/.gate/$mk.tmp" "$HARNESS/.gate/$mk" ;;
    *) echo "lap[$LANE]: no verdict written (rc $rc)" ;;
    esac
    rm -f "$out"
    exit $rc
    ;;
gate-full)
    # The full-title stage: translate --validate over all 25,889 title containers (~/sandbox/data/shaders_all,
    # extracted by dataflow), compared with ~/sandbox/baseline_full. On demand (and nightly from the farm); the fast
    # gate stays as it is. Results in ~/sandbox/gate/<lane>-full/. No pre-flight marker.
    save=0; [ "${1:-}" = --save ] && { save=1; shift; }
    ref=${1:?usage: lap.sh gate-full [--save] <ref>}; LANE=$(lane_of "$ref")
    SHA=$(git -C "$REPO" rev-parse --verify "$ref^{commit}") || exit 3
    BASE=$(base_of "$SHA"); BL=baseline-$BASE; echo "lap[$LANE]: base line $BASE -> ~/sandbox/baseline_full-$BASE"
    began=$(date +%s)
    scp -q "$HARNESS/lap_gate.py" "$HOST:sandbox/dl/lap_gate.py" || exit 3
    set +e
    sync_src "$ref" "SAVE=$save REF=$(printf '%q' "$ref") GATE_ENV=$(printf '%q' "$(gate_env)") BLF=baseline_full-$BASE; $(cat <<'EOS'
G=$HOME/sandbox/gate/$LANE-full; rm -rf "$G"; mkdir -p "$G"
echo "$REF ${SHA:0:9}" > "$G/ref.txt"
git -C "$WT" log --format='%H %s' "$SHA^..HEAD" > "$G/tested.txt"
# Host wave 32 (NVIDIA) under both spellings (trees read one or the other), plus the caller's VICTORY_*
# switches (GATE_ENV); recorded in env.txt. Emitted-code hashes: the tree's own `emitted <hash>` list lines,
# else VICTORY_EMIT_DUMP files (lap_gate.py hashes them).
export VICTORY_HOST_MAX_WAVE=32 VICTORY_HOST_WAVE=32
[ -n "$GATE_ENV" ] && export $GATE_ENV
env | grep '^VICTORY_' | sort > "$G/env.txt"
DUMP=; grep -q '  emitted ' "$WT/apps/victory/src/translate.rs" || { DUMP=1; mkdir -p "$G/emit" "$G/control/emit"; }
exec 8>locks/cpu.lock; flock 8
t=$(date +%s)
env ${DUMP:+VICTORY_EMIT_DUMP=$G/emit} victory translate --validate --list --jobs 20 data/shaders_all > "$G/validate.txt" 2> "$G/validate.err"
echo "validate-full $(( $(date +%s) - t )) s" >> "$G/times.txt"
exec 8>&-
grep -E '^(containers|programs|DXIL|  )' "$G/validate.txt" | grep -v '^  *[0-9a-f./]*@' | head -40 > "$G/summary.txt"
if [ "$SAVE" = 1 ]; then
    rm -rf $BLF.new && mkdir $BLF.new && cp "$G"/ref.txt "$G"/tested.txt "$G"/env.txt "$G"/validate.txt "$G"/times.txt $BLF.new/
    [ -d "$G/emit" ] && cp -r "$G/emit" $BLF.new/
    rm -rf $BLF && mv $BLF.new $BLF
fi
python3 -I dl/lap_gate.py "$G" $BLF
EOS
)"; rc=$?
    set -e
    echo "lap[$LANE]: gate-full took $(( $(date +%s) - began )) s"
    exit $rc
    ;;
test)
    ref=${1:?usage: lap.sh test <ref> [cargo test args...]}; shift; LANE=$(lane_of "$ref")
    [ $# -gt 0 ] || set -- --release -p victory-shader -p victory-core -p victory-formats -p victory-pipeline
    LAP_NOBUILD=1 sync_src "$ref" "take_slot; cd \"\$WT\" && \
        cargo test -j \$JOBS $(printf '%q ' "$@") 2>&1 | tee \"\$TGT.test.log\" | \
        grep -E '^test result|Running|^error|FAILED|panicked'; exit \${PIPESTATUS[0]}"
    ;;
replay)
    cap=${1:?usage: lap.sh replay <capsule name> [seq...]}; shift
    LANE=$(lane_of "")
    scp -q "$HARNESS/lap/replay.sh" "$HARNESS/lap/replay_all.sh" "$HOST:sandbox/wine/"
    remote "exec 9>locks/\$LANE.lock; flock 9; exec 8>locks/gpu.lock; flock 8; \
        bash wine/replay_all.sh \"\$LANE\" $(printf '%q ' "$cap" "$@")"
    ;;
corpus)
    LANE=$(lane_of "")
    dumps=${LAP_DUMPS:-$GTA/ext/shader_dumps}
    scp -q "$HARNESS/lap/corpus_merge.py" "$HOST:sandbox/dl/corpus_merge.py"
    ssh "$HOST" "mkdir -p ~/sandbox/data/dumps"
    if [ -d "$dumps" ]; then
        have=$(ssh "$HOST" "cd ~/sandbox/data && ls shaders_v1 dumps 2>/dev/null | grep -E '^[0-9a-f]{16}\.[a-z]+\.cdxil$' | sort -u")
        new=$(cd "$dumps" && ls | grep -E '^[0-9a-f]{16}\.[a-z]+\.cdxil$' | sort | comm -23 - <(echo "$have") || true)
        n=$(echo "$new" | grep -c . || true)
        echo "lap: $n new dumped programs in $dumps"
        [ "$n" -gt 0 ] && echo "$new" | (cd "$dumps" && tar cf - -T -) | ssh "$HOST" "tar xf - -C ~/sandbox/data/dumps"
    fi
    remote "cd data && caps=\$(grep -v '^#' golden.txt | sed 's|^|caps/|' | xargs) && \
        python3 -I ../dl/corpus_merge.py shaders_v2 shaders_v1 dumps \$caps | tail -20"
    echo "lap: gate corpus = ~/sandbox/data/gate_corpus.txt; after a refresh: bash harness/lap.sh gate --save local/main"
    ;;
farm)
    LANE=linux-tools
    case "${1:-status}" in
    start)
        scp -q "$HARNESS/lap/farm.py" "$HOST:sandbox/dl/farm.py"
        scp -q "$HARNESS/lap/replay.sh" "$HOST:sandbox/wine/replay.sh"
        ssh "$HOST" 'cd ~/sandbox && . ./env.sh && mkdir -p farm && FARM_LOAD_MAX=999 setsid -f nice -n 19 python3 -I dl/farm.py \
            >> farm/farm.log 2>&1 < /dev/null; sleep 2; tail -n 2 farm/farm.log' ;;
    stop)
        remote "p=\$(cat farm/farm.pid 2>/dev/null) && kill \$p && echo \"farm \$p stopped\"" ;;
    *)
        remote "p=\$(cat farm/farm.pid 2>/dev/null); kill -0 \$p 2>/dev/null && echo \"farm running (pid \$p)\" || echo 'farm not running'; \
            tail -n 5 farm/farm.log 2>/dev/null; head -n 4 farm/summary.md 2>/dev/null" ;;
    esac
    ;;
sync-cap)
    dir=${1:?usage: lap.sh sync-cap <dir>}
    dir=${dir%/}
    [ -d "$dir" ] || { echo "lap: no dir $dir" >&2; exit 2; }
    case "$(cd "$dir" && pwd)" in
        *victory_game*|*/ext/victory-*) echo "lap: refusing $dir (game files / repo)" >&2; exit 2 ;;
    esac
    bad=$(find "$dir" -type f \( -iname '*.exe' -o -iname '*.dll' -o -iname '*.xvd' -o -iname '*.key' \
        -o -iname '*.cik' -o -iname '*.xex' \) | head -3)
    [ -z "$bad" ] || { echo "lap: refusing $dir, holds: $bad" >&2; exit 2; }
    mb=$(du -sm "$dir" | cut -f1)
    [ "$mb" -le "${LAP_MAX_MB:-2048}" ] || { echo "lap: $dir is $mb MB (> LAP_MAX_MB)" >&2; exit 2; }
    base=$(basename "$dir"); name=${LAP_CAP_NAME:-$base}   # LAP_CAP_NAME: the name on the laptop (e.g. bridge_gs_window)
    echo "lap: $dir ($mb MB) -> ~/sandbox/data/caps/$name"
    tar cf - -C "$(dirname "$dir")" --transform "s|^$base|$name|" "$base" | ssh "$HOST" "mkdir -p ~/sandbox/locks ~/sandbox/data/caps.in && \
        cd ~/sandbox && rm -rf data/caps.in/$name && tar xf - -C data/caps.in && \
        flock locks/data.lock sh -c 'rm -rf data/caps/$name && mv data/caps.in/$name data/caps/$name'"
    ;;
run)
    [ $# -gt 0 ] || { echo "usage: lap.sh run <cmd...>" >&2; exit 2; }
    LANE=$(lane_of "")
    # One argument: a shell line (pipes, $CAPS, globs expand on the laptop). Several: argv, each quoted.
    if [ $# -eq 1 ]; then line=$1; else line=$(printf '%q ' "$@"); fi
    remote "[ -d \"\$WT\" ] || { echo \"lap: no worktree for lane \$LANE (sync-src first)\" >&2; exit 2; }; \
        exec 9>locks/\$LANE.lock; flock -s 9; cd \"\$WT\" && $line"
    ;;
get)
    src=${1:?usage: lap.sh get <remote path under ~/sandbox> [local dir]}
    scp -rq "$HOST:sandbox/$src" "${2:-.}"
    ;;
status)
    LANE=$(lane_of "")
    remote "$(cat <<'EOS'
for w in wt/*/; do l=$(basename "$w")
    printf '%-16s %s  victory %s\n' "$l" "$(git -C "$w" log --oneline -1 | cut -c1-70)" \
        "$(date -r tgt/$l/release/victory +%m-%d_%H:%M 2>/dev/null || echo -)"
done
for b in baseline-*; do echo "$b: $(cat $b/ref.txt 2>/dev/null)   golden: $(grep -v '^#' data/golden-${b#baseline-}.txt 2>/dev/null | xargs)"; done
du -sh data/caps/* tgt 2>/dev/null; uptime
EOS
)"
    ;;
*)
    sed -n '2,20p' "$0"; exit 2 ;;
esac
