#!/bin/bash
# pp_pick.sh <hash>... : cherry-pick peppa commits into the current worktree with provenance and the session trailers.
# Run inside ext/vg6-pp (branch local/cg-pp). Stops at the first conflict (left for a hand resolution).
set -u
for h in "$@"; do
  full=$(git rev-parse "$h") || exit 1
  if ! git cherry-pick --no-commit "$full" >/dev/null 2>&1; then
    echo "CONFLICT $h"; git status --short | grep -E '^(UU|AA|DU|UD|AU|UA) ' ; exit 3
  fi
  msg=$(git log -1 --format=%B "$full")
  printf '%s\n\nFrom Peppacodes/playablegames-peppa %s (port lane, CGBASE_PLAN U24).\n\nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>\nClaude-Session: https://claude.ai/code/session_01QnwKkQ8bxXmR4Emx91J1aa\n' "$msg" "${full:0:9}" > .git_pp_msg 2>/dev/null || printf '%s\n' "$msg" > .git_pp_msg
  git commit -q -F .git_pp_msg && rm -f .git_pp_msg && echo "ok $h -> $(git rev-parse --short HEAD)"
done
