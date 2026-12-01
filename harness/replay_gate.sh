#!/bin/bash
# replay_gate.sh: T3 of the offline ladder (TECH_PLAN 5.3), the golden-frame replay gate (laptop lane, runner).
# Per candidate commit, on the PC card with no game running: replay every golden frame with this commit's shaders
# (D3D12 debug layer on), then the verdict (replay_gate_verdict.py): new refusals, per-pass picture diff against the
# baseline commit under the frame's A/A noise mask (look's rec_diff.json), contracts on both sides (look's rule: only
# a NEW fail blocks; selftest first), C10 (--check-written, --upcopies), new debug-layer errors, the pass ledger
# (dataflow's rec_ledger.py when present), frame time against the A/A spread, and the capture's notes.
# Verdict PASS / CHANGED (expected diff: sign it off with the pass names) / FAIL -> harness/.gate/<sha>.t3.
#
#   bash harness/replay_gate.sh queue <ref> [--save|--control]   queue it (purposes line + runq, p2: card, no game)
#   bash harness/replay_gate.sh run <ref> [--save|--control]     what the queued job runs
#     --save     advance the baseline to <ref>: ONLY if <ref> passes against the current baseline first (CHANGED needs
#                RG_SIGNOFF="<why>"), or no baseline exists yet. Then RG_AA (3) A/A runs -> aa/mask.json, aa/aa_ms.txt;
#                baseline.txt = "<sha> <previous baseline sha|first>"; baseline_chain.txt keeps the chain.
#     --more-aa  RG_AA_MORE (2) more A/A runs of a frame's baseline commit (ref = that commit): mask and spread anew
#     --control  the T3 control: the baseline commit with --skip-shader <control.txt>; it must not PASS and must name
#                that pipeline, else .gate/control.t3 says BLIND
# Frames: ext/rec/<frame>/ (RG_GOLD, RG_FRAMES) holding capture-1/ (CGBJ recorder), golden.txt (its
# recording commit: the candidate equal to it must retranslate to the recording's own DXIL, "M differ" = 0),
# replay_args.txt (optional flags for every replay of the frame), cuts_min.txt (preferred; at most 5 stage ends from port's golden_cuts.py) or cuts.txt (one line,
# L:C,...; "end" is added), control.txt (a lighting pipeline name), optional retranslate_args.txt. Per frame it writes
# runs/<sha9>[.control|.aaN]/, shaders/<sha9>/, aa/, baseline.txt, baseline_chain.txt. Cost: rec2shot replays once per
# load of the capture (rec2shot --cuts with a 38cace1+ tool); the lead's rule is still at most 5 cuts a frame.
set -u
H=$HOME/gta/harness; GTA=$HOME/gta; REPO=$GTA/ext/victory-gta6
# The gs_* goldens (port) are in ext/rec; the 01e44d3 set in ext/records/golden is superseded.
GOLD=${RG_GOLD:-$GTA/ext/rec}; WT=$GTA/ext/vg6-rgate
# --retranslate collects the title's containers through the config's paths (port).
export VICTORY_CONFIG=${VICTORY_CONFIG:-%USERPROFILE%/gta/ext/victory_vg6.toml}
cmd=${1:?usage: replay_gate.sh queue|run <ref> [--save|--control]}; ref=${2:?ref}; mode=${3:-}
SHA=$(git -C "$REPO" rev-parse --verify "$ref^{commit}") || { echo "replay_gate: no commit $ref"; exit 2; }
S9=${SHA:0:9}
cutfile() { # the frame's cuts: cuts_min.txt (at most 5 stage ends, port) else cuts.txt
    if [ -s "$GOLD/$1/cuts_min.txt" ]; then echo "$GOLD/$1/cuts_min.txt"; else echo "$GOLD/$1/cuts.txt"; fi
}
frames() {
    local f
    for f in ${RG_FRAMES:-$(ls "$GOLD")}; do
        [ -d "$GOLD/$f/capture-1" ] && [ -s "$(cutfile "$f")" ] || continue
        # A frame without a baseline yet (just recorded; the watcher queues its first save) is left out of
        # verdicts, named in the run's log; --save and --more-aa take it.
        if [ -s "$GOLD/$f/baseline.txt" ] || [ "${mode:-}" = --save ] || [ "${mode:-}" = --more-aa ]; then
            echo "$f"
        else
            echo "replay_gate: $f has no baseline yet: left out" >&2
        fi
    done
}

