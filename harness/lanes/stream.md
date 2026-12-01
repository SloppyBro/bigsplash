# lane stream (11-29 evening): quick-cut streaming (user save, video 17:42-18:12)
Symptom: SCORECARD "Quick cuts". Sheets ext/shots/sheets/cuts_1..3.jpg; console stills ext/shots/refvid/save1129/h_*.png.

## Diagnosis from existing logs (rtcu1, rtcu2, prt6us1, prt6us2; no new run)
- Timing: the montage runs on the wall clock (Chapter I to the splash takes 22.2 s in rtcu1 and 22.0 s in rtcu2, at 312 and
  128 frames), so at about 14 fps a cut gets the same streaming time as on the console, in half the frames.
- Our texture side keeps up: show-after 1.12 frames, the longest 3 (rtcu1 49:23-49:38). The queue holds 5-6k slots "waiting
  for their memory" (the title has not mapped their pages yet) and only 0.2-3.3k due; "passed over unmapped" +9139 in the
  5 s after the bridge cut.
- What the cut frames show is the title's own choice of geometry:
  - whale (f3656-72): a faceted low LOD with the neutral grey stand-in texture, in all 4 runs;
  - bridge-jumper shot (f3680-96): the bridge deck is missing in rtcu1 and prt6us1 (people stand on the water);
    in rtcu2 it is there;
  - alligator (f3624-48, "phone video" shot): missing or untextured in rtcu1 and prt6us1, present in rtcu2;
  - the blurred pillarbox sides of f3624-48 are intended (console 18:01-18:02 shows the same vertical phone video).
- White frames (rtcu1 f3736-3760, 4 identical captures; prt6us1 6, prt6us2 5, rtcu2 1), then Jason standing on the beach
  (f3768-84): the GAMEPLAY camera on the player while the next (boat) cutscene is not ready. It fades in from the
  montage's white flash. The console goes splash -> underwater -> boat at 18:08-18:09 with no such shot; ours inserts
  ~4.5 s (rtcu1: boat at 49:37.9, i.e. ~18:13.4 against the console's 18:09.0). So the white is not a tonemap/exposure
  reset and not a stale render target. It is the title waiting for its own loads.
- Disk reads 0.1-10 MB/s during the montage (res csv): the data is in the OS cache, so the disk is not the limit.
- Run-to-run: rtcu2 had a GPU-bound 643 ms/f window just before the montage (fewer frames, CPU free) and streamed best.
- Suspect on our side of the title's IO: the launcher env (cgbase_env.txt, inherited from CGBJ) sets VICTORY_MAP_THREADS=1.
  The title streams through one thread that maps a batch's pages and then submits it. Each mapping call waits for
  the address-space lock behind our guards' protection changes (xmem.rs notes: 0.2-4 ms a page in the world). The code
  default is 8 threads.

## Measurement: VICTORY_DSTORAGE_LOG A/B (stma = MAP_THREADS=1 launcher, stmb = 8), play-rt6 345f0625, user save, world+280
- Judge: stma1 54.3 ms/f (w90 105.8), stmb1 52.3 ms/f (w90 72.3). n=1 a side.
- IO is fast: request exec p50 0 ms, p99 4-7 ms; queue wait (start-submitted) p95 2-28 ms; 3,100-3,300 requests/s and
  270 MB/s over the montage (Chapter I -> splash), peaks 600 MB/s in a second. Disk idle (OS cache).
- Title mapping (stma, MAP_THREADS=1, montage): 4,142 single-page XMemMapPhysicalPages calls/s, 577 ms/s in them
  (193 ms/s waiting for our lock; unmap 345 ms/s, map 253 ms/s), plus GPU page-mapping copies 3,623/s, 599 ms/s.
  That is ~0.14 ms a page in each of the two mappings, against ~10-20 us for an uncontended view change.
- stmb (MAP_THREADS=8): 187 calls/s, the SAME 4,498 pages/s and 267 MB/s; syscall time summed over threads 3.2 s/s of
  unmap (contention, no gain). Picture: no better (whale grey, bridge deck missing, alligator missing, swimmer over
  deep blue with no seabed). Gap white -> boat cutscene: stma 6.2 s, stmb 3.9 s, rtcu1 4.5 s (console ~0.5 s).
  Verdict: MAP_THREADS is not the lever; the page rate is set by the title, not by our mapping width.
- Streaming rate is not per-frame capped: MB/frame 0.5-28 across the run; corr(fps, MB/s) = -0.6 (streaming bursts
  slow our frames, not the reverse).
- White gap is a continuous load (stma, 250 ms bins: 4-18 status batches, 0-133 MB per bin, two near-idle 0.5 s
  stretches). The title is loading the boat cutscene for ~6 s at 100-250 MB/s; the console does it in <0.5 s.
- The white flash starts at +172-173 s after the first log line in all four user-save runs (stable cue).
- Dropped draws (lead ask, VIctory-NVIDIA 11-29 heap-slot cap): none. rtcu1/rtcu2/prt6us1/stma1/stmb1 all log "dropped 0
  ... 0 indirect", 0 refused dynamic tables, no "no free dynamic descriptor slots", 0 views left null. #3299 (best-fit
  tile heap) is a VRAM saving; #3850 (lost dirty mark) would give stale content, not the low-LOD pattern.

