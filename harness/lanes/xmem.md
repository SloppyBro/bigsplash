# lane xmem (11-29 night): fast title page mapping (follows lanes/stream.md)
Branch local/xmem-fast (worktree ext/vg6-xmem) = play-rt6 345f0625 + cg-owned cf11eb9c (fewer write-watch queries).

## Where the per-page kernel calls are (step 1)
- XMemMapPhysicalPagesScatter at MAP_THREADS=1 (launcher): per page XMemMapPhysicalPages(addr,1) -> unmap() (UnmapViewOfFile2)
  + map() (MapViewOfFile3, +VirtualFree split / VirtualAlloc commit unless lean). No skip of a page already in place.
- CopyPageMappings (queue.rs copy_page_mappings -> xmem::map_aliases -> map_alias per range at MAP_THREADS=1): unmap the
  range, then one MapViewOfFile3 PER PAGE even for consecutive source pages.
- Per view change also the GPU-side notes (title_memory_unmapping/remapped/view, views_mapped): Guards write lock +
  VirtualProtect of guarded aliases.

## Switch VICTORY_MAP_FAST (xmem.rs `fast`, default 0)
- 1: caller alone, locks once per <=64 pages, pages already in place left alone (no syscalls, no GPU-side notes),
  unmap runs at once. 2: + consecutive pages of one allocation at consecutive addresses = one view (`place`: joins the
  holes views left with MEM_COALESCE_PLACEHOLDERS, else a split of a larger placeholder, else a view a page).
- Diagnostics builds: VICTORY_AB=<s>,VICTORY_MAP_FAST alternates 0/2 in a run.
- Log line every 5 s (VICTORY_MAP_STATS=0: off): "xmem mapping (VICTORY_MAP_FAST=n) over 5.0 s: title P pages/s in C
  calls/s, ms/s, call p50/p99/longest; copies (same); left alone; views of several pages; views cut; system calls/s and
  ms/s by kind; waits ms/s: views lock, reads in place (title_memory_remapping), GPU-side notes".

## Log
- 23:48 e1b6c90f: xmem tests pass at FAST=0/1/2 (new fast_mapping_shows_what_page_by_page_does); T4 PASS (prod+ship; T4 does
  not reach xmem). map_contended_bench (5 threads VirtualProtect, runs of 4, MAP_THREADS=1): 16.5 us/page at 0, 11.7 at 2.
- 23:49 queued xma (FAST=0) x2, xmb (FAST=2) x2: user save, world+280, PLAY_GTA6_RT env + MAP_THREADS=1 (as stma).
  Gap method: scratch lum.py (mean luminance of captures, white >200 from ~+171 s) + stream_sheet.py, boat frame by eye.
- 00:08 b05cc1bd (on e1b6c90f): VICTORY_MAP_ASYNC=1 (off): CopyPageMappings batches done FIFO on a thread of ours; every
  execute/signal/wait/present and the title's XMem map calls, VirtualFree, XMemFreePhysicalPages settle first
  (queue::page_mappings_settle). hle tests pass, T4 PASS. Not run in the game yet (lead: only if FAST is not enough).
- xma1 (FAST=0): gap 4.7 s (white +171.8 -> underwater boat shot +176.5). Montage (+160..172): title 4,551 pages/s in 122
  Scatter calls/s (37 pages a call), 726 ms/s = 68 ms/f, call p99 103 ms max 267; copies 5,934 pages/s 321 ms/s = 30 ms/f;
  unmap 5,894/s 426 ms/s, map 4,590/s 249 ms/s; views-lock wait 286 ms/s; copystat: watches 10.8 ms/f, 15,379 page
  faults/f (guards: the other address-space lock holder). Cuts: whale grey 2 captures, alligator present, swimmer deep blue.
- xma2 (FAST=0): gap 4.8 s. Montage: title 4,754 pages/s 724 ms/s = 65 ms/f, copies 364 ms/s = 33 ms/f, views-lock wait 277
  ms/s; 13,672 faults/f. Cuts: whale textured, bridge deck MISSING, swimmer deep blue 2.
  (Page faults 10-27k a frame and watches 10-23 ms/f in stma1/stmc1/xma1 too: the guards are the big address-space lock user.)
- xmb1 (FAST=2): gap 1.9 s (white +171.9 -> underwater +173.8). Montage: title 4,876 pages/s 336 ms/s (A 724), call p99 46 ms
  (A 92-103), max 70 (A 267-332); copies 187 ms/s (A 321-364); 743 views of several pages/s (2,091 pages/s), 37 cut/s,
  left alone ~1 page/s (no-op remaps are rare); views-lock wait 147 ms/s (A 277-286). Cuts: whale textured, bridge deck
  PRESENT, alligator present (more detail than xma1). But montage 139.5 ms/f (A 89-93) with 35,874 faults/f (A 13-15k).
