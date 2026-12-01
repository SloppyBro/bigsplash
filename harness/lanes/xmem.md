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
- xmw1 (7a30c01b, switches off, user save, wwhy1 env, world+60; world f1186; episode reproduced f1277-1403: 5279ae36
  low 200-445/f, 5062bc7a uncommitted 30-90/f). Log ext/vg6_xmw1.log.
  - CPM: ranges ONLY constant-page (type 1, count 1 each: 83,985 ranges/pages by f1415) and null (11,328 ranges, 55,524
    pages); 0 incrementing, 0 skip => skip semantics irrelevant (VICTORY_CPM_SKIP moot).
  - Title's build calls DO pass index format 53 (packed; non-standard DXGI) for most geometries ({53: 81, 57: 13}).
  - 5062bc7a uncommitted (f1186-1386): gpuheap:never 18.9/f (1276 distinct), gpuheap:never:ib53 9.3/f, gpuheap:null 2.3/f;
    none in title buffer objects (":buf" 0). Typical: packed ib at 0x1d85d09360 (its first page committed at the call), fault
    at the NEXT 64 KiB page 0x1d85d10000, never mapped by CPM nor XMem (placeholder piece starts exactly there). Others:
    CPM mapped then nulled (m997 n999; m907 n1186 = nulled at world load) and read ~200 f later.
  - f22a / 190fbf0e: r3:never (0x300000000 reservation = garbage header offsets, the SIZE_ANSWER residue) + title:free.
  - 5279ae36: low (base 0) = zero structure headers; its own uncommitted pages ~0.
  - VICTORY_MEMORY_UNBACKED is a band-aid by the user's rule (zeros where the console has real pages): not the fix.