if [ "$cmd" = queue ]; then
    label="rgate-$S9${mode:+${mode#--}}"
    grep -q "^rgate-" "$H/purposes.txt" || printf 'rgate-<sha>[save|control]\tT3 replay gate: golden-frame replays of one commit on the card (replay_gate.sh), no game\n' >> "$H/purposes.txt"
    bash "$H/runq.sh" add -p "${RG_PRIO:-2}" "$label" env RG_GOLD="$GOLD" RG_FRAMES="${RG_FRAMES:-}" RG_AA="${RG_AA:-3}" RG_AA_MORE="${RG_AA_MORE:-2}" \
        RG_SIGNOFF="${RG_SIGNOFF:-}" RG_HOLD="${RG_HOLD:-}" bash "$H/replay_gate.sh" run "$ref" $mode
    echo "replay_gate: queued $label ($ref $S9${mode:+ $mode}): frames $(frames | xargs)"
    exit 0
fi
[ "$cmd" = run ] || { echo "replay_gate: queue or run"; exit 2; }
FR=$(frames | xargs)
[ -n "$FR" ] || { echo "replay_gate: no golden frame ready in $GOLD (capture-1 + cuts.txt)"; exit 2; }

# 1. Two diag builds, each in the gate worktree and kept per commit: the CANDIDATE (its --retranslate makes the
# shaders that are judged) and the replay TOOL (RG_TOOL, default local/cgbase: the fixed replay that runs, dumps and
# times them). Both need cgbase b7e8c8e (--retranslate as a run on this machine, checked against the recording);
# the tool also 38cace1 (--cuts: all cuts in one pass).
build_exe() { # build_exe <sha> -> prints the exe path
    local sha=$1 exe=$GTA/ext/records/gate_exe/${1:0:9}/victory.exe
    if [ ! -x "$exe" ]; then
        [ -d "$WT" ] || git -C "$REPO" worktree add -q --detach "$WT" "$sha" >&2 || return 3
        git -C "$WT" checkout -q -f --detach "$sha" >&2 && git -C "$WT" clean -qfd >&2 || return 3
        [ "$(git -C "$WT" rev-parse HEAD)" = "$sha" ] || { echo "replay_gate: worktree is not $sha" >&2; return 3; }
        BUILDLOCK_PRIO=2 bash "$H/buildlock.sh" bash -c "cd '$WT' && cargo build --profile diag -p victory --features diagnostics -q" >&2             || { echo "replay_gate: build of ${sha:0:9} failed" >&2; return 4; }
        mkdir -p "$(dirname "$exe")" && cp "$WT/target/diag/victory.exe" "$exe" || return 3
    fi
    echo "$exe"
}
for need in b7e8c8e; do
    git -C "$REPO" merge-base --is-ancestor "$need" "$SHA" || { echo "replay_gate: $ref lacks $need (--retranslate as a run does): rebase it on cgbase"; exit 2; }
done
TSHA=$(git -C "$REPO" rev-parse --verify "${RG_TOOL:-local/cgbase}^{commit}") || exit 2
for need in b7e8c8e 38cace1 b072b15; do   # b072b15: resources made resident (the device hang, 0x887A0006)
    git -C "$REPO" merge-base --is-ancestor "$need" "$TSHA" || { echo "replay_gate: replay tool ${TSHA:0:9} lacks $need"; exit 2; }
done
EXE=$(build_exe "$SHA") || exit $?
TOOL=$(build_exe "$TSHA") || exit $?
echo "replay_gate: candidate ${S9} (retranslate), replay tool ${TSHA:0:9}"
DBGL=; [ "${RG_DEBUG_LAYER:-1}" = 1 ] && DBGL=--debug-layer

