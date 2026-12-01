# Blockers and incidents, and how they were resolved

## Technical

| Date | Blocker | Resolution |
|---|---|---|
| 26 Nov | upstream CGBJ repo deleted | `ext/cgbj` kept as the only copy; our base |
| 28 Nov | a test filling the address space wedged every `tasklist` and stalled the queue | rule: no VA-filling tests |
| 29 Nov | overbright runs read as "fast" (37.8 ms/f) | they had no RT structures; never judge speed without the RT counters |
| 30 Nov | golden frames froze play-rt8's face defect into the references; replays are blind to the memory path | re-record cancelled; T3 kept for shader changes only |
| 30 Nov | laptop disk full (500 KB free): every offline gate failed | 144 stale sandbox build dirs removed (91 GB); prune rule at 95 % |
| 30 Nov | harness screenshots drained the GPU every 8th frame: +5 ms/f and a fake 40 ms hitch in every measurement | async read-back (play-rt12); older numbers flagged |
| 1 Dec | CPU sampler crashed runs (RtlVirtualUnwind read through a bad frame register) | own x64 unwinder that checks every read (`local/xunwind`) |
| 1 Dec | profiles unsymbolisable: the next build overwrote the pdb | symbols copied next to the run log (`sym` job) |
| 1 Dec | interpreter assumed IEEE float mode; produced a false "translation bug" verdict | mode read from the shader container |
| 1 Dec | translator changes need minutes of driver pipeline compiles; first judged run hit the time limit | warm-up run before a judged run |
| 1 Dec | replay tool couldn't supply the CBV-run user word; T3 meaningless for that change | `local/rgtool` supplies it |

## Process

| Date | Incident | Rule now |
|---|---|---|
| 26 Nov | PC slept 5 h with work queued | `harness/keepawake.ps1` always runs while work is queued |
| 27 Nov | Write overwrote `smoke.sh` | check a name is free before creating a file |
| 28 Nov | `grep -c` exit 1 on zero matches silently skipped a commit in an `&&` chain | don't chain on `grep -c` |
| 29 Nov | `runq_stop` killed the user's own game session | `.slots/PLAYING` guard: never kill a game we didn't start |
| 29 Nov | laptop lane named "cpu" deadlocked on `cpu.lock` | lane names never equal a lock name |
| 30 Nov | workers started in tmux panes never ran (PowerShell 5.1 rejects `&&`); GPU idle ~1 h | background agents only; check each worker is alive within 10 min |
| 30 Nov | workers re-ran things 4 times; GPU busy with weak evidence | judge by mechanism counters, 2 runs per side max |
| 30 Nov | lead called the GPU "lightly loaded" from the submit thread's wait time | the judge's `gpu` stage is a wait; use the profiler's card time |
| 30 Nov - 1 Dec | workers ran to 300-450k tokens; long interim chatter | hand over at ~150k; verdicts only |
| 1 Dec | four candidate runs without a written hypothesis (RT lane) | no run without a hypothesis the last run supported |
| 29-30 Nov | user input (Esc, a browser window) touched runs | runs flagged, not re-run; user is careful |
| 30 Nov | Defender real-time scanning, 215 GB of old screenshots | Defender off with the user's approval; cleanup of unreferenced frames |
