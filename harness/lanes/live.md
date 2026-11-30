# live lane (tooling, 11-29): in-run A/B (T-livetoggle)
Branch local/cg-live 26aee31e (off local/play-rt5 24d30c9b), worktree ext/vg6-live. T1 PASS, T4 PASS. Usage: TOOLS.md "In-run A/B".

- live.rs: VICTORY_LIVE_AT (frame list) + VICTORY_LIVE_FILE (re-read 1/s, edits only; live_set.sh writes it);
  applied at the title's present; one log line per change. Live: PLACED_ORDER, PLACED_FILLS. Ready to join:
  FAULTS_SAFE / FAULTS_ALL (cg-rtsafe*). Start-up only: LATE_WAIT/RELAY, CARD_STEPS, FAULT_NOTES_WAVE, ARENAS_MB,
  FRAMEGEN/DLSS, BVH_BUILDER, GPU_TIMING.
- vg6_judge.py: LIVE seg/side/B-A lines (+ refused/f from the card-steps line); vg6_try.sh: VG6_LIVE_AT.
- A/A offline (old rtpfill/rtppo logs, fake change lines): one A-B-A mean B-A +1.2..+6.6 ms/f, median +0.9..+2.6;
  alternating every 96 frames median +0.2..+0.5 -> read medians, alternate.
- Proof, menu save, PLAY_GTA6_RT env FG off (side A = FILLS 1, B = FILLS 0):
  - livefill1 (off f1900, on f2600, stop f3300): switch seen (refused/f 0.01 -> 0.30, prep +2.2 ms) but ms/f B-A -0.4
    (med -0.6), waits +0.6. First judge mixed in seg0 (world load, 9% black): fixed by LIVE_SEG0 (20 s), rejudged.
  - livealt1 (alternating every 120 frames f1900-f3580, stop f3700): B-A ms/f +1.7..+2.3, med +1.1..+1.8, waits
    +3.8..+4.1 (8.1 vs 4.0 ms; rtperf saw 5.3-10 vs 3.1-3.6), refused/f +0.6 (settle 16/32/60 frames).
  -> the ~2 ms effect shows with alternation; a single long B block can hide it (scene drift).
