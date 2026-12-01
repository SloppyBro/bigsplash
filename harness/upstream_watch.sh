#!/bin/bash
# Token-free upstream watcher: every 15 min git-fetch each upstream; append new commit subjects to UPSTREAM.md only
# when something is new (silent otherwise). Code is never executed; GPL repos are read for ideas only.
G=$HOME/gta; H=$G/harness; S=$H/.upstream; mkdir -p $S
REPOS="VIctory:$G/ext/VIctory:origin vg6:$G/ext/victory-gta6:origin darkworldhm:$G/ext/darkworldhm:origin dexnom:$G/ext/dexnom:origin trustno1:$G/ext/trustno1:origin peppa:$G/ext/Peppacodes_playablegames-peppa:origin kelvaroq:$G/ext/kelvaroq:origin foxhound:$G/ext/foxhound:origin dgcoolfox:$G/ext/DoubleGhosty_cool_fox:origin"
# Pruned 11-26 (user: prune the useless, watch the useful closely). Slow list: fetched once a day, commits only, into UPSTREAM_SLOW.md.
# Dropped: VICauseway, tudorek (0 entries ever), cgbj (repo deleted). Slow: xcl, ubiq/leonida (Vulkan arch), ztrx, vitoriabr (nothing ported from them).
SLOW="xcl:$G/ext/xcl:origin ubiq:$G/wt-boot:ubiq ztrx:$G/ext/ztrx:origin vitoriabr:$G/ext/vitoriabr:origin bebrik:$G/ext/Bebrik229_VIctory-NVIDIA-Hybrid:origin mandy:$G/ext/ProjectLeonida_mandy:origin vibr:$G/ext/edsuuu_VI-BR-PORT:origin vilocity:$G/ext/voidopcode_vilocity:origin anyxboxx:$G/ext/LooperSalty_AnyXboxX:origin vicetay:$G/ext/TaynanGT_Vice-Tay:origin cbl:$G/ext/cocainebunnylaboratories_cblvictoryvi:origin keel:$G/ext/Keel62155_VIctoryUnified:origin rdna:$G/ext/XaviFortes_VIctory-RDNA:origin vunited:$G/ext/Fayberr_Victory-United:origin mavis:$G/ext/mavis140_mavis-9070xt:origin klbf:$G/ext/PastiiJay_klbf-lab:origin fivestar:$G/ext/ThatRecompDev_five-star-recomp:origin scarlettport:$G/ext/ZigZagBoi1_ScarlettPort:origin memstack:$G/ext/skornuta_victory-memory-stack:origin vilauncher:$G/ext/dazacode_vilauncher:origin victyx:$G/ext/advantyx_VIctyx:origin"
while :; do
  for r in $REPOS; do
    IFS=: read -r name dir remote <<< "${r/C:/C}"; dir=${r#*:}; dir=${dir%:*}; remote=${r##*:}
    git -C "$dir" fetch -q "$remote" 2>/dev/null || continue
    ref=$(git -C "$dir" rev-parse -q --verify "$remote/main" >/dev/null && echo "$remote/main" || echo "$remote/master")
    tip=$(git -C "$dir" rev-parse "$ref" 2>/dev/null) || continue
    last=$(cat "$S/$name" 2>/dev/null)
    if [ -n "$last" ] && [ "$last" != "$tip" ]; then
      { echo "- $(date '+%m-%d %H:%M') $name: $(git -C "$dir" rev-list --count "$last..$tip") new"
        git -C "$dir" log --format='  - %h %s' "$last..$tip" | head -40; } >> $H/UPSTREAM.md
      # Closer watch (user, 11-26): every DexNom commit, and ray-tracing commits from any repo, go to RT_WATCH.md.
      rt=$(git -C "$dir" log --format='  - %h %ad %s' --date=format:'%m-%d %H:%M' "$last..$tip" | grep -iE 'ray|bvh|blas|tlas|dxr|accel|trac|resolve|probe|(^|[^a-z])rt([^a-z]|$)|raytime')
      if [ "$name" = dexnom ]; then rt=$(git -C "$dir" log --format='  - %h %ad %s' --date=format:'%m-%d %H:%M' "$last..$tip"); fi
      [ -n "$rt" ] && { echo "- $(date '+%m-%d %H:%M') $name:"; echo "$rt"; } >> $H/RT_WATCH.md
    fi
    echo "$tip" > "$S/$name"
  done
  # Open PRs updated since the last pass (read-only gh); new or updated ones are listed once per update.
  for repo in Marvisak/VIctory fxceless/victory-gta6 DexNom/Victory darkworldhm/victory-fork-darkworldhm trustno1-coder/VIctory-NVIDIA stellarr-studio/kelvaroq Peppacodes/playablegames-peppa readmet3xt-lab/foxhound; do
    since=$(cat "$S/pr_${repo//\//_}" 2>/dev/null || date -u -d '-1 hour' +%Y-%m-%dT%H:%M:%SZ)
    out=$(gh pr list --repo "$repo" --state all --limit 30 --search "updated:>$since" --json number,title,state 2>/dev/null           | python -I -c "import json,sys; [print(f'  - #{p[\"number\"]} [{p[\"state\"]}] {p[\"title\"][:110]}') for p in json.load(sys.stdin)]" 2>/dev/null)
    [ -n "$out" ] && { echo "- $(date '+%m-%d %H:%M') $repo PRs updated:"; echo "$out"; } >> $H/UPSTREAM.md
    [ -n "$out" ] && [ "$repo" = DexNom/Victory ] && { echo "- $(date '+%m-%d %H:%M') DexNom PRs updated:"; echo "$out"; } >> $H/RT_WATCH.md
    date -u +%Y-%m-%dT%H:%M:%SZ > "$S/pr_${repo//\//_}"
  done
  # Slow list: once a day, commits only.
  if [ "$(cat $S/slow_day 2>/dev/null)" != "$(date +%F)" ]; then
    for r in $SLOW; do
      name=${r%%:*}; dir=${r#*:}; dir=${dir%:*}; remote=${r##*:}
      git -C "$dir" fetch -q "$remote" 2>/dev/null || continue
      ref=$(git -C "$dir" rev-parse -q --verify "$remote/main" >/dev/null && echo "$remote/main" || echo "$remote/master")
      tip=$(git -C "$dir" rev-parse "$ref" 2>/dev/null) || continue; last=$(cat "$S/$name" 2>/dev/null)
      [ -n "$last" ] && [ "$last" != "$tip" ] && { echo "- $(date '+%m-%d') $name: $(git -C "$dir" rev-list --count "$last..$tip") new"; git -C "$dir" log --format='  - %h %s' "$last..$tip" | head -10; } >> $H/UPSTREAM_SLOW.md
      echo "$tip" > "$S/$name"
    done; date +%F > $S/slow_day
  fi
  sleep ${UPSTREAM_EVERY:-900}
done