one_frame() { # one_frame <frame> <run dir> [extra replay args...]: retranslate, replays, C10
    local f=$1 R=$2; shift 2
    local CAP=$GOLD/$f/capture-1 SH=$GOLD/$f/shaders/$S9 t=$(date +%s) cuts
    rm -rf "$R"; mkdir -p "$R"
    [ -d "$SH" ] || "$EXE" replay "$CAP" --retranslate "$SH" $(cat "$GOLD/$f/retranslate_args.txt" 2>/dev/null) > "$R/retranslate.txt" 2>&1
    [ -f "$R/retranslate.txt" ] || cp "$GOLD/$f/runs/$S9.retranslate.txt" "$R/retranslate.txt" 2>/dev/null
    cp "$R/retranslate.txt" "$GOLD/$f/runs/$S9.retranslate.txt" 2>/dev/null
    local ra=(--replay-arg=--shaders "--replay-arg=$SH")
    local fa; fa=$(cat "$GOLD/$f/replay_args.txt" 2>/dev/null)   # the frame's own replay flags (e.g. --buffers sysmem)
    for x in $DBGL $fa "$@"; do ra+=("--replay-arg=$x"); done
    cuts=$(head -1 "$(cutfile "$f")"); case ",$cuts," in *,end,*) ;; *) cuts="$cuts,end" ;; esac
    echo "$cuts" > "$R/cuts_used.txt"; echo "${TSHA:0:9}" > "$R/tool.txt"
    # The recording check: with the recording commit's victory-shader tree AND the same settings code in victory-gpu
    # (host.rs wave_settings, descriptor/host.rs view_settings and heap sizes), "M differ" must be 0 ("yes": FAIL
    # otherwise); with the same translator but changed settings code, M>0 may be legitimate ("settings": CHANGED).
    local rec; rec=$(awk '$1 == "commit" {print $2}' "$GOLD/$f/golden.txt" 2>/dev/null)
    if [ -z "$rec" ] || ! git -C "$REPO" diff --quiet "$rec" "$SHA" -- crates/victory-shader 2>/dev/null; then
        echo "no ${rec:-unknown}" > "$R/translator_as_recording.txt"
    elif git -C "$REPO" diff --quiet "$rec" "$SHA" -- crates/victory-gpu/src/host.rs crates/victory-gpu/src/descriptor/host.rs; then
        echo "yes $rec" > "$R/translator_as_recording.txt"
    else
        echo "settings $rec" > "$R/translator_as_recording.txt"
    fi
    python "$H/rec2shot.py" "$CAP" "$R" --cuts "$cuts" --exe "$TOOL" --loops 5 "${ra[@]}" > "$R/rec2shot.log" 2>&1
    "$TOOL" replay "$CAP" --shaders "$SH" $DBGL $fa "$@" --check-written > "$R/check_written.txt" 2>&1
    "$TOOL" replay "$CAP" --shaders "$SH" $DBGL $fa "$@" --upcopies > "$R/upcopies.txt" 2>&1
    echo "$f $(basename "$R"): $(( $(date +%s) - t )) s" >> "$GOLD/$f/runs/times.txt"
}
base_timing() { # base_timing <frame> <out dir> [replay tool]: one timing replay of the frame's BASELINE shaders
    # (lab 11-28, lead): the verdict judges the candidate's frame time against this replay, made with the same tool
    # right after the candidate's, not only against the baseline's A/A of an earlier hour (card/driver state, a
    # rebuilt tool: gs2_intro was +1.7% for two unrelated commits against a stale A/A). RG_BASE_NOW=0: none.
    local f=$1 R=$2 tool=${3:-$TOOL} B9 SH fa
    B9=$(cut -c1-9 "$GOLD/$f/baseline.txt" 2>/dev/null); SH=$GOLD/$f/shaders/$B9
    [ -n "$B9" ] && [ "$B9" != "$S9" ] && [ -d "$SH" ] || return 0
    rm -rf "$R"; mkdir -p "$R"; echo "$B9" > "$R/baseline.txt"; basename "$(dirname "$tool")" > "$R/tool.txt"
    fa=$(cat "$GOLD/$f/replay_args.txt" 2>/dev/null)
    VICTORY_REPLAY_STAMPS="$(cygpath -m "$R")/timing.tsv" "$tool" replay "$GOLD/$f/capture-1" --shaders "$SH" $DBGL $fa \
        --timing detailed --loops 5 > "$R/timing.txt" 2>&1
}
same_translations() { # same_translations <frame>: retranslate the frame's programs with the candidate (kept as
    # shaders/<sha9>, as one_frame would make them) and say whether every DXIL is byte-identical to the baseline's
    # (lab 11-28, lead). Then the replays would replay the baseline's input with the same tool: the frame is marked
    # SAME and not replayed (T3 sees only the candidate's translations; the replay tool is local/cgbase).
    local f=$1 B9 SH SHB
    B9=$(cut -c1-9 "$GOLD/$f/baseline.txt" 2>/dev/null); SH=$GOLD/$f/shaders/$S9; SHB=$GOLD/$f/shaders/$B9
    [ -n "$B9" ] && [ "$B9" != "$S9" ] && [ -d "$SHB" ] || return 1
    [ -d "$SH" ] || "$EXE" replay "$GOLD/$f/capture-1" --retranslate "$SH" $(cat "$GOLD/$f/retranslate_args.txt" 2>/dev/null) \
        > "$GOLD/$f/runs/$S9.retranslate.txt" 2>&1
    [ -d "$SH" ] && [ -n "$(ls "$SH")" ] && diff -rq "$SH" "$SHB" > /dev/null 2>&1
}
phase_runs() { # the candidate (or control) run of every frame, on the card
    local f B
    for f in $FR; do
        # A frame whose translations are all the baseline's: not replayed (RG_SKIP_SAME=0: replayed anyway).
        if [ -z "$mode" ] && [ "${RG_SKIP_SAME:-1}" = 1 ] && same_translations "$f"; then
            local R=$GOLD/$f/runs/$S9
            rm -rf "$R"; mkdir -p "$R"; cp "$GOLD/$f/runs/$S9.retranslate.txt" "$R/retranslate.txt" 2>/dev/null
            echo "$(cut -c1-9 "$GOLD/$f/baseline.txt") $(ls "$GOLD/$f/shaders/$S9" | wc -l)" > "$R/same_translations.txt"
            echo "replay_gate: $f: every translation is the baseline's: not replayed"
            continue
        fi
        if [ "$mode" = --control ]; then
            B=$(cut -d' ' -f1 "$GOLD/$f/baseline.txt" 2>/dev/null) || { echo "replay_gate: $f has no baseline"; continue; }
            one_frame "$f" "$GOLD/$f/runs/$S9.control" --skip-shader "$(head -1 "$GOLD/$f/control.txt")"
        else
            one_frame "$f" "$GOLD/$f/runs/$S9"
            [ "${RG_BASE_NOW:-1}" = 1 ] && base_timing "$f" "$GOLD/$f/runs/$S9.basenow"
        fi
    done
}
phase_more() { # --more-aa: RG_AA_MORE (2) more A/A runs of the frame's baseline commit, then mask and spread again
    local f i n aa
    for f in $FR; do
        [ "$(cut -d' ' -f1 "$GOLD/$f/baseline.txt" 2>/dev/null)" = "$SHA" ] || { echo "replay_gate: $f's baseline is not $S9"; continue; }
        n=$(ls -d "$GOLD/$f/runs/$S9".aa* 2>/dev/null | wc -l)
        for i in $(seq $((n + 2)) $((n + 1 + ${RG_AA_MORE:-2}))); do one_frame "$f" "$GOLD/$f/runs/$S9.aa$i"; done
        aa=($(ls -d "$GOLD/$f/runs/$S9".aa*))
        python "$H/rec_diff.py" "$GOLD/$f/runs/$S9" "${aa[0]}" --aa "${aa[@]}" \
            --mask-out "$GOLD/$f/aa/mask.json" --out "$GOLD/$f/aa/diff" > "$GOLD/$f/aa/aa_diff.txt" 2>&1
        python "$H/replay_gate_verdict.py" aa "$GOLD/$f/runs/$S9" "${aa[@]}" > "$GOLD/$f/aa/aa_ms.txt"
        echo "$(date +%FT%T) $S9: ${RG_AA_MORE:-2} more A/A runs (now $(( ${#aa[@]} + 1 )))" >> "$GOLD/$f/baseline_chain.txt"
    done
}
phase_aa() { # --save: the A/A runs and the new baseline of every frame, on the card
    local f i aa
    for f in $FR; do
        aa=()
        for i in $(seq 2 "${RG_AA:-3}"); do one_frame "$f" "$GOLD/$f/runs/$S9.aa$i"; aa+=("$GOLD/$f/runs/$S9.aa$i"); done
        mkdir -p "$GOLD/$f/aa"
        python "$H/rec_diff.py" "$GOLD/$f/runs/$S9" "${aa[0]:-$GOLD/$f/runs/$S9}" --aa "${aa[@]}" \
            --mask-out "$GOLD/$f/aa/mask.json" --out "$GOLD/$f/aa/diff" > "$GOLD/$f/aa/aa_diff.txt" 2>&1
        python "$H/replay_gate_verdict.py" aa "$GOLD/$f/runs/$S9" "${aa[@]}" > "$GOLD/$f/aa/aa_ms.txt"
        prev=$(cut -d' ' -f1 "$GOLD/$f/baseline.txt" 2>/dev/null); prev=${prev:-first}
        # RG_HOLD=1 (a frame whose acceptance is held, e.g. a recording warning to explain): the runs and A/A are
        # made, but the baseline goes to baseline.held.txt, which verdicts ignore; accept with
        # `mv baseline.held.txt baseline.txt`.
        if [ -n "${RG_HOLD:-}" ]; then echo "$SHA $prev" > "$GOLD/$f/baseline.held.txt"; else echo "$SHA $prev" > "$GOLD/$f/baseline.txt"; fi
        echo "$(date +%FT%T) $SHA ($ref) gated against ${prev:0:9}: ${VERDICT:-first baseline}" >> "$GOLD/$f/baseline_chain.txt"
    done
}
export -f one_frame base_timing same_translations phase_runs phase_aa phase_more cutfile
export H GOLD S9 SHA EXE TOOL TSHA FR mode ref RG_AA DBGL REPO RG_HOLD
began=$(date +%s)
if [ "$mode" = --more-aa ]; then
    export RG_AA_MORE
    GAMELOCK_EXCLUSIVE=1 bash "$H/gamelock.sh" --heavy bash -c phase_more
    for f in $FR; do echo "$f: $(cat "$GOLD/$f/aa/aa_ms.txt")"; done
    exit 0