- xmb2 (FAST=2): gap 3.3 s (white +171.5 -> underwater +174.8). Montage: title 306 ms/s, p99 37 ms, max 76; copies 196 ms/s;
  33k faults/f. Cuts: whale textured, bridge deck present, swimmer over seabed, alligator present.
- Judge: xma1 50.5 ms/f w90 363, xma2 55.8 w90 206; xmb1 54.1 w90 77.7, xmb2 47.1 w90 81.1.
- Post-gap windows are NOT comparable by ms/f: at the same +s B is further into the boat cutscene (other shots: wide boat
  shots in B, face close-ups in A), so B's cutscene runs closer to its clock. Post-gap mapping: A unmap 85 us a call,
  B 10-17 us (uncontended); B montage faults 31-48k/f against A 12-18k/f (more arriving at once; cause not proven).
VERDICT FAST=2 (n=2 a side): gap 4.7/4.8 -> 1.9/3.3 s; montage title mapping 724 -> 306-336 ms/s, copies 321-364 -> 187-196
  ms/s, call p99 92-103 -> 37-46 ms, longest 267-332 -> 70-76 ms; bridge deck present in both B; w90 206-363 -> 78-81.
  No-op remaps are rare (1-2 pages/s): the gain is the merge (730-743 views of several pages/s, ~2.9 pages each).
- Correction: copystat "page faults" are OS faults (first touch of mapped memory), not guard faults (~500-750/f in both).
  Montage per frame: A 13.3k page faults, 509 guard faults, 62 MB "unmapped" moves; B 34-42k page faults, 573-743 guard
  faults, 62-170 MB. Same mapping rate (pages/s) => ~2x OS faults per second in B: merge or skip suspected; xmd (FAST=1, no
  merge) x2 queued after xmc to separate them.
- xmc1 (FAST=2 + ASYNC=1, b05cc1bd): NO white gap and no Jason-on-beach shot: splash fades (+171.1) -> underwater/boat +172.0
  -> title card, as on the console (gap <=0.9 s at capture spacing). Montage: title 145 ms/s, p99 21 ms; copies 195 ms/s
  (now on our thread); views-lock wait 37 ms/s; 23.6k OS faults/f. Settles that waited: 1,354 in the run, 10.9 s in all
  (8 ms each). Cuts: whale GREY (2 captures), bridge deck present, swimmer over seabed.
- xmc2 (FAST=2 + ASYNC=1): no white gap, no beach shot: splash +171.2 -> underwater +171.6 -> boat +172.2. Whale textured,
  bridge deck present, swimmer over seabed, alligator present. Montage: title 413 ms/s, copies 368 ms/s (our thread).
  Settles that waited 1,295, 14.0 s in the run.
- Judge: xmc1 52.8 ms/f w90 80.5, xmc2 39.8 w90 48.6; drop 0, tdr 0, black 0, null views 0.
VERDICT (n=2 a side, user save, world+280):
  gap (white -> underwater/boat): A 4.7/4.8 s, B (FAST=2) 1.9/3.3 s, C (FAST=2+ASYNC=1) none (<=0.9 s, console ~0.5 s).
  ms/f A 50.5/55.8 (w90 363/206), B 54.1/47.1 (78/81), C 52.8/39.8 (80.5/48.6).
  Montage mapping ms/s (title / copies): A 724-726 / 321-364, B 306-336 / 187-196, C 145-413 / 195-368 (copies off the hub).
  Call p99 A 92-103 ms, B 37-46, C 21-43. Cuts: bridge deck missing in xma2, present in all B and C.
- xmd (FAST=1) parked unrun (queue full of p1s at 04:00); open item.
## Open items
1. B/C montage OS page faults 23-48k/f vs A 12-18k/f at the same pages/s: merge (FAST=2) or more data in flight? Run FAST=1
   (xmd) or VICTORY_AB=<s>,VICTORY_MAP_FAST to split it.