## stmc (MAP_THREADS=1, n=2 for A with stma) and stmd (MAP_THREADS=1 + VICTORY_TIMELINE=165+171.5,60)
- stmc1 66.9 ms/f (w90 251): gap 7.4 s (white 9 captures); 233 MB/s, 4,223 pages/s, map 585 ms/s (lock 254).
- stmd1 53.8 ms/f: gap 6.6 s; Key Largo sign blank grey and the dog's truck untextured (f3297-3305) on top of the usual.
- Timeline (ext/stream_logs/stmd_tl.165.* = montage cuts whale/bridge, .172.* = white gap; 60 frames each, 64-69 ms/f):
  - title thread 27028 (calls DirectStorage Submit and CopyPageMappings; wakes title-main, the title's workers and our
    dstorage workers): runs 46-47 ms of each frame (67-72 %), of which 10-15 ms is in our CopyPageMappings (longest call
    106-112 ms); 11-12 ms in wrapped waits.
  - title pager 40396 (XMemMapPhysicalPages): montage window 37.0 ms/frame in XMemMapPhysicalPages + 11.9 ms in
    CopyPageMappings = 76 % of wall time, but it RAN only 7.4 ms/frame and waited 2.1 ms on our locks inside: ~30 ms a
    frame blocked in the kernel (address-space lock in unmap/map views). Gap window: 14.8 + 4.3 ms/frame (28 %).
  - all threads: XMemMapPhysicalPages 64.5 ms/frame in 200 calls (longest 39.9 ms) in the montage, 27.2 in the gap.
    GetWriteWatch 34-39 calls/frame, 4.4-4.8 ms (longest 1.5 ms), our other address-space holder.
  - our dstorage workers: 2-3 ms/frame each, idle the rest (WaitOnAddress woken by 27028's Submit). File reads are not it.

## VERDICT (11-29 late)
- Cause class: TITLE streams late because OUR page-mapping HLE is slow under contention, not our texture queue (show-after
  1.1 f, longest 3), not file reads (exec p99 <=7 ms, workers idle), not dropped draws (0). The white frames + Jason shot
  are the title's gameplay camera while the next cutscene loads (gap 3.9-7.4 s in 5 runs, console ~0.5 s).
- MAP_THREADS=8 is not the lever (stmb1: same pages/s and MB/s, 3.2 s/s summed unmap = kernel-lock contention,
  picture no better). No code change made; no branch.
- Per-run counts (captured frames, 1 in 8, Chapter I -> boat cutscene; console: 0 of each):
  run      ms/f  whale-grey bridge-missing swimmer-no-seabed alligator white gap
  rtcu1    43.6  3          3              3                 missing   4     4.5 s
  rtcu2    52.2  1          0              0                 present   1     (run ended in the gap)
  stma1    54.3  2          1              0                 present   5     6.2 s
  stmc1    66.9  5          3              5                 present   9     7.4 s
  stmd1    53.8  5          2              3                 present   3     6.6 s  (+ blank sign, untextured truck)
  stmb1    52.3  4          2              2                 missing   2     3.9 s  (MAP_THREADS=8)
## Open items (for a fresh lane)
1. Make the title's mapping cheap: XMemMapPhysicalPagesScatter at MAP_THREADS=1 is one call per 64 KiB page, each an
   unmap + map of a view under the process address-space lock (0.14 ms a page). Candidates: map runs of pages per view
   (one group per call, ONE thread, not 8), skip the unmap when the page is already the view's own, batch CopyPageMappings
   ranges into one locked group (map_aliases groups only when side_by_side > 1).
2. Find who holds the address-space lock: GetWriteWatch 34-39 calls/frame up to 1.5 ms each, the guards' protection
   changes, the driver. A timeline with the kernel calls of every thread over the montage (165 s) would show it.
3. CopyPageMappings runs on the title's hub thread (10-15 ms/frame, single calls up to 106 ms): look at moving its
   mapping off that thread while keeping queue order.
4. Measure fix by the gap (white start -> first underwater/boat frame; white starts at +172-173 s after the first log
   line) and the table above; ext/stream_logs/*.tsv + scratch slog.py/msum.py style summaries (VICTORY_DSTORAGE_LOG).
- stme (2nd MAP_THREADS=8 run) cancelled by the lead: stmb1 stands as the B side (n=1).

## How to reproduce (all on local/play-rt6 345f0625, diag, user save copy ref/save_user_1128, launcher env FG off)
- Queue: `VG6_SAVE=$H/ref/save_user_1128 VG6_PRIO=2 bash vg6_try.sh local/play-rt6 <label> 1 <launcher switches as in
  the rtcu job: VICTORY_RELAY=2 GAMELOCK_PRIO=0 VICTORY_DLSS=quality VICTORY_FRAMEGEN=0 VICTORY_BVH_BUILDER=1
  VICTORY_TITLE_WATCHDOG=0 VICTORY_D3D12_BACKGROUND=0 VICTORY_STREAMLINE_DIR=... VICTORY_ARENAS_MB=2048
  VICTORY_PLACED_ORDER=1 VICTORY_PLACED_FILLS=1 VICTORY_TEX_BY_ADDRESS=1 VG6_STOP_AT=world+280>` plus:
  - streaming log: `VICTORY_DSTORAGE_LOG=%USERPROFILE%/gta/ext/stream_logs/<label>1.tsv` (one file per run: N=1 jobs);
    lines R (request: enqueued/submitted/started/done ms), S (status written), P (title saw it), M (each second: title
    mapping calls, pages, ms, longest, ms waiting for our `physical()` lock, GPU page-mapping copies, unmap/split/map/commit ms).
  - timeline: `VICTORY_TIMELINE=165+171.5,60,%USERPROFILE%/gta/ext/stream_logs/<label>_tl.json` (seconds after process
    start; 165 = whale/bridge cuts, 171.5 = white gap; max 60 frames). Writes <file>.<s>.json (Chrome trace) and .txt;
    read the .txt sections "threads, per frame" and "spans and kernel calls" and "waits of 50 us".
  - MAP_THREADS is set to 1 by ref/cgbase_env.txt; a later VICTORY_MAP_THREADS=8 argument wins.
- Thread ids are per run: in stmd1, title hub = 27028 (the thread that wakes the dstorage workers: "ended by" in the
  waits section; spans "the title's DirectStorage Submit" + "the title's CopyPageMappings"), pager = 40396 (largest
  "the title's XMemMapPhysicalPages" span). Find them the same way in a new run.
- Scripts (harness/): `stream_slog.py <tsv> <run log> <f0> <f1> [bin s]` per-second table (requests, MB, latencies,
  mapping); `stream_msum.py <tsv> <log> <f0> <f1>` window totals; `stream_fine.py <tsv> <log> <f0> <f1> <bin ms>`
  request bursts; `stream_sheet.py <shots dir> <f0> <f1> <out.jpg>` contact sheet (every 8th frame).
- Cue frames: white = first capture with mean luminance > 200 after world+120 s (+172-173 s after the first log line);
  gap end = first underwater/boat frame; montage start = "CHAPTER I" (~20 s before the white).