- xmx1 (3ad72b96, same env; ext/vg6_xmx1.log): 2 MiB HYPOTHESIS FALSE. All 32,768+ CPM batches flags 0x0, all on a COPY
  queue (type 3); pool 0x1400000000 (the title's 3,977 MB 0x2004/flags 0x23 reservation). Batches = runs of constant
  1-page ranges (e.g. dest 0x1c40800000, 83 ranges, pool pages 10960..11042 one by one).
  5062bc7a f1109-1309: gpuheap:never 26/f (3,345 distinct), never:ib53 5.1/f, null 3.1/f. Example: packed ib 0x1dceedec30
  (its page committed at the call), faults at the next 3 pages 0x1dceee0000..0x1dcef00000, never mapped, while 14 other
  pages of that 2 MiB are mapped: the reads run ~5 KB..190 KB past where the title mapped the asset.
VERDICT (2 diag runs): the unbacked pages are NOT a mapping we drop, defer wrongly or misread: no XMem/CPM call ever
  targets them (flags 0, no skip ranges, no 2 MiB pages, no missing queue methods). The builder's 53-format path computes
  addresses past the end of the mapped asset: offset = (header dword << 4 & 0x1ffff0 | 12) + 4*prim, header read from the
  asset's first page. Leading cause to test: that first page's card copy is stale (the title's data lands in POOL pages,
  via DirectStorage / pool view, and reaches the GPU-heap address only as a CPM alias; our copy of the alias page may be
  taken before the pool write, or not refreshed after it: "an alias we don't follow"). Also m/n patterns: pages CPM-nulled
  at world load (n1110) still named by geometry at f1109-1110 (copy-queue ordering: we apply CPM at the call, console on
  the copy queue's timeline after its waits).
NEXT (hand-over): (1) at each 5062bc7a dispatch with a fmt53 geometry, compare the header dwords (ib+0..12) in title memory
  now vs the card copy the dispatch reads (directory page's copy) and vs the pool page behind the alias; log mismatches
  with the pool page's last DirectStorage write frame. (2) Same for 5279ae36: the structure header (dwords 13/14 = 0):
  is the BLAS page a CPM alias of a pool page with a packed structure (land() needs `committed`; alias content?).
  (3) Copy-queue timing: CPM is on a COPY queue; log the queue's pending waits at call time (console applies it after them).
  VICTORY_MEMORY_UNBACKED / VICTORY_CPM_SKIP (7a30c01b) are not fixes; leave off (UNBACKED = band-aid by the user's rule).

## 11-30 23:30 experiment A (memory model, fresh worker). Branch local/xmodel (worktree ext/wt-xmodel) = play-rt11
## 200690d2 + walkwhy d8bc105a + xmemwhy 5d1c74fe..3ad72b96 (cherry-picked clean) + becd995c (diag below).
### Step 1: prior art (code/docs read: VNV PRs via gh, ext/ clones; emulators from their public design)
| Project (stars) | Card copies keyed by | Page remaps / aliases | Write tracking | Failure modes / adoption |
|---|---|---|---|---|
| Xenia (9.9k; canary 2.8k) | guest PHYSICAL address: one 512 MiB GPU buffer mirrors physical RAM; every virtual alias (0xA/0xC/0xE views) lands on the same mirror page | aliases free (keyed by physical) | VirtualProtect+VEH per 4 KiB, runs coalesced, un-watch up to 4 MiB on a fault; resolves marked GPU-written (no re-upload) | CPU/GPU coherence holes when the GPU writes and the CPU reads (canary lazy readback); the standard X360 path |
| Dolphin (15.9k) | texture content HASH (address+format+hash) | n/a (BAT, flat) | none for textures: hash per use (accuracy slider); EFB copies GPU-only | hash cost per use = our 350-400 MB/f texture hashing pattern; correct but CPU-bound |
| RPCS3 (20.6k) | guest address of sections (texture/surface cache) | RSX IO map translated per access (not verified here) | protect sections, flush/invalidate on access violation; "Write Color Buffers" off keeps RTs GPU-only | strict vs fast modes; readback stalls |
| Ryujinx (archived) / yuzu-Eden (0.5k mirror) | guest CPU (backing) address; GPU VA -> CPU address translated at use on the GPU thread (GMMU) | GPU VA remaps change only the translation; buffers stay keyed by backing => aliases free | Ryujinx: Software (page-table flags) / Host (protect+VEH) / unchecked; yuzu: placeholder views (same as ours), per-view protect | yuzu "panic region" during partial unmaps; Windows protect per placeholder |
| Cemu (10.3k) | physical address (buffer cache), textures by address+hash | n/a | periodic range checks / hashing, no page protection | stale buffers when checks are skipped |
| PCSX2 GS (16.2k) | GS local memory address (BP/BW/PSM) | n/a | explicit transfers invalidate by block overlap; RTs GPU-owned, readback on demand | no CPU tracking needed (only explicit DMA) |
| shadPS4 (34.4k) | guest VA; GPU-side BDA page table + fault buffer | n/a | page manager (protect), readback on CPU fault | closest analogue (unified memory); our directory+faults is the same shape |
| VNV #2776 (open, Proton) | title pool pages in place (OwnViews), churn rule -> copies | windows indexed by 64 KiB page | soft writes into views | Linux/Proton numbers only; +1177 lines; not merged |
| VNV #4173 (open, no game run) | card copies; shaders mark written 64 KiB pieces (bitmap) | - | GPU->host compare reads only marked pieces | needs translator change (shader cache key); unmarked writers fall back to whole |
| VNV #4206 / #3109 (open) | - | - | title writes invalidate only overlapping entries (scoped), incl. physical alias blocks | CPU trims, measured -3 ms/f steps |
| VNV #3401 (open, bench only) | placement by the title's GPU-read-only declaration (RO_BAR/RO_TILES/RO_INPLACE) | - | RO memory never read back | synthetic bench only |
| VNV #3626 (open) | - | - | land one copy's pieces at once, guard runs once | CPU only |
| VNV #3962 (open) | title memory opened in place (OpenExistingHeapFromAddress[1]) | - | - | whole-allocation rule; PCIe reads |
| VKtory umem (295; Linux/RADV) | title memory IS GPU memory (dma-buf BOs at the title's CPU VA; sparse windows at VA+bias) | map_alias = CPU mmap + sparse bind AT THE CALL (synchronous bind ~16 us) | none needed for buffers (same pages) | Vulkan/Linux only; aliases follow physical by construction; timing = at the call |
| mandy (3.8k) | Vulkan proxy, xmem views | CPM applied at the call; docs name it a KNOWN GAP ("not when the queue reaches the batch") | - | same gap as ours |
| Kelvaroq (0.7k) | copies | PAGE_MAPPING_RUNS (group consecutive pages, keep identical aliases), PERSISTENT_VIEWS | - | CPU cost only (= our MAP_FAST) |
| Whiplash GPU_RESIDENT (local) | GPU-written 64 KiB pieces authoritative on the card | - | PAGE_NOACCESS VEH pulls a piece back on CPU touch, demotes; circuit breakers | reported crash ~2 min in (memory) |
What applies on D3D12 (our model today: card copies keyed by title VA; directory per VA page; CPM maps CPU views at the call):
1. Key card copies by PHYSICAL page (Xenia, yuzu, VKtory): an alias is then the same card page, nothing to follow.
   D3D12 form: a reserved (tiled) buffer over the GPU-heap window whose tiles point at card pages of pool pages.
3. Write tracking (research rank): software/JIT marks are out of reach (the title's CPU code runs native); keep
   guards/write-watch but only where the card holds copies (rank 4), and GPU-owned pieces stay on the card (rank 2,
   VNV #4173 marks for the compare side).
### Step 2: verify the alias/timing hypothesis (becd995c, run xmh1: user save, xmx1 env minus GPU_TIMING/DRED,
### world+60; ext/vg6_xmh1.log; 49.9 ms/f, alive, devlost 0)
- "bfault_hdr53" (per 200 f; faults the builder takes in packed fmt-53 index buffers): f1022-1222 2502 faults: header
  call=now 2413, card(arena CPU side)=now 2426, card=call 2458; f1222-1422 3291: 2973/3166/2986; f1422-2022: 100% equal.
  Fault page lies where the table lies under call/now/card: 1817/1775/1800 of 2502, 1800/1699/1726 of 3291, all later.
  "under card not now" 25/30/7 (rare header changes: e.g. ib 0x1c747cd000 call 80000004.. now/card 038f03f0.aaaaffff..
  = asset replaced after the call, card follows title memory).
- Copy queue: 32,768 CPM batches, flags 0, all copy queue, given while that queue held work behind a wait: 0.
VERDICT: STALE ALIAS HEADER = FALSE (the card side holds the title's header; the title's own header points the reads
  past the mapped page). COPY-QUEUE WAIT TIMING = FALSE (no CPM batch was ever given behind an unpassed wait).
  So (1) is not the memory model's timing/aliasing. Lead (read, not proven): site 0x204 reads ib + t + 4*v10 with
  v10 = the primitive index from the builder's own work record (view4 record dword 1, GPU-written by an earlier
  stage); e.g. ib 0x1c0ebeb950 t 0x11c (counts 0x5ec/0x85e) faults at +0x46b0 => v10 ~4453 > either count: records
  name primitives past their geometry (record producer reading another version of the desc/upload table, or exec-mask
  translation of the bound check at 0x74/0x104). Next check (1 run, not done): log v10 vs the desc's counts per site.

## 12-01 00:00 (memory-lane worker, fresh): problem 1 as a builder question; step 0 of problem 3
### (1) 5062bc7a's records (static read, ISA + dataflow; scratch 5062.isa/f6e4.isa)
- 5062bc7a: bound check 0x74 = `gid < [view4+12]`; record = view4 + [view4+0x34] + 64*gid, dwords 12-15 at +0x30 =
  (geom<<8|flags, prim0 v10, prim1 v11, flags); desc = view5[geom] (32 B upload table); fmt53: per-prim table at
  ib + t (t = 12 + 16*(hdr0 & 0x1ffff)) of hdr1 entries, then indices (v21 = t + 4*hdr1 + ...). 0x104 is the format
  branch, not a bound check: the program never checks v10 against the geometry (the console doesn't either).
- view4+12 / +0x34 = a STRUCTURE header (leaf count, leaf offset; same fields 5279ae36 reads): 5062bc7a is the
  bottom-level UPDATE's vertex stage over the leaves of the structure being updated. The leaves (64 B) are written
  by f6e47efa at BUILD time (dw12 = rc8[11] | 0x80 for a pair, dw13 = 2*gid, dw14 = 2*gid+1 or -1; bound
  2*gid < rc8[8]). f6e47efa (same packed path, reads the table through root view 6) faults 0 in xmh1 while
  5062bc7a hits the same ib's next page every 200 f => the leaves were not made from the geometry now at their number.
- xmh1 examples (52): v10 >= (fault page - ib - t)/4 is 2.1x .. 600x the header's prim count (hdr1) in every one;
  21 of 52 lie within 3x (fits leaves of a bigger geometry, not garbage).
- So: lineage question (update's geometry list vs the list its source structure's leaves were built/rehydrated
  from; structures placed over since). 1aed145d diag: "bvh lineage" line (watches the builder's Copy and
  Rehydrate methods too, diag builds + VICTORY_BVH_CALLS=1 only). Run xml queued (xmh env, world+60).
### (2) Step 0: ms/f per memory class, play-rt11 p11ua1/p11ub1 (user save, world+~55 s, 43 ms/f; medians of the last
### 45 per-frame lines; JUDGE prep 22.6-24.2 gpu 4.9-7.2 back 5.5 settle 4.8-7.2 fetch 2.1-2.6 watch 5 guards 2.6)
- Submitting thread (the critical path, prep ~24 ms): title-buffer refreshes 6.0 (threads 8.7-9.5, ~1 GB asked
  about/f), write watch 3.3, title bytes under flights' writes 2.7-2.9, copies in card memory 3.9, copies+fills 1.8,
  waiting for flights 3.1-3.9 => ~21 of 24 ms are memory-model work.
- Write tracking (all threads): kernel askings 2.5, protection changes 3.1-3.2, guard waits 0.7-1.1.
- Textures: refresh 6.6-7.0 ms (all threads; reading/hashing/detiling; watch 0.4).
- GPU-written pieces: landing merge 1.9 (relay) / 5.7-6.0 all threads, read-backs+lists 3.5-3.6, 12.3 MB new/f.
- Aliases/mapping (xmem, steady world): title map 22-46 ms/s, CPM copies 7-26 ms/s (~0.3-1.1 ms/f; montage 10x).
### 00:05 lead ask: texture LATENCY (sxshow1: whale/house/background low-detail in cutscenes)
- Existing: index-picked slots shown 1.15-1.17 frames after asked, longest 3 (sxshow1). Placed (streamed) textures have
  no latency metric. Code read (texture.rs refresh_timed): a PARTLY MAPPED texture (the state while it streams in) is
  re-read at most every 30 frames ("shortcut: ... a mip that streams in shows up to 30 frames late"; `exact` only
  when baking). 30 f = 1.3 s at 23 fps, ~2 s in the montage at ~14 fps: as long as a quick cut. Prime suspect, unmeasured.
- 3d5ab16a diag: "texture latency per frame" (passed-over checks, those with written pages + MB, partial reads/changes,
  frames a change waited from the first passed-over look with written pages, hash and detile ms). xml parked; run
  xmt queued (3d5ab16a = lineage + texture latency; xmh env, world+150 to include the montage).
### xmt1 (3d5ab16a, xmh env, user save, world+150; ext/vg6_xmt1.log; 56.5 ms/f, alive, tdr 0)
- LINEAGE vs builder faults (per 200 f): "update geos: ib or format differs" 709 / 2725 / 3793 / 0 / 54 / 15 (f1021..2221)
  against 5062bc7a fmt53 faults 2332 / 1222 / 4054 / 15 / ~0: the faults live exactly while updates pass index buffers
  other than the ones their source's leaves were built/rehydrated from. Same-geometry updates 1.6-6.2k/200 f; geometry
  count differs 0; structure placed over since origin 0; packed indices = 3 x header prims always (10.6k builds).
  BUT "fewer prims than the leaves' geometry" (per position) = 0: the overflow is not explained positionally.
  Sources of the updates: mostly copies (compaction clones) of builds/rehydrations.
  NEXT: examples of the ib-differs updates (old -> new ib, both headers, prims; is it the same asset at a new address,
  a reordering, or a geometry whose leaves were rehydrated from a packed structure that names prims of another mesh);
  whether the leaf's geometry number indexes per element or the batch's whole upload table (5062bc7a view5 base vs
  element). Not a memory-model timing issue (step 2 verdicts stand).
- TEXTURE LATENCY: the 30-frame partial-read wait is NOT the delay: passed-over checks 0.7 (world) / 1.4 (montage) per
  frame, with pages written since 0.04-0.07/f; the longest wait of a change 12 f once in the run, 0 in the montage.
  Montage per frame: 59 partly mapped reads (all changed) + 73 fully mapped changes; read+hash 7.3 ms, detile (staging)
  4.1 ms (all threads); refresh waits: other thread 0, write watch 0.4-1.2, title memory holding still 0-5.5 ms;
  index slots shown 1.15 frames after asked (longest 3). So our pipeline adds ~1-2 frames from a texture's check to the
  card; the seconds-long low detail is upstream (when the title maps the pages / picks the LOD: stream.md, the
  title's mapping rate under our address-space lock). Blind spot: a mapping the guard does not report as a write.
## HANDOVER (memory-lane worker, ~200k tokens, 12-01 00:55)
- Branch local/xmodel head 3d5ab16a (wt-xmodel): 1aed145d lineage diag, 3d5ab16a texture latency diag; both diag-only,
  not gated (no T1/T4 needed for diag-only; non-diag builds check clean).
- Open: (1) ib-differs examples (above NEXT); (2) step-0 numbers are in this file (11-30/12-01 sections).

## 12-01 01:xx (memory/CPU worker, fresh): "GPU-written pieces stay on the card" (branch local/xback, wt-xback, from play-rt11x 4e80e589)
### Step 0: upstream prior art (copy-back left on the card)
| Project / PR | How "the title does not read it" is decided | Status | Failure modes reported |
|---|---|---|---|
| VNV #3838 (6b70b9ed, merged 11-30) VICTORY_UNIFIED_BACK=<classes> + WC floor + shared-range rule | STATIC class from the protection the title passed (gpu-ro / wc / coherent / noncoherent / cpu-only); WC copies < MIN_BYTES left on the card; piece copied back anyway if another host copy <1 MiB holds it | in c71899d9 play defaults 05:17, REMOVED 075750a4 07:23 the same day | faces/hair pulled to a point on every card, S and X, RT on/off (issues #4028 #4055 #4012 #4024 #4038 #4058): data read through ANOTHER host copy (skinning) never reached title memory; gain was ~1 fps (copy-back 12.9 -> 10 ms); noncoherent left out "no visible fault" untested elsewhere; off under HW RT (9a427c14, DXR flicker) |
| VNV #4526 (open, shiman1901, +2348/-824) VICTORY_GPU_OWNED | OBSERVED access: GPU-written 64 KiB blocks of card-side copies stay on the card, all title views PAGE_NOACCESS; first CPU touch (VEH) or our own refresh/copy/guard materializes: waits the block's own fence (bounded 2 s, eager fallback), copy-queue read-back, fills via a side view before reopening; blocks touched once are demoted to eager; idle 300 f swept | open, standalone PoC only (3060: 16/16 exact, ~80 us/fault) | reviews: private allocations race (other threads read stale while the faulting one fills) -> restricted to blocks with a side view; waits on the submitting thread (copy_mapped/refresh/guard materialize) land in frame time; INFINITE waits in VEH; publish-before-Signal; no in-game numbers yet |
| Mangrove (Marsietiss, VNV discussion #4515) | census then #4526 port with count mode (arms nothing) | in progress | census (5080, S, opening): of 25.6 MB/f copy-back 15.1 MB is in the title's 1.3 GB PRIVATE write-combined allocation (no side view), 10.8 MB in section pages shown at >=3 addresses: in-place landing reaches nothing; protect-and-land-on-touch covers both only if the private race is solved |
| Whiplash GPU_RESIDENT (local, gpu_owned.rs) | NOACCESS VEH pull-back + circuit breakers | not upstream | crash ~2 min in / memory issues (user 11-30) |
| foxhound, miranda, mandy, VIctory main, kelvaroq | none (eager copy-back; miranda KEEP_CARD_WRITES = skip an UPLOAD, not a copy-back) | - | - |
### Step 0b: what our settles and copy-back are (xbxc1, X env, user save, world, last 30-40 lines; no new run)
- settle 9.7 ms/f = "a synchronous submission, a present or the sweep" 4.5 ms in 0.13 waits/f (~35 ms each: full drain
  of the air + landing) + "lists in the air" (256-list cap, relay_exact) 3.9 ms in 0.75 waits/f; settles for title memory
  READ 0.01 ms, under shader writes 0.0, fence 0.0. => settles are NOT the title reading card writes; a lazy copy-back
  only shortens them indirectly (a landing that does less retires lists sooner).
- copy-back (relay): 401 pieces/f landed, 8.9 MB with a new byte; 135 through a view of ours (side view), 267 through the
  title's (no side view); merge 1.74 ms relay (5.2 all threads), read-backs+lists 5.8 ms; relay idle 27.6 ms/f.
- traffic: 13.6 MB fetched/f, 9.4 MB of it in copies the title sent NOTHING up to (GPU-only producers: the candidates).
- Lead 01:xx: GO on the design (console semantics; lazy only where a side view exists; no static-class rule); Step A
  count mode + the WHY_SYNC settle split in one X run; private WC allocations (no side view) = later item, no workaround.
- 1a454f90 (local/xback): WHY_SYNC settles split by who asked (#[track_caller] through execute/submit/settle/settle_now;
  5-s line "settles for a synchronous submission, a present or the sweep by who asked, per frame (calls, those that
  stood 0.1 ms or more, ms in all): file:line ..."). Diag only, no behaviour change. Run xbk queued (X env as xbxc1:
  save_user_1128, world+280, switches_smoke.sh, VG6_RUN_ARGS=--console series-x, OUTPUT 2560x1440, FG off).
### Step A spec (count mode, VICTORY_GPU_KEEP=count; NOT built yet: the watch.rs integration is the same core as Step B)
- Landing points (every write of shader results into title memory): watch::landing (shadow.rs:2221, land.rs:645: through
  the title's view; it calls writing() = opens the guard) and watch::landed_beside (land.rs:525: through our side view,
  guard untouched). LANDED (watch.rs) already stamps each 4 KiB page with its last landing frame.
- Arm = a new guard state KEPT (Bits like PROTECTED) owned by watch.rs under the GUARDS lock: after a landing's bytes are
  in, its 64 KiB blocks (all views from elsewhere(), <=8) go PAGE_NOACCESS with the saved protection (RO if PROTECTED,
  else RW). Count mode lands eagerly as now; the arm only measures.
- Disarm points (count who): on_write VEH (watch.rs:3272, first handler, sees READ and WRITE AVs): check KEPT before
  `ours`/safecopy and before the PROTECTED path -> restore saved protection, count title-read/title-write/ours (safecopy
  exit known); watch::open() (kernel_writing calls it: kernel writes; guard opens); the 7 VirtualProtect sites in
  watch.rs (protect_alias/cover: a refresh about to take the block = "ours: refresh"); title_memory_unmapping/freed/
  remapped/splitting (drop bits, no protect: mapping changes); the next landing of the block = "untouched since landed"
  (+ its new-byte MB, split side view yes/no).
- Output (5 s): landed blocks/f, untouched MB/f (side view / title view), touches/f by title read, title write, kernel,
  our refresh/copy, other; VirtualProtect calls+ms/f the arming cost (re-arm only blocks not already KEPT).
- Risks to test in the hle/gpu unit tests first: a READ AV on a KEPT block from our own memcpy outside safecopy (must
  still be caught: the handler restores and continues for any thread); loader console_insn faults on the same page.
### xbk1 (1a454f90 = play-rt11x + settle split, X env as xbxc1; ext/vg6_xbk1.log; 55.3 ms/f, p50 45.3 p99 189.7, >100 ms 140, alive, tdr 0)
- WHY_SYNC settles by who asked (last 40 lines): ONE site, host.rs:10307 = the present's copy run SYNCHRONOUSLY
  (`self.execute(&[copy])`, slot None) because `read_now` = capture::wanted(frame): the harness saves every 8th world
  frame (VICTORY_CAPTURE_WORLD, vg6_run.sh) -> 0.126 calls/f, 5.2 ms/f, ~40 ms each (a full drain of the air + landing).
  The play launchers set VICTORY_CAPTURE= (empty): the USER'S game has none of it. => every harness X judgement carries
  a ~5 ms/f + 1-in-8-frames ~40 ms stall ARTIFACT (ms/f, p99, >50/>100 ms counts overstated vs play).
  Root fix (proposed, not built): the saved frame read back asynchronously (copy into a read-back buffer inside the
  flown present list; map+save when FINISHED >= its flight), so a capture never settles.
- Lists in the air (256-list cap, relay_exact) settle: 6.06 ms/f in xbk1 (3.9 in xbxc1) = the real settle left.
- Step A count mode: NOT built this session (spec above); next worker.
## HANDOVER (memory/CPU worker, ~175k tokens, 12-01 ~01:50)
- Branch local/xback (worktree ext/wt-xback) head 1a454f90 (diag settle split, cargo check clean; no gates needed: diag line only).
- Open, in order (lead decides): (1) async capture read-back (removes the harness's 5 ms/f + 1-in-8 stall artifact);
  (2) 256-list cap settle 4-6 ms/f; (3) Step A count mode per the spec above, then Step B (lazy, side-view blocks only).

## 12-01 01:55 (memory/CPU worker, fresh): measurement honesty, then the list cap. Branch local/xcap (wt-xback) = local/prof 0e12d532 + 633ae162 (settle split, cherry-pick of 1a454f90)
### Step 1: captures read back asynchronously (e99b83db)
- Cause (xbk1, read): every capture frame ran ~130 ms against ~45 (frame-time line: every 8th frame 122-162 ms), because
  present_planes sent the copy synchronously when capture::wanted/listed (a full drain + landing), saved the PNG inline.
- Fix: the present always goes ahead (late_free_present); read-back copy + probe recorded into the present's own list;
  thread "saved frames" (below normal) maps/saves once FINISHED passes the flight (capture::sent; buffers reused per
  footprint, <=16 waiting). Black saved frames logged there with the same message. A listed frame drains the line only
  with VICTORY_DUMP_TARGETS (queue.rs before_sync was unconditional every 300 frames).
- Base for every new branch from now on: cherry-pick e99b83db.
- xcap1 (e99b83db, X env + VICTORY_PROFILE=1, world+280; ext/vg6_xcap1.log): WHY_SYNC by site: the capture site gone
  (was 0.126 calls/f 5.2 ms/f); left host.rs:5657 (submit's sweep) 0.05 calls/f ~1-1.7 ms/f. 684 shots, every 8th world frame,
  pictures intact (f4019 boat cutscene, f5851 "Follow the plane"). Card busy 93-98% (xbk1 83-89%: the drains were its idle).
  Windows (scratch win.py over the FRAME_HIST lines): world+140-210 41.6 ms/f p99 90 >100ms 9 (xbk1 48.8/141/168, profxc1
  53.7/150/175, xbxc1 52.6/146/168); world+0-95 41.7 (45.6-48.5).
  BUT world+215-275 RT walkers blew up: f22a 47-117 ms/f, 6d7f 36-47, b58e 26-33, 3592 13-75 (profxc1: f22a 3.3, 6d7f 3.3);
  13-30 frames per 5 s; builds 115 -> 130-293/f; reads of pages with no copy by read-only programs 0 -> 5-129/f. Same scene
  in xbk1/profxc1/xbxc1 (0/3) without it. Open: chance, or the drains hid a timing race (players never capture).
### Step 2: the 256-list cap
- Upstream (read only): every tree has the same 256 from the common ancestor (cgbj, foxhound, miranda, mandy, Bebrik,
  VNV main 7d93ee07). VNV #3699 (open): sends anyway after 250 ms at the cap (load freezes; a timeout, band-aid by our
  rule); #4396 (open): list recycling off the submitting thread (2.3-3.8 ms/f, CPU only); 608332a3 (VNV): sender's waits
  out of the lock holder's counts. Nobody changed the value or the wait's meaning.
- What it is: a resource bound of ours (each host list holds dynamic descriptor slots, upload memory, scratch until it
  LANDS). A flight's lists stay counted until the relay has landed it (copy-back), so a wait there is either the card
  still running or our landing behind the card. The console has no such count: the title's own fence/present waits
  pace it.
- xbk1 (read): card ~83-89% busy; idle 6.5-9 ms/f, of it 2.2-2.6 behind the submitting thread, the rest the title not
  submitting; relay waited 34-38 ms/f for the card with nothing to land, landed 11-17 ms/f.
- e0a4d1a2: mechanism counter "waits at 256 lists in the air per frame, by what held them" (card had not run the needed
  flight / it had and we were landing / between two landings / began with the card past it). Test passes. Run xcs1
  (same env, also a 2nd sample of step 1): pending.
- Fix design (not built; console semantics): frame.rs keeps per token (frame) its origin tick and period; queue.rs
  present reads Plane.token and notes token -> the host present's flight (behind:: line: noted when our thread sends it);
  "flipped" = FINISHED >= that flight. Origin wait: while the oldest unflipped frame is past its deadline
  ((origin tick + period) * interval), block until it flips, within the title's own time-out (S_FALSE on time-out; token
  only with PROCESS_TOKEN_ON_TIMEOUT). PresentX with a token whose origin tick is ahead blocks until that tick. Frames
  presented out of order or never: a later flipped token flips the earlier ones. The 256 cap then stays a resource bound
  that should rarely bind. Expected: same throughput when card-bound, the wait moves to the frame boundary (no mid-frame
  stall of the submitting thread), and latency held to period frames. 7b94ca3c logs the period/flags the title passes and
  how it waits (time-outs, PROCESS_TOKEN_ON_TIMEOUT), needed before building it.
- xcs1 (e0a4d1a2 = e99b83db + cap split, same env; ext/vg6_xcs1.log): walker blow-up AGAIN, earlier: from world+~100 s to
  the end (f22a/6d7f/b58e 7-13 ms/f and up); world+0-95 40.6 ms/f p99 170 >100ms 59 (drain runs 45.6-48.5, >100ms 128-133);
  whole run 63.0 ms/f. => async 2/2 blow-ups, drain runs 0/3.
- Cap split in xcs1 (coarse: one look per landing, fixed in 73bd434b to looks every 0.5 ms): "card had not run" 0, "landing"
  0-5.7 ms/f, "between two landings" 0-35 ms/f, waits that began with the card already past it 0-0.4/f => nearly every
  cap wait began with the card still running the needed flight (card-bound), landing tail not resolved by that build.
- Lead candidate for the blow-up (numbers, not proven): card memory in use drain runs ~13.8-14.0 GB of 14.96, async runs
  14.3-14.76 of 15.04 ("ours" 11.4 vs 11.9-12.4 GB). The capture drains were "moments with nothing in the air": the sweep
  (host.rs submit, `sweep()`) and retire() free memory there; without them the sweep forces its own drain only every
  1.5 s (host.rs:5792 in WHY_SYNC by site: 0.05-0.33 calls/f). More held memory near the budget -> OS demotion of
  structures -> walkers reading over the bus? Players' launchers never capture: they have had this all along.
- 7b94ca3c frame-wait diag; 73bd434b VICTORY_CAPTURE_SETTLE=1 (A/B only, old synchronous capture) + cap split looks every
  0.5 ms. Run xcd queued (73bd434b, X env + PROFILE=1 + CAPTURE_SETTLE=1, world+280): if no blow-up, the drains hid it
  (same exe both ways); its log also has the title's frame-wait kinds/time-outs/period lines ("the title's frame wait").
## HANDOVER (memory/CPU worker, ~185k tokens, 12-01 ~02:30)
- Branch local/xcap (wt-xback): 633ae162 settle split, e99b83db async capture (MERGE into new bases), e0a4d1a2 cap split,
  7b94ca3c frame-wait diag, 73bd434b CAPTURE_SETTLE A/B + 0.5 ms looks. Checks: diag + release cargo check clean,
  late_tests 3 pass, frame tests pass. No gates run (T1/T4) on these.
- Next, in order: (1) read xcd: blow-up y/n (vs xcap1/xcs1), "the title's frame wait" lines (period, time-outs, flags),
  cap split with 0.5 ms looks. (2) If the drains hid it: card memory/residency counters (what the sweep/retire free per
  drain, QueryVideoMemoryInfo + walker ms) and fix the cause (memory held between sweeps), not a periodic drain.
  (3) Frame pacing per console semantics (design above) once the title's wait kinds are known. (4) Step A count mode.

## 12-01 02:15 (memory/CPU worker, fresh): xcd verdict, then console frame pacing. Branch local/xpace (wt-xback) = 73bd434b + dc03751a
### Step 1: xcd1 (73bd434b, CAPTURE_SETTLE=1 = old drain, X env + PROFILE=1, world+280; ext/vg6_xcd1.log): NO blow-up
- Windows (scratch win.py/vmem.py/arena.py over FRAME_HIST, prof, video-memory lines): world+215-280 45.8 ms/f p99 106 >100ms 35 sd 19.4,
  walkers f22a 2.4 6d7f 2.1 b58e 0.5 ms/f, card 92% busy. Async xcap1 same window 182.9 ms/f (f22a 77), xcs1 81.1 (f22a 17, 140-280 s).
  => blow-up follows the missing drain: drain runs 0/4 (xbxc1, profxc1, xbk1, xcd1), async 2/2. Transient walker spikes (+20, +100-140 s)
  are in every run (xcd1 w+20 51 ms/f walkers, profxc1 w+20 55).
  CORRECTION (lead, from lanes/hwrt.md, 02:4x): bvq1 (drain base) blew up at w+140-245, bvl1 (async) did not: the drain tally is
  no evidence either way. What tracks every blow-up: readers' pages without a copy once the per-frame FAULTS_ALL cap (2048) is
  hit ("faults in all 2048", made=0): 77-285/f in blow-up windows vs 0-27/f calm. xpc/xpa are judged on that counter too.
- Memory mechanism NOT established: local in use in xcs1's blow-up (w+180-280: 14.25-14.28 GB) = xcd1 (14.20-14.27) with no blow-up.
  Differs: "ours" +0.4 GB (11.92 vs 11.52; fills +240 MB, tiles +64, windows +64) so local-minus-ours 2.33 vs 2.75 GB (possible
  demotion of ~0.4 GB of ours, not shown); texture passes "made none for lack of room" 1206-1458 (async) vs 690-793 (drain);
  read-only programs' no-copy pages higher in blow-up windows (xcap1 215-280 33.6/f vs xcd1 5.0).
- Code read: the premise "sweep/retire free only with nothing in flight" does not hold as stated: retire() is fence-based already
  (bury at FINISHED - 64 submissions); the sweep runs every 1-1.5 s either way (forced settle at 1.5 s without drains); pool pieces
  rest 2.5 s by wall clock (pool.rs REST), not drain-gated. So a fence-based retire is not the identified fix. What the drains also
  are: a throttle (the title cannot run ahead past a drain). Console pacing (step 2) is that throttle done right: xpc tests both.
### Step 2: console frame pacing (dc03751a, VICTORY_FRAME_PACE=console, off by default)
- Title (xcd1 "the title's frame wait" lines): SetFrameIntervalX 33.333 ms, PERIOD 3, flags 0; origin = poll (time-out 0, flags 2 =
  PROCESS_TOKEN_ON_TIMEOUT) every frame; flip wait (kind 2) INFINITE flags 0 before each present from frame 3 on. No vblank waits.
  So on the console the throttle for this title is the flip wait (+ PresentX of an early token waiting for its origin), not the
  origin wait. Ours: flip ticks by the clock, a passed tick ends it at once => no throttle at all at 34-45 ms frames.
- Prior art (ext/ clones read): every VIctory-family tree (cgbj, VNV, foxhound, miranda, mandy, Bebrik, flamingo, neptune...) =
  clock-only, period dropped; XCL (ScarlettPort) = clock thread + flips noted for statistics only. Nobody paces by flips/period.
- Built: per token begun (tick, signalled, present number, fence value of the present's copy); flip = card ran that copy (host
  fence; a present that sends nothing counts as flipped); flip wait ends on a flip since the last one ended (auto-reset);
  origin gate = every earlier frame flipped or within origin+period intervals; early token's PresentX waits for its tick + gate;
  guard 1 s (counted "given up", returns as if flipped). 5-s line "frame pacing per frame" in every build (A side too): depth
  (frames begun and not flipped), holds, flip waits ms. Test frame:: passes (gate/flip/never-presented). cargo check clean.
- Runs queued: xpc (dc03751a + VICTORY_FRAME_PACE=console), xpa (dc03751a, switch off), X env + PROFILE=1, user save, world+280.
  Judge: cap waits -> ~0, depth, p50/p99/1% low, >100 ms, card busy, sd; blow-up y/n without drains.
- xpc1 (console) vs xpa1 (off), same exe dc03751a, n=1 a side (ext/vg6_xpc1.log, vg6_xpa1.log):
  pacing line: B flip waits 1.00/f, 34-41 ms/f in the world (the title's thread now waits at its frame boundary), origins held 0,
  guard give-ups 0, never presented 0, no hang. DEPTH (frames begun and not flipped) = 2.00 (most 2) in BOTH: the title was not
  running further ahead in A (the line's one-present bound + the cap already held it); pacing moves the wait, not the depth.
  judge: B 53.3 ms/f p50 48.4 p99 116 >100ms 37 | A 58.8, p50 52.6 p99 116 >100ms 32.
  w+95-215: B 51.9 ms/f sd 48.9 >100 136, cap waits 5.5 ms/f, busy 80% | A 62.1 sd 88.0 >100 147, cap 30.6, busy 84%.
  w+215-280: B 51.8 p50 48.7 p99 118 sd 21.5 >100 40, cap 10.9, busy 96% | A 55.7 p50 52.8 p99 120 sd 19.4 >100 40, cap 13.7, 97%.
  Readers' no-copy pages at the cap (per f, w+95-215/215-280): B 11.5/9.0, A 17.6/4.7; walkers B 6-18 ms/f, A 10-21: no blow-up either.
  Cap waits do NOT go to ~0 with pacing: B's are all "card had not yet run" (14-17 ms/f at w+260): a frame is more than 128 host
  lists, so 256 is < 2 frames and binds before the flip throttle does. Test: xpd = xpc + VICTORY_LATE_WAIT_LISTS=512 (queued).
  Within RT run-to-run noise (40-60%) at n=1; no verdict on ms/f yet.
- Lead rule (02:5x): no magic cap. ed3ca04d: with console pacing and no VICTORY_LATE_WAIT_LISTS, late_most() = (period + 1) x host
  lists per frame (running mean of lists sent between presents), floor 256 (the value the slots were shown to hold). Reason: the
  console keeps a frame within `period` intervals origin->display, so the air never needs more than period frames; +1 = headroom.
  The flips pace; the cap stays the resource bound. Run xpe queued after xpd confirms the flip binds at 512.
- xpd1 (dc03751a, console + VICTORY_LATE_WAIT_LISTS=512): cap waits 0.00 ms/f all windows; flip waits 1.00/f 30-39 ms/f (the flip
  binds); dynamic slots 0 refused (8079 asked); depth 2. judge 45.9 ms/f p50 41.4 p99 100.4 >100ms 17 (xpc 53.3, xpa 58.8).
  w+215-280: 45.6 ms/f p50 42.6 p99 101 sd 18.2 >100 18, busy 95% (xpc 51.8/118/21.5/40, xpa 55.7/120/19.4/40).
  w+95-215: 56.5 sd 165.8 >100 113 (hitches; xpc 136, xpa 147). Readers' no-copy at cap 21.3/6.7/0.6 per f. n=1.
  => confirmed: with the cap out of the way the flip binds. xpe (ed3ca04d, derived cap, console) queued.
- Lead 03:0x: 2 a side (xpe, xpa) with the table; check the w+95-215 hitches.
  Hitches (scratch hitch.py, per 5 s): the w+100-140 boat load in EVERY run (xcd1, xpa1, xpc1, xpd1): card 27-60% busy, the
  submitting thread 100-450 ms/f, title mapping 3-5k pages/s. Not flip-paced. xpd1's worst frames (1.5-6.1 s) = the sweep's FORCED
  DRAIN (every 1.5 s with the present sent ahead; "by who asked" host.rs:5893/5833 0.5-1 call/f standing 0.5-2.0 s each) waiting for
  up to 512 lists; xpa1/xpc1 (256) 0.06-0.4 s there, xcd1 0.15 s. Also: early-token presents held 650/207 ms/f at w+110/120 (the
  frame before missed its 100 ms deadline: console semantics, the title is held at depth 1 while the line is slow).
  So step 1's suspicion was half right: the sweep only runs at rest, and the forced drain is a stall that grows with the air.
- 905b71b9 VICTORY_SWEEP_SETTLE (default: no drain under VICTORY_FRAME_PACE=console, the drain otherwise): read every sweep part:
  frees go through list-held refcounts (HostList::keep until reset after landing) + retire()/bury (fence + 64 lag); pool pieces on
  last ref + 2.5 s rest; library trim = VirtualUnlock of the mapped file; residency/probe touch nothing the card reads. upcheck at-rest
  checks only with the drain. Line "sweeps run with flights in the air ... lists_most".
- Runs: xpe = 905b71b9 console (derived cap + no-drain sweep; the earlier xpe on ed3ca04d parked unrun); xpb = A repeat (ed3ca04d,
  switch off = same path as xpa1); xpf (xpe repeat) to queue next.
### 2 a side (A = pacing off: xpa1 dc03751a, xpb1 ed3ca04d; B = 905b71b9 console + derived cap + no-drain sweep: xpe1, xpf1)
  (scratch table.py / calm.py; X env + PROFILE=1, user save, world+280; calm = 5-s lines in w+140-280 with walkers < 15 ms/f)
  | run | judge ms/f | p99 | >100ms | calm mean / p99 / sd (lines) | w+215-280 cap-waits / flip ms/f | longest sync settle |
  | xpa1 A | 58.8 | 116 | 32  | 50.6 / 106 / 17.2 (20) | 16.9 / 0  | 397 ms  |
  | xpb1 A | 67.2 | 387 | 109 | 51.0 / 119 / 21.6 (19) | 50.0 / 0  | 1350 ms |
  | xpe1 B | 63.8 | 204 | 231 | 43.9 / 124 / 20.2 (5)  | 10.3 / 83 | 407 ms  |
  | xpf1 B | 63.0 | 174 | 54  | 45.4 / 103 / 17.3 (21) | 4.6 / 44  | 43 ms   |
  (xpd1, B with a fixed 512 cap and the drain: calm 43.7 / 103 / 18.4 (27); xpc1 B at 256: 45.6 / 104 / 19.9.)
  Whole-run numbers are set by the walker blow-ups on BOTH sides (xpe1 w+140-240 22 lines, xpb1 w+260, xpa1 8, xpf1 7), i.e. by the
  RT lane's no-copy-past-FAULTS_ALL mechanism, not by pacing. In calm card-bound windows (card 96-97% busy both sides) B is 44-46
  ms/f vs A 51 (4 B runs vs 2 A), with the same evenness (sd 17-20). Mechanism: flip binds (44-83 ms/f flip waits), depth 2,
  guard 0, never presented 0, derived cap 860 lists (period 3: 4 x ~215/f), sweeps with flights in the air, longest sync settle
  43-407 ms vs A 397-1350 ms. No device loss. Risk: dynamic slots refused once in xpf1 (73) at the 860 cap; xpa1 (256) once (3).
  Before play-rt12: SMOKE START with VICTORY_FRAME_PACE=console; log lines "frame pacing per frame (VICTORY_FRAME_PACE=console:
  true", "sweeps run with flights in the air ... settles=false lists_most=".
## HANDOVER (memory/CPU worker, ~180k tokens, 12-01 ~03:50)
- Branch local/xpace (worktree ext/wt-xback): dc03751a console frame pacing (VICTORY_FRAME_PACE=console), ed3ca04d derived lists-in-air
  bound ((period+1) x lists/f, floor 256, console only), 905b71b9 VICTORY_SWEEP_SETTLE (no drain under console). Base 73bd434b
  (local/xcap: async capture e99b83db etc.). Checks: diag + release cargo check clean, frame:: test passes (gate/flip/never-presented).
  No T1/T4 gates run.
- Open: (1) play-rt12 SMOKE START (lead decides bundling). (2) the slot refusal at the 860 bound (xpf1, 73 once): if it repeats,
  the bound needs the slots as a resource count (the refused counter), not more lists. (3) Step-1 fence-based retire: NOT built;
  premise false (retire is fence-based; the cost was the sweep's forced drain, now gone under console). (4) Step A count mode (old).
- Scratch tools (session scratchpad, not kept): win.py, table.py, calm.py, hitch.py, vmem.py, arena.py: parse FRAME_HIST times,
  prof walkers, pacing/cap/settle lines per world window. Worth moving to harness/tools if the lead wants them.


## 12-01 ~04:50 (memory/CPU worker, fresh): (1) descriptor slot pool root, (2) boat-load hitch. Branch local/xslot2 (wt-xslot2) = play-rt12 4ddde909
### Prior art (slots)
| where | approach | shortcoming |
| VNV 986afd05/740222fc/8a73852b (SHARED/PARK/SAME_TABLES, off) | no-CBV fresh tables shared by a frame's lists, refcounted; parked to frame end; same records at another table reused on refusal | no-CBV only; their count: 516M of 656M slots asked were no-CBV re-makes |
| VIctory #562 (open, aycow) | immutable texture-SRV tables past the capped mirror shared across lists | title hit rate unmeasured (AMD 0 hits) |
| VIctory #2475/#1349 (open) | trim fresh tables to [first used, last used] | saves only leading unused |
| VIctory #3455 (open) | raw CBV reads in the translator (no CBV descriptor) | translator-wide, opt-in |
| VNV/miranda dynamic_slots_for | pool up to 2^19 on capped hosts by override | takes title slots |
- Our tables(): fresh when the table holds a CBV (256-B host alignment + snapshot at submit) or lies past the host's 737,855-slot copy of
  the title's 1,245,184-slot heap (log: "host view heap capped at 1000000 ... count=1245184"); deduped per list only.
- 213e954a VICTORY_SLOT_CENSUS=1: 5-s line "tables made afresh per frame by cause": made/slots, again by another list this frame, same list,
  slots below the lowest named, named. Run xsc (S user save, world+160; also CPU sampler VICTORY_PROFILE=125,195,5 for item 2) queued p2.
### Boat load (item 2), from existing logs (xpf1 X, r12u1 S; scratch boat.py)
- S r12u1 w+96-132: 5-s means 49-93 ms/f, card 35-70 % busy, card idle behind our submitting thread 20-58 ms/f. Submitting thread:
  lists' steps 22-64 ms/f (refreshes 8-28 of it), waits for flights 8-26 ms/f = ~1/f "a host copy of what a copy done on the card
  wrote" (card_steps::copied_read: a refresh of ANOTHER host copy of a card-copy's destination waits for the landing), guard waits
  (all threads) 4-75 ms/f. Calm after w+133 (steps 12, card 97 %).
- X xpf1: same shape + one ~820 ms full drain "lists in the air" at w+106 (inside "copies in the card's memory").
- Prior art for the copied_read wait: VNV a3c6f78f VICTORY_CARD_FORWARD (copy the card-copy's bytes into the other host copy on the card).
### Census xsc1 (213e954a, S user save, world+160; scratch census table)
- Peak w+120: 110,338 slots/f, most held 253,680. Constant view: 13,692 tables in 105,102 slots (again by another list 33 / 4,327 slots;
  same-list hits 9,377 / 548,713 slots saved; below the lowest named 10,943; named 70,954). Past the host's copy: 504 in 1,543. Reshown 0.
  Rest (~3.7k) = root SRV/UAV one-slot tables. Same shape all run (w+20: 71.9k slots, 68k CBV).
- => shared-table prior art (VNV, #562) does not apply (no-CBV only). 0e5a5f91 VICTORY_TABLE_TRIM (default on): leading unused slots out
  (-10 %); census also counts CBVs named per table. Run xtr queued. Root proposal: CBVs of a table in their own dynamic run (2nd base),
  other entries from the title's slots as in non-CBV tables (translator change).
### Boat-load CPU profile xsc1 (sampler w+84..154 aggregate; profsym.py/children.py in scratch, symbols ext/xsc1_sym)
- victory-submit 40 s CPU of 70: under Host::submit: shadow::wide 19 % (Batch::update, waits for helpers, Staging::refresh,
  nothing_new), texture Staging::refresh 11 % (digest 37 %, detile 15 %, copy_mapped 14 %), watch::ask_once 9 % (ask_ahead_held),
  stale_under_flights 7 %, Batch::flush 6 %, card_dirty 4 %, sl.interposer 4 %. Not time-resolved: xsp (boat vs calm windows) queued.
### xfw1 (eaa5dcb1 VICTORY_CARD_FORWARD, same env + sampler): DEAD at f3303 (~w+97, rc 139) IN THE CPU SAMPLER, not the change:
  stack victory_loader::profile::profile -> stacks::frames_of -> crash::unwind_into -> ntdll read 0xffff... (symbols ext/xfw1_sym).
  VICTORY_PROFILE=<from>,<to>,... can kill the game (xsc1 survived): use it only in throwaway runs. xsp (queued) uses it.
- Up to the crash the forward found NOTHING (0 forwarded, 0 refused) while ~0.2 waits/f were still named "a host copy of what a copy
  done on the card wrote": that name is the DEFAULT for any unnamed WHY_READ (host.rs blamed()); blocked_by's placed-copy path
  (a copy at its place whose destination a CPU step reads, place::read_by) is also unnamed. f5a644db names both. The boat-load wait
  is most likely the placed path (unproven until a run with f5a644db). CARD_FORWARD stays unproven (no case seen); keep it off a bundle.
## HANDOVER (memory/CPU worker, ~185k tokens, 12-01 ~05:50)
- Branches: local/xslot2 (wt-xslot2): 213e954a census (VICTORY_SLOT_CENSUS=1), 0e5a5f91 VICTORY_TABLE_TRIM default on (+census CBVs
  per table). local/xboat (wt-xboat) = 213e954a + eaa5dcb1 CARD_FORWARD (default on!) + f5a644db wait names. Tests: draw:: 6,
  descriptor:: 61, card_steps 8 pass; no T1/T3/T4 yet.
- Queued: xsp (213e954a, S user save, sampler split boat 138-172 s / calm 180-214 s -> ext/xsp1_boat.prof, xsp1_calm.prof; copy
  ext/VIctory/target/diag/victory.{exe,pdb} as soon as release/victory.exe.commit = 213e954a? NO: exe cache hit, the diag pdb then is
  NOT that build's; use ext/xsc1_sym (same sha)). xtr (0e5a5f91 trim + census, world+160).
- Next: (1) xtr: peak slots/held vs xsc1 (110.3k / 253.7k at w+120), refusals 0, CBVs named per table -> size the approved root
  (lead 05:4x: CBVs in their own dynamic run via a 2nd user-data base, other entries from the title's slots; gates T1, T3 CHANGED =
  descriptor plumbing only with identical pictures, T4; S+X user-save runs: peak held, refusals 0, faces/shirt/office by eye).
  Translator site: victory-shader emit/lower.rs ~13650 (table CBV reads via self.handle(.., (13, 0x1_0000))); host side draw.rs tables().
  (2) boat: run f5a644db (no sampler) to name the WHY_READ wait; profile split xsp: diff boat vs calm under Host::submit with
  children.py (profsym.py, children.py, boat.py kept in ext/xsc1_sym; children.py needs profsym.py beside it).

## 12-01 ~06:00 (memory/CPU worker, fresh hand-over)
### Item 1 DONE: sampler crash fixed at the root
- e8bb8f5f (local/xslot2) / bb8e487b (local/xunwind = play-rt12 + this one commit, for the bundle): unwind.rs, an x64 unwinder
  in which every read is checked first. Stack: only [rsp, end of the committed readable region there] (clipped to the TIB stack
  when rsp is in it). Images: only MEM_IMAGE mappings with every page readable, re-confirmed once per walk; function entries
  searched in the image's own .pdata, so no loader or function-table lock is taken while a thread is suspended. Used by the
  sampler, VICTORY_STACKS and the crash handler. Cause: xfw1 log, RtlVirtualUnwind2 read 0xffff.. (frame register).
  Named residual: an image unloaded by a running thread during one walk while the walk reads it through a junk pc.
- Tests: made-up frames (frame register, prolog under way, epilog, junk frame register, junk stack, unknown/looping data); live:
  equals the system walk on a healthy stack (debug+release); 20k junk stacks/registers between guard pages never fault, while the
  old walk on the same junk dies 0xc0000005 (ignored test). Prior art: VNV 43e89ba1 unwind_copy (still relies on ntdll's reads).
- xsp parked (.runq/parked). Re-queued on local/xsp2 6155dfde = xslot2 e8bb8f5f + f5a644db (wait names; NO CARD_FORWARD):
  xwn (S user save, census, no sampler, world+160: names the boat copied-read wait + trim data), xsq (same + sampler
  boat 138-172 / calm 180-214 -> ext/xsq1_{boat,calm}.prof).
### xtr1 (0e5a5f91 TABLE_TRIM) vs xsc1 (no trim), S user save; scratch slots.py (per 20 s world window)
| w+ | xsc1 slots/f | slots/table | held | xtr1 slots/f | slots/table | held | xtr1 CBV tables: slots(n) / named / CBVs named |
| 60 | 33.3k | 10.42 | 80.1k | 31.4k | 9.77 | 75.1k | 35.1k / 18.3k / 8.3k |
| 120 | 77.2k | 6.73 | 253.7k | 81.9k | 6.65 | 259.8k | 86.7k / 51.3k / 20.9k (2.23 per table) |
| 160 | 81.3k | 6.94 | 152.0k | 84.0k | 6.77 | 154.8k | 89.6k / 52.6k / 21.8k |
- Trim: -1..6 % slots/table; peak held unchanged (259.8k of the 262,144 pool = 99 %); refusals 0 both. CBVs are 24 % of the
  CBV tables' slots: the CBV-run split cuts those tables' dynamic slots by ~73 % (86.7k -> ~21k/f at w+120).
### xwn1 / xsq1 (6155dfde = xslot2 + unwind fix + f5a644db names, S user save, census)
- xsq1: sampler ran in both windows (boat 138-172 s, calm 180-214 s), no exception, stop at world+175. Its pdb is gone (target/diag rebuilt
  for another lane at 06:10; exe_cache keeps no pdb): NOT symbolizable. Next sampler run: queue a symbol-copy job right after it.
- xwn1 names the boat-load copied-read wait: "a buffer copy at its place, whose destination a step reads on the CPU" (place::read_by
  path), w+90-120: 1.4 / 3.4 / 6.1 ms/f (10-s means), 0x5000 bytes at 0x20be5c460 (also 0xd0 at 0x2144ffe00); NOT the card-copy landing
  path, so CARD_FORWARD (eaa5dcb1) is beside the point: keep it out. Which CPU step reads it (fill / texture refresh / host copy ...) is
  not named yet: scratch edit_readby.py names it (next run).
### Item 2 build (wt-xslot2, uncommitted at writing): CBV runs (VICTORY_CBV_RUN, default on, =0 = whole fresh tables as before)
- Translator: a constant-buffer read through a table (handle props 13, param root Table) finds its descriptor at
  index + (W >> 5) - (T >> 5): T = the table's own user dword, W = new host word USER_CBV_RUN (0x107) for that slot; dword 0 = the access
  is a fixed place a Cbv entry names, 1 = computed place / unnamed (host then spans the table as today). In heap_index + fetched_index,
  so Loaded/Phi/Select/per-lane all go through it. capsule replay + waterfall harness: W = table base (CBVs in place).
- Host: TablePlan.cbv_run per slot from the shader's user data. tables(): has_cbv groups no longer go fresh whole; a run is made with
  lowest = first Cbv descriptor, n = last + 1 (fixed) or today's [trim lowest, n) (computed); non-CBV entries go through table_entry
  (mirror, as non-CBV tables); runs write all views in their span (cache sharing with whole tables) but book-keep only CBVs.
  bind: table dword stays the title's for runs; W = run base, or the whole fresh base, or T where nothing was made (unchanged behaviour).
  Census: new causes "constant views' run" / "... read at computed places (whole span)".
- Risk to watch: +1..2 user dwords per CBV table slot -> "host root signature refused" (64-dword budget) count old vs new.
### Item 3 (boat load) from xwn1 counters, boat w+110 vs calm w+150 (scratch boatdiff.py: every 5-s line, boat/calm ratios)
| per frame | boat | calm |
| ms/f | 110.1 | 36.6 |
| preparing (submit thread) | 47.9 | 25.3 |
| title copies on CPU | 19.1 ms, 111 MB | 7.3 ms, 41 MB |
| texture uploads | 10.0 ms, 215 MB | 1.1 ms, 36 MB |
| lists' steps / refreshes | 33.7 / 13.5 ms | 12.3 / 6.0 |
| waiting for flights | 11.6 ms | 0.0 |
| texture refreshes (all threads) | 37.0 ms, 37 read through kernel, 12.4 first fills | 7.4 ms, 1.4, 0 |
| guards: lock waits all threads | 221 / 24.1 ms | 18 / 1.8 |
| guards: blocks made read-only / waiting / changed runs to send | 1299 / 19.2 ms / 29,416 runs 5.4 MB | 296 / 1.3 / 5,968 runs 0.4 MB |
- Reading: the boat is a streaming burst. Title DMA copies (111 MB/f) land in resource memory; we do each copy on the card AND in title
  memory on the CPU (place.rs: "title memory takes the copy at submission as well"), then texture refreshes read it back on the CPU
  (detile + upload 215 MB/f) and wait for flights where the copy is still in the air (the placed-reader wait). Guard churn (1.3k
  re-protects/f, 24 ms of lock waits) is the CPU writing the streamed data into guarded memory. None of this exists on the console.
- Root candidates (not built): (a) CPU copy of a placed copy only on demand (destination guarded, copied on first CPU read)
  instead of always at submission; (b) textures whose bytes a card copy wrote are made on the card from the destination's host copy
  (GPU detile) instead of CPU refresh after the landing; (c) guard granularity / batching for streaming writes. xcvs names the
  placed reader (41216810) to choose between (a) and (b). Profile (fixed sampler) still wanted: queue a sampler run + symbol copy.
### Item 2 results (2b6c1cc1 on local/xslot2; run build local/xcbv 41216810 = 2b6c1cc1 + f5a644db names + reader naming)
- Gates: T4 PASS. T3 CHANGED (all 4 frames, 661-794 textures each), EXPECTED and blind here: the replay tool (local/cgbase) replays with
  old/recorded user data, so the new host word USER_CBV_RUN is not supplied (STATUS: T3 is blind to descriptor changes). Change-set
  check: retranslated DXIL vs 4ddde909 differs in 1005-1199 of ~1250 shaders per frame, every differing one LARGER; dxc diff of one
  pair (010f09d6bae81e1a) = UserData 12->16 dwords + CBV heap index + (W>>5) - (T>>5), nothing else (only one pair disassembled).
  T1 (laptop): still RUNNING at 06:55 (waits behind another lane's lap gate); .gate/2b6c1cc1...all.
- xcvs1 (S user save, census, world+160, JUDGE COLD: pipeline library refilling): dynamic slots/f w+120 32.9k (xtr1 81.9k, -60 %),
  most held 145.6k (xtr1 259.8k of 262,144, -44 %), refusals 0, "host root signature refused" 0. Runs 2.4k/f (all fixed places: "wide" 0);
  3.6k/f CBV tables still whole = past the host's copy or reshown (next lever if needed). Pictures: office faces/shirt right
  (scratch cmp_office.png); cell f1518 washed out vs xwn1 but f1566 on matches: exposure transient at the cut in a cold run (by eye, 1 run).
- xcx1 (X): rc=124, NOT a CBV verdict: first run of the new translator, the driver pipeline library rebuilt ~2k pipelines at f978 for 5+
  min until the time limit (warm-up translates shaders, not PSOs). Library saved 05:46. Re-queued as xcy (same env, X 2560x1440).
  Note for the lead: any translator-changing build's FIRST run stalls like this; warm it (or a run) before a judged run.
- Open: xcy verdict (peak held, refusals, faces/shirt/office); T1; xcvs has the reader names for item 3 (grep "whose destination").
## HANDOVER (memory/CPU worker, ~200k tokens, 12-01 ~06:55)
- Item 1 DONE (bb8e487b local/xunwind for play-rt12; e8bb8f5f in xslot2). Item 2 built+gated as above; xcy queued (p2).
- Item 3: counters say streaming burst (table above); reader of the placed-copy wait is named in vg6_xcvs1.log (not read yet). Next:
  read it (texture refresh -> root (b), fill/host copy -> (a)); sampler run on local/xcbv for boat/calm + a job right after that copies
  ext/VIctory/target/diag/victory.{exe,pdb} into ext/<label>_sym when release/victory.ref names 41216810 (the pdb is lost otherwise).
- Scratch tools (session scratchpad): slots.py (slot/census table per 20 s), boatdiff.py (boat vs calm ratio of every 5-s line).
- READER NAMED (xcvs1): all 51 placed-copy waits are "a fill of upload memory (constants) reads on the CPU": a CBV snapshot fill
  (Step::Fill) reads bytes a buffer copy at its place in an EARLIER, still-flying list writes. VICTORY_PLACED_FILLS covers only the
  same list (HostList::constants_placed). Root fix candidate: the fill reads on the card from the destination's host copy across
  lists (extend constants_placed / card_steps fill path to placed destinations in flight) instead of waiting for the landing.

## 12-01 ~07:20 (memory/CPU worker, fresh hand-over)
### Item 1 (CBV_RUN verdicts)
- xcy1 (X, 41216810, census, w+160): peak held 142.0k of 262,144 (54 %), refusals 0, root sig refused 0; faces/office/counselor/
  Lucia/boat right by eye (scratch xcy_sheet.png). 94.0 ms/f p99 451 is the BOAT window (stop w+160 -> speed window w+99..159),
  not comparable with the w+280 X runs (45-55 ms/f, calm window). X A/B queued: xcz = same exe, VICTORY_CBV_RUN=0.
- T1: the 06:21 lap gate of 2b6c1cc1 died with the old session (no lap.sh process, log stopped 06:21). Re-run on local/xcbv
  df109f49 (contains 2b6c1cc1): PASS (.gate/df109f49...).
- T3 made meaningful: df109f49 (local/xcbv) --retranslate writes <hash>.words (each user dword of the new shader as the
  recorded dword: host words past a run word shift down one per run word; the run word = the table's own dword).
  Replay tool local/rgtool 77ae05f7 (= cgbase b086a69f + 1): reads .words, widens the user-data root constants of the
  recorded root signatures (b0 space 0 by visibility), sets the arranged dwords before each draw/dispatch of such a
  pipeline from a shadow of the recorded root constants and sets the recorded ones back after. No .words: as before.
  Queued: rgate-df109f49c with RG_TOOL=local/rgtool (job added by hand: replay_gate.sh queue does not pass RG_TOOL).
  Expect IDENTICAL pictures (W = T makes index + (W>>5) - (T>>5) = index).
### Item 2 (boat-load flight wait)
- Reading the code: the wait is within ONE submission. A copy at its place (Step::Placed) whose SOURCE flights in the air
  may write (Waits::ForReaders) is not done in title memory at submission; any CPU step of the submission reading its
  destination waited (place::reader, order-blind). card_steps did not take such fills (their own bytes are not under
  flights' writes -> not "asked"), so cut_for never cut. Latent: when card steps were taken for other reads, late_blocked
  was skipped and such a fill read title memory without the copy.
- b208d4dd (local/xread = xcbv df109f49 + 1): VICTORY_PLACED_READERS (default on, =0 as before): reader counts only steps
  behind the copy (unless flights write the destination itself); does_of asks the card for a fill behind such a copy, so
  cut_for cuts behind the copy's list and the fill is done on the card behind it (existing stage-2 path). Same-list
  readers wait as before. Counter: card steps line "... cut behind a copy at its place".
  Test a_fill_behind_a_placed_copy_cuts_the_submission (WARP, own process) passes on and =0; existing ones pass.
- Upstream: Fayberr df01b38b redirects a TAKEN fill behind a placed copy to the copy's source (avoids the cut; does not
  take un-asked fills = our case); XaviFortes 5e6fec2 unrelated hack; cool_fox e2eec20 naming only.
- Guard lock: watch.rs GUARDS RwLock (WAITS[3]): boat w+112-123 xcvs1 292-424 waits 34-52 ms/f all threads (calm 24-31,
  2.7-3.8 ms). Holders not named yet: needs a sampler run (VICTORY_PROFILE) + symbol copy.
- Queued: xrs (S user save, b208d4dd, census, w+160).
### 08:00 results
- xcz1 (X, same exe, VICTORY_CBV_RUN=0): most held 255.8k, refusals 0.06/f ("made after waiting for landings 0.83 (51.8 ms)"),
  132.3 ms/f, worst 5.06 s, p99 1146 vs xcy1 (on) 142.0k / 0 / 94.0 / 0.79 s / 451. One run a side; the slot counter agrees.
- T3 rgate-df109f49c (tool rgtool 77ae05f7, 1010 pipelines arranged, 0 left): vs the cgbase baseline CHANGED 46-50 textures
  (was 661-794), and C10 "FAIL" = only the tool's new WARN line (fixed: d908785e makes it a note). The parent play-rt12
  4ddde909 is itself CHANGED vs that baseline; vs the parent's own run (rec_diff with the baseline mask): 1/5/6/4 textures,
  tiny (NaN counts, zero %). Queued rgate-parentaa (scratch parent_aa.sh): a 2nd replay of 4ddde909 with rgtool kept as
  runs/4ddde909d.rgtool (lead's runs/.t3 put back) = the parent's A/A. Then re-run the candidate with rgtool d908785e and
  compare candidate vs parent (same tool) under the parent's A/A.
- xrs1 (S, b208d4dd, COLD cache built before the speed window): boat w+100-140 placed-reader waits 39 lines -> 0, submit-
  thread "waiting for flights" 5.94 -> 0.79 ms/f (xcvs1; max 62 -> 11), cuts 0.44/f, card fills 96 -> 142/f, guard lock
  waits 33 -> 18 ms/f; 50.4 ms/f p99 236 >100ms 90 (xtr1 49.7/258/73). Pictures right by eye (scratch sheet_vg6_xrs1.png).
- Queued xrp (scratch xrp_job.sh: VG6_EXE_CACHE=0 rebuild of b208d4dd + VICTORY_PROFILE boat/calm, then symcopy.sh copies
  diag exe+pdb to ext/xrp_sym; release/victory.ref's first field is the REF NAME, use victory.exe.commit).
- Lead 08:30: compare VNV (trustno1-coder/VIctory-NVIDIA, ext/trustno1) PRs with xrp's lock holders before designing:
  #3943 memory::ready MEMORY mutex (off-lock prefilter + lock-free warm path + batched land), #4393 pool sweep releases
  outside allocator locks, #4143 xmem map_aliases_by_page drops the global remapping lock for the read-only source check,
  #4294 Shadow::copy_stale early exit (no journal writes + all pages taken), #4340 WC no-back ranges resend only changes.
  All OPEN. None touches watch.rs GUARDS (our 18-52 ms/f counter); they matter if xrp shows MEMORY / pool / remapping waits.
### 08:50 boat lock holders (xrp1: b208d4dd S user save, sampler boat w+95-129 / calm w+137-171; ext/xrp1_{boat,calm}.prof,
symbols ext/xrp_sym; scratch guardprof.py / wlock.py use xsc1_sym/profsym.py)
- GUARDS write-lock waits: boat 76 samples vs calm 5 (per sample count 25x). Holders under the write lock in boat: the
  title's view mapping hooks (xmem map_or_not / unmap -> watch::title_memory_remapped / _unmapping / _changed,
  views_mapped; unguard / change_over = VirtualProtect under the lock): 42 samples vs 6 calm. Waiters: Shadow::update_free
  (victory-wide), Memory::bring (victory-list), sync_heaps, xmem::apply (title thread), dstorage.
- The bigger fact, xmem stats line (per 5 s): boat w+96-137 the title maps 2.3-4.2k pages/s and its mapping calls take
  up to 981 ms/s (longest 944 ms ONE call; calm 16-28 ms/s, longest 3-50 ms); waits ms/s: views (PHYSICAL mutex: title
  mapping threads serialised) up to 415, GPU-side notes (our watch hooks) up to 307. The system calls themselves are ~10x
  slower per call in the boat: unmap 62 us (calm 12), split 65 (9), map 87 (6). Reading: the kernel's address-space lock
  (VAD / working-set push lock) is shared by the title's MapViewOfFile3/UnmapViewOfFile2/VirtualFree(split) and our
  VirtualProtect (guards: 1.1-3.2k blocks re-protected a frame in the boat) + GetWriteWatch askings (1.3-1.7 GB/f). Not
  measured directly yet (needs ETW or a VirtualProtect-count A/B); the 944 ms single call = a title-visible hitch.
- VNV PRs vs this: #3943 (memory::ready MEMORY mutex) is a steady cost here (memory::ready <- draw::State::bind waits 1.0 %
  of calm samples, 0.5 % of boat), not the boat root: a calm-speed lead for the list threads. #4143 has no counterpart
  (our xmem has no map_aliases_by_page pre-check). #4393 (pool sweep), #4294 (copy_stale early exit), #4340 (WC resend):
  no pool / copy_stale frames among the boat's waits; not this root.
- Next (proposal, not built): (1) A/B the address-space-lock reading cheaply: VICTORY_GUARD_REST=3000 (blocks a fault
  opened stay open 3 ms; fewer VirtualProtect) on the same exe, counters = xmem unmap/map us per call + guard waits;
  (2) if it holds, the root fix is fewer protection changes for streamed view memory: e.g. the title's mapping hooks
  leave freshly mapped views unguarded until the first asking that needs them (no protect at map time), and kernel_writing
  / views_mapped open blocks in one VirtualProtect per run outside the GUARDS write lock (claims as port #6 does for faults).
## HANDOVER (memory/CPU worker, 12-01 ~09:10)
- Branches: local/xcbv df109f49 (= CBV_RUN 2b6c1cc1 + reader names + --retranslate <hash>.words); local/xread b208d4dd
  (= xcbv + VICTORY_PLACED_READERS); local/rgtool d908785e (= cgbase b086a69f + T3 tool arranging user data + note fix).
  Worktrees: ext/wt-xslot2 (on local/xread), ext/wt-rgtool.
- Item 1 CBV_RUN: X A/B same exe (xcy1 on / xcz1 =0): held 142k / 256k, refusals 0 / 0.06/f, 94 / 132 ms/f, worst 0.8 / 5.1 s.
  T1 PASS (df109f49). T3 with rgtool: C10 as the baseline; CHANGED vs cgbase baseline (parent play-rt12 4ddde909 is itself
  CHANGED vs it). Against the parent (rec_diff, baseline mask): the parent's own A/A (runs/4ddde909d vs .rgtool) changes 1-4
  textures, the candidate's A/A (runs/df109f49c.run1 vs df109f49c) 0-4; NOT IDENTICAL: two textures differ from the parent in
  both candidate runs and in neither parent A/A: gs2_cell #34570 1280x5120 f53 (NaN count 2777172 -> 2776398, from cut
  214:96) and gs2_water #43251 1280x720 f26 (zero 64.9 -> 63.7 %, from 213:131). Next: name their writing pass (rec_diff
  report runs/df109f49c.run1/rec_diff_vs_4ddde909d/) and check whether it reads a CBV through a table at a computed place
  (dword 1 run = whole span) or whether the pass is nondeterministic (a 3rd parent run).
- Item 2 flight wait: b208d4dd PLACED_READERS, xrs1 S boat: placed-reader waits 39 lines -> 0, submit flight wait 5.94 ->
  0.79 ms/f, cuts 0.44/f, pictures right. Not yet run on X (queue an X user-save run of local/xread).
- Item 2 guard/lock: CAVEAT: xrp1's huge xmem numbers (981 ms/s, 944 ms call) are SAMPLER-INFLATED; without the sampler
  (xrs1) the boat's title mapping calls take 124 ms/s (max 262, longest 42 ms; calm ~20), unmap 29 us, map 10 us per call;
  guard lock waits 17 ms/f; 1264 blocks re-protected/f. The holders from xrp1 still stand (our xmem mapping hooks hold the
  GUARDS write lock while changing protections). Probe xrh1 (VICTORY_GUARD_HOT=250, probe only): re-protects -5 % (1199/f),
  mapping per call and guard waits unchanged within one run: the knob barely moves protections, so the kernel-lock reading
  is NOT confirmed or refuted by it.
- Lead's fix spec (12-01 ~08:50), not started: protection changes for remapped title views outside the GUARDS lock,
  batched per view as one VirtualProtect over the whole range per remap; re-arm lazily on the first GPU use (per the
  dirty-tracking research ranking). No tuned numbers. Sites: watch.rs title_memory_remapped / _unmapping / _changed /
  views_mapped (guards() write lock + unguard/change_over), kernel_writing; port #6 claims (Claims::wait_for) are the
  existing pattern for changing a block's state under the shared lock.
- VNV PRs (lead 08:30): #3943 MEMORY mutex = steady calm cost (memory::ready waits 1 % of calm samples): calm-speed lead;
  #4143 no counterpart; #4393/#4294/#4340 not on the boat's wait paths.
- Scratch (session scratchpad, may vanish): slots.py, guardprof.py, wlock.py, symcopy.sh (reads release/victory.exe.commit),
  xrp_job.sh (VG6_EXE_CACHE=0 rebuild so the pdb matches), parent_aa.sh, cand2.sh. Symbols: ext/xrp_sym (b208d4dd).
- Nothing of mine queued or running.

## 12-01 ~09:40 (memory/CPU worker, fresh hand-over #2)
### Item 1: T3 gs2_cell #34570 = a REAL change (not noise), being named
- Replays (scratch cellbis.sh, ext/rec/gs2_cell/bis/, tool rgtool d908785e, no debug layer): #34570 is the shadow-map
  atlas (D16, 4 cascades of 1280x1280, lists 159/161/163/165). P (parent shaders) = P2 (A/A) at every cascade; C
  (candidate) equal through 161:2805, differs at 163:2099: 1754 texels, rows 3579-3673, x 0-344 (cascade 3), depths
  that change a lot (e.g. 65535 -> 4003): different geometry, not rounding. Every non-.words shader of 159-165 is
  byte-identical P vs C; the 34 .words shaders differ only by the run arithmetic ((T+k)>>5 + (W>>5) - (T>>5), W=T in the
  replay) and the user-data size 16->20 (checked d70d71e1, db875f50 with scratch llnorm.py).
- Single-shader hybrids (P + one C shader + its .words) so far all = P: the change needs more than one candidate shader
  (pipeline pair / shadow of arranged words across pipelines?) or is in the tool's arranging. Running.
### Item 2: guard fix built: local/xguard 06b3e63a (= xread b208d4dd + 1)
- xrs1 boat vs calm (w+100-140 / 141-160): blocks made read-only 1340 / 325 /f, opened by ourselves 42 / 10, guard waits
  10.3 / 1.6 ms/f, changing protections 6.8 / 3.0 ms/f. xrp1 boat profile under xmem's hooks (73 samples): waits for
  GUARDS 17, texback::invalidate Vec::retain scan (all tickets, twice per page) 17, views_mapped unguard 6, views_gone 6.
- Fix: unguard opens runs with one VirtualProtect where VirtualQuery shows one read-only region (VICTORY_OPEN_RUNS);
  views_mapped under Remapping does bookkeeping under the lock, puts the runs in Guards::changing, protects after the
  lock (VICTORY_OPEN_AFTER_LOCK); faults meanwhile wait via came_back. Re-arm stays lazy (next refresh). New counters
  on the asking line: protection calls opening / making read-only, blocks opened after the lock.
- Queued: xgs (S, w+160), xgx (X, w+160; also covers local/xread on X = item 3).