fi
GAMELOCK_EXCLUSIVE=1 bash "$H/gamelock.sh" --heavy bash -c phase_runs

# 2. Verdict against the current baseline (none yet: a first --save).
mk=$H/.gate/$SHA.t3; [ "$mode" = --control ] && mk=$H/.gate/control.t3
mkdir -p "$H/.gate"
has_base=0; for f in $FR; do [ -s "$GOLD/$f/baseline.txt" ] && has_base=1; done
rc=0
if [ $has_base = 1 ]; then
    run=$S9; [ "$mode" = --control ] && run=$S9.control
    python "$H/replay_gate_verdict.py" verdict "$GOLD" "$run" "$ref" "$SHA" "${mode:-plain}" $FR > "$mk.tmp"
    rc=$?
    echo "  took $(( $(date +%s) - began )) s" >> "$mk.tmp"
    mv "$mk.tmp" "$mk"; cat "$mk"
fi

# 3. --save: advance the baseline only after a pass against the previous one (or for the very first baseline).
if [ "$mode" = --save ]; then
    VERDICT=$( [ $has_base = 1 ] && head -1 "$mk" | cut -d' ' -f1 )
    # RG_ACCEPT_TIMING=1 with RG_SIGNOFF (lab 11-28): a FAIL on frame time alone (every failing frame
    # "FAIL (timing)") is taken as CHANGED, for a base whose cost was decided (PF default: +1.7%).
    if [ "$VERDICT" = FAIL ] && [ "${RG_ACCEPT_TIMING:-0}" = 1 ] && [ -n "${RG_SIGNOFF:-}" ] && ! grep -E '^[a-z0-9_]+: FAIL' "$mk" | grep -qvE ': FAIL \(timing\)$'; then
        echo "replay_gate: FAIL on timing only, accepted (RG_ACCEPT_TIMING=1): $RG_SIGNOFF"
        VERDICT=CHANGED
    fi
    if [ $has_base = 1 ] && [ "$VERDICT" != PASS ] && ! { [ "$VERDICT" = CHANGED ] && [ -n "${RG_SIGNOFF:-}" ]; }; then
        echo "replay_gate: baseline NOT advanced to $S9: its verdict is $VERDICT (CHANGED needs RG_SIGNOFF=\"<why>\")"
        exit 1
    fi
    [ -n "${RG_SIGNOFF:-}" ] && VERDICT="$VERDICT (signed off: $RG_SIGNOFF)"
    export VERDICT
    GAMELOCK_EXCLUSIVE=1 bash "$H/gamelock.sh" --heavy bash -c phase_aa
    echo "replay_gate: baseline ${RG_HOLD:+saved HELD (baseline.held.txt) }advanced to $S9 for $FR ($(( $(date +%s) - began )) s)"
    echo BASELINE > "$H/.gate/$SHA.t3.state"; bash "$H/offline_check.sh" combine "$SHA" >/dev/null 2>&1
    exit 0
fi
# The combined offline verdict (offline_check.sh) learns about this tier.
if [ -z "$mode" ]; then
    if [ -s "$mk" ]; then rm -f "$H/.gate/$SHA.t3.state"; else echo ERROR > "$H/.gate/$SHA.t3.state"; fi
    bash "$H/offline_check.sh" combine "$SHA" >/dev/null 2>&1
fi
exit $rc
