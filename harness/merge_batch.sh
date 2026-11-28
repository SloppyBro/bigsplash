#!/bin/bash
# Merge branches into boot/integration in wt-boot as one batch; abort cleanly on any conflict (queue-safe).
#   usage: merge_batch.sh <branch>...
cd $HOME/gta/wt-boot || exit 1
for b in "$@"; do
  if ! git merge --no-ff -q "$b" -m "Merge $b ($(git rev-parse --short $b)) into boot/integration

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
Claude-Session: https://claude.ai/code/session_01QnwKkToMgGvvQgFJkxx1r6"; then
    git merge --abort; echo "MERGE CONFLICT on $b; aborted, integration stays $(git rev-parse --short HEAD)"; exit 1
  fi
done
echo "merged $* -> $(git rev-parse --short HEAD)"
