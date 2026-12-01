# lane mem (11-29 evening): texture-loader cap (M-tex). Older notes: lanes/archive/mem.md.
## Upstream read (trustno1-coder/VIctory-NVIDIA), vs our texture queue (draw.rs heap_textures, resource.rs room/let_go_idle)
- #2022 (closed, 2bc928d3): their sweep had a PC-memory rule that, while RAM was tight, stopped the card's rule; puts the
  card's rule first over the queue's line. Ours has no PC rule: let_go_idle already sweeps by the card (vram_keep). N/A.
- #2038 (open, a0bcf10d): pool.rs TEXTURES keeps 0 spare 64 MB heaps (not 2) at/over budget or critical commit. Ours
  keeps 2 (128 MB max). Small; does not touch the refill.
- #2015 (open, 8c923316): reclaims idle 64 KiB "ahead" buffers (up to 512 MB). We have no ahead.rs. N/A.
- None caps the loader. Ours: per frame 256 MB (15 GB card), x3 and 750 ms a pass when >=1024 slots due (catch-up),
  which fires on every in-world burst. prt5us1 worst window: 600 MB textures/f, heap pass textures 112.8 ms/f.
## Change: local/cg-texcap 3905cadf (= play-rt6 345f0625 + cg-live 26aee31e + own commit)
- VICTORY_TEXTURE_SMOOTH_MB=<MB> (off; LIVE switch): when the card is within VICTORY_TEXTURE_SMOOTH_NEAR (10) % of the
  budget under the queue's line or over it, the pass takes <= MB a frame, <= VICTORY_TEXTURE_SMOOTH_MS (16) a pass, no
  catch-up. Away from the line (world load) and for bakes: unchanged. Log (5 s): "textures picked by index near the
  queue's line (VICTORY_TEXTURE_SMOOTH_MB), since the start: N passes ..., M stopped at its bytes or time, X MB".
- Unit tests PASS on PC (near_the_line, smoothing_caps_the_pass_and_drops_catch_up, live start rules).
- Gates 3905cadf: T1 PASS (laptop, 0 lost; windows play+diag PASS), T4 PASS (prod+ship, 227 s).
## Lead ask 19:50: Series PRT LOD (mip feedback) counters, do we see them? (read only, nothing built)
- View decode: create_srv/create_placed_srv take the D3D12 SRV words 0..9 (srv_desc); placed views carry 16 words, 10-11 =
  address, 12-15 carried in the shape key but never decoded or logged. Unknown whether the title sets anything there; a
  one-line census of nonzero words 12-15 per shape would settle it (not done).
- Verdict: no sign the title streams by PRT LOD counters; its streaming shows as page maps/unmaps under views
  (5.6 M ranges in prt5us1), i.e. CPU-side residency, which our queue follows.
## In-run A/B txlive x2 (user save copy, launcher env FG off, SMOOTH_MB 0/64 every 120 f from f1900, world+300)
- world+60..94 s is a 33.3 ms/f capped stretch on both sides (no signal). Last segment (B, f5561-end) is 1200-1744 frames
  and inflates side B's count: read segments 12-30 (world+98..240) as 9 adjacent A->B pairs a run.
- Segment medians (12-30): run1 A 65.4 B 53.8; run2 A 46.6 B 49.2 ms/f. Paired B-A over 18 pairs: median -4.8 ms,
  11/18 B better; the big ones are the burst segments (A 100-145 ms/f -> B 58-66, world+110..170). Judge p90 B-A -40.5/-24.9.
- Confound: smoothing defers uploads; in alternation the deferred backlog drains in the next A segment (catch-up), so
  in-run A/B overstates. Full runs decide. Smoothing hit its cap in 868/5940 and 875/7141 passes. Black 8.96 % both sides
  (same frames), show-after 1.2 frames, longest 3 (prt6us 1.1, 3).
## Full runs (user save copy, launcher env FG off, world+150), txoff = SMOOTH unset, txon = SMOOTH_MB=64, same build 3905cadf
- judge ms/f: off 59.3/53.6 (w90 91.2/71.6, worst 107/78); on 61.3/58.0 (w90 137.7/77.7, worst 203/148).
  The on worst windows are card-led (gpu 103-215 ms, card 91-97 % busy: RT spikes, Cause 2), not textures.
- Windows after world+30 s, texture-led (heap>=15 ms or tex>=100 MB/f): off 5+6 at 85.8/65.0 ms/f (heap 26.2/16.6);
  on 3+5 at 64.8/78.4 (heap 13.3/14.2). Worst-5 heap pass 24.2/14.2 -> 11.0/13.4 ms, tex MB/f 131/117 -> 108/88.
- Card MB median 12596/12623 vs 12625/12646: unchanged (a rate cap is not a level cap; the level is room_percent).
  Churn: made again 1451/1390 -> 1140/939 MB, let go 13.3/13.6 -> 12.3/11.3 GB. Due backlog mean 594/414 -> 1388/1293.
- Pop-in: black_frames 0, null_views 0 all four; tex_wait 8898/6800 vs 8408/6789; show-after 1.14/1.19 vs 1.04/1.12
  frames, longest 3 both. No new black or late textures by these counters (no picture review of pop-in done).
## VERDICT 20:50: keep VICTORY_TEXTURE_SMOOTH_MB OFF; not for the play build.
- It cuts the heap pass in bursts ~40 % and churn ~25 %, with no pop-in cost seen, but frame time does not move in full
  runs (n=2 a side, FG off; these runs had no >=120 ms texture windows: the 21/25 finding came from FG-on prt4/prt5).
  In-run gain (-4.8 ms paired median) is carryover. Card memory is untouched.
- Next if pursued: (a) A/B with FG on, as prt5us1 where the bursts were 300 ms; (b) for the memory level, the existing
  VICTORY_TEXTURE_ROOM_PERCENT (90) lower (e.g. 85) is the level cap; (c) #2038's 0 spares is <=128 MB, low value.