2. ASYNC settles that wait: ~1.3k a run, 11-14 s in all; split by caller (execute vs the pager's XMem calls) with the timeline
   span "waiting for page-mapping copies".
3. Remaining kernel-lock users: copystat watches 10-20 ms/f in the montage (cg-owned merged), guard faults 500-750/f.
4. Before the user gets it: SMOKE START (play_smoke.sh) with VICTORY_MAP_FAST=2 VICTORY_MAP_ASYNC=1 and the log lines
   "xmem mapping (VICTORY_MAP_FAST=2" and "page-mapping copies on a thread of ours ... on=true".
- 11-30 04:25 (lane play) DEVICE HUNG with MAP_ASYNC=1: p7fin1, play-rt7 4a9b8643 (= play-rt6 + xmem-fast b05cc1bd + cg-owned
  + rtc 68c5ae42), env PLAY_GTA6_RT + MAP_FAST=2 + MAP_ASYNC=1 + TEX_BY_ADDRESS=0, user save world+280 FG off. tdr=1 at ~world+142 s
  (03:24:56.94Z), last capture f3703 = the splash right before the boat load (white gap). Log: "host GPU device removed after
  11 submissions sent ahead ... 0x887A0006 ... invalid command", no breadcrumbs; submitting thread "preparing a submission
  (nothing of ours was running on the card), of 27 lists". Last xmem line (03:24:48.6, 8 s before): title 6447 pages/s in
  141 calls/s (391 ms/s, longest 62.9 ms); copies 6960 pages/s in 38 calls/s (319 ms/s, p99 54.5, longest 57.5 ms); views lock
  wait 143.5 ms/s (rising 7.8 -> 43 -> 96 -> 143 over the 4 lines before). No later xmem line (the hang fell inside the window).
  Not repeated: p7asy x3 (same env) 0/3, psmoke_4a9b8641 + menu FG on 0/2. Only tdr=1 in the last ~400 harness runs.
  Without ASYNC (49d0c5a1 x9, p7noa1): 0 hangs. play-rt7 ships with ASYNC unset (lead).

## 11-30 follow-up: the ASYNC hang (branch local/xmem-async = play-rt8 a0c60baa + below, worktree ext/vg6-xmem)
- p7fin1 log read: "host GPU device removed after 11 submissions sent ahead (VICTORY_RELAY=1) of 245 lists; no breadcrumbs
  (0x887A0004) ... 0x887A0006" = DEVICE_HUNG (a timeout, not a page fault); DRED was off (no VICTORY_D3D12_DRED), so no list named.
- Candidates (code read, none proven): (1) record-time readers outside settle points (VICTORY_THIN threads replay list calls,
  the heap pass beside recording): a list recorded right after CopyPageMappings saw the OLD mapping under ASYNC; (2) settle()
  waited for LEFT==0, so copies other threads gave meanwhile lengthened every wait (the 1.3k waits); (3) FAST=2 map_aliases
  resolves source slices, drops the lock, then applies (a concurrent Scatter/Free lands between; also in sync);
  (4) not async-only: copies land while the line is still preparing earlier submissions (same with copies at the call).
- 00f80711: tickets (a settle waits only for copies given before it); waits logged every 10 s by caller ("page-mapping copies
  done on our thread since the start; waits for them by who waited: ..."); VICTORY_THIN chunks carry the ticket given at
  hand-over and wait <=100 ms for it (ASYNC=1). trail.rs (VICTORY_LIST_TRAIL, on unless 0, every build): WriteBufferImmediate
  marker-in/out of each host list's number into a read-back buffer; a removed device's report starts "; list trail: lists
  opened up to N, the card began up to B, finished all of F, inside k (newest first): list n (closed in frame, pipelines)".
  DRED breadcrumbs exist already: VICTORY_D3D12_DRED=light (diag builds; costs every list, so not on in these runs).
- a029c5d6: VICTORY_MAP_ASYNC=2 = the console model: the batch is held on the copies' thread; the line gets Map (lets it go once
  the queue's earlier work is prepared) and Mapped (folded, so a present does not force past it) before the queue's later
  work. No waits at execute/signal/wait/present; the title's XMem map/free/VirtualFree wait <=50 ms; thin does not wait.
  Copies done in order given (warning if 2+ queues give them). Tests: victory-gpu queue::+list::thin 38 pass.
- Upstream (lead, read only, next batch): VIctory-NVIDIA #3760 guard/alias VirtualProtect outside GUARDS + batched publish
  (our remaining address-space lock user), #3779 write-watch refusals hiding new allocations, #3767 title reservations where
  our walk finds room (class of XMEM_RT_LOW). None bears on the hang.
- ed31f705: ASYNC=2 reads a copy's sources at the title's call (xmem::resolve_aliases, registered as victory_gpu's
  PageResolver); the line maps only the destinations later; Map/Scatter no longer wait, frees/VirtualFree <=50 ms.
  Tests: hle xmem 18, gpu queue::+thin 38 pass. T4 PASS on a029c5d6 (prod+ship).
- Runs (user save, world+280, play-rt8 env + MAP_FAST=2, FG off). Gap = tools/boat_gap.py GAP_MIN=0 (takes run LABELS, not
  paths; capture spacing ~0.4 s, so 0.5 s = one white frame):
  - xas1 x2 (a029c5d6, ASYNC=1 tickets): devlost 0/2; gap 0.7/2.8 s; 53.5/67.6 ms/f. WHO WAITS (per run): execute 955-1010
    (5.2-6.8 s), Scatter 1301-1302 (6.8-9.2 s), XMemMapPhysicalPages 285-295 (1.4-2.1 s), signal 61-80, present 16-24;
    thin (our threads) 5.4-5.6k (36-46 s). So the old 1.3k = execute + the pager's Scatter.
  - xas2a x4 (a029c5d6, ASYNC=2, Map/Scatter waited <=50 ms): devlost 0/4; title Map/Scatter waited 2.9-3.4k times,
    55-63 s/run (450-530 gave up): the line lags a frame; gap 1.0/1.3/1.2/3.5 s; 47.4/54.5/51.6/46.0 ms/f.
  - xas3a x3 (ed31f705, ASYNC=2 + sources at the call): devlost 0/3; waits 8-9/run (drain, <0.2 s); gap 0.5/1.5/1.3 s.
  - Beach-shot (Jason on the beach after the white) appears in xas11, xas12, p7noa1, xas3a1, xas3a3; not in p7asy1/2,
    xas2a1, xas3a2: it does not follow the mode, so not used as a verdict.
  - xas3b x3 (ed31f705, same): devlost 0/3; waits 0/6/3 (drain, <0.2 s); gap 0.8/1.8/2.9 s. ms/f xas3a 41.3/46.6/43.7
    (w90 52/73/50); xas3b judged in test_out/try_xas3b.txt.
VERDICT (n=6 on ed31f705 + 4 on a029c5d6 + 2 ASYNC=1, all user save world+280): device loss 0/12 (p7fin1's hang not seen
  again; with 1 in ~5 before, 0/12 is suggestive, not proof). ASYNC=2 + sources at the call: the title waits ~0 for copies
  (was execute ~1k + Scatter ~1.3k waits, 12-16 s/run at ASYNC=1). Gap by boat_gap 0.5-2.9 s (median ~1.4), ASYNC=1 0.7-2.8,
  no ASYNC p7noa1 0.5: the tool is too coarse/noisy here to rank the modes. The trail stays on in every build.
Open: (a) the CPU mapping of destinations changes too (console: GPU tables only); (b) VICTORY_THIN record-time readers see
  the old mapping in ASYNC=2 (not waited, by design); (c) a resolve_aliases unit test (pool remapped between resolve and
  apply); (d) SMOKE START before ASYNC=2 reaches the user (log lines "VICTORY_MAP_ASYNC) level=2", "list trail on").

## 11-30 night: who should back the pages the RT builder reads as uncommitted (memory-correctness worker)
Branch local/xmemwhy (worktree ext/wt-xmemwhy) = local/walkwhy d8bc105a + diag 5d1c74fe. Baseline wwhy1 (ext/vg6_wwhy1.log).
- Read (wwhy1 + ISA): 5062bc7a faults are at 0x204/0x598 = the index-format-53 path (packed index buffer: header at
  desc+8, data at ib + 4*prim + ((hdr<<4)&0x1ffff0|12), within ~2 MB of ib). Geometry descs (32 B: +0 vb, +8 ib, +16
  transform, +24 stride, +28 vfmt, +30 ifmt 42/57/53) come from the builder's upload table. The "bvh call" pages-with-a-copy
  count skipped format 53 (only 57/42 counted), so "228/228 at the call" does not cover these buffers.
- 5279ae36 refit "low": record = its UAV slot 0 at +52 (dwords 13/14 = node/leaf offsets of the structure header);
  base 0 = the structure's header read as zeros (the structure's page has no copy), not a null descriptor of ours.
- Mapping history so far covered XMemMap*/commits/VirtualFree only, NOT CopyPageMappingsBatchX (map_aliases never calls
  note_title_mapping): "uncommitted" GPU-heap pages could be ones the copies mapped, nulled or never touched.
- No queue method missing (no "method not implemented"); only CopyPageMappingsBatchX is used.
- 5d1c74fe diag: cpm history per page (map/null/skip/alt = where the no-advance reading would place it), "cpm batches="
  totals by range type, "bfault_unc" per program every 200 f (place x last cpm op x named vb/ib<fmt>), bvh call index
  formats + packed-ib first pages with a copy. Run xmw1 queued (user save, wwhy1 env, world+60).
- b5349686: bfault_unc labels also ":buf" (page inside a title buffer object: its card copy is written by views, but
  by-address `possible()` refuses any uncommitted page before looking for a buffer) and ":free" (address space free).
- 7a30c01b (switches, off): VICTORY_MEMORY_UNBACKED=buffers|reserved (by-address place for uncommitted pages in title
  buffers / reserved space, zeros first, card stores stay; 10-s line "pages no title memory backs given a place"),
  VICTORY_CPM_SKIP=stay (skip range does not advance the destination). xmw1 job retargeted to 7a30c01b (switches off).
