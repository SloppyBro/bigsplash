# vnv lane (11-29): upstream eval of trustno1 VIctory-NVIDIA v2026.11.29.01
- Ref: local/vnv-1129 = 829188e9 (tag fetched from ext/trustno1, fetch only). Not CGBJ lineage (no f4b48ad): base is
  foxhound (02fc18a, 11-26) + ~1700 commits / 490 PRs. Builds with our vg6_build (diag profile, diagnostics feature).
- Switches: RT = VICTORY_BVH_BUILDER=1 (F1 RAY TRACING); DLSS = VICTORY_DLSS=1 + VICTORY_DLSS_MODE=quality (not
  VICTORY_DLSS=quality); FG = VICTORY_FRAMEGEN=1 + VICTORY_FRAMEGEN_X; profile = `--console series-s` +
  VICTORY_MENU_CONSOLE=series-s (default Series X 1440p native: VICTORY_NATIVE_1440P=1). F1 file victory-settings.txt
  under VICTORY_HOME; F2 = WHAT LIMITS FPS (VICTORY_ADVISOR). `victory play` adds a default set (apps/victory/src/play.rs
  SETTINGS); `victory run` (our harness) does not, so runs pass it: lanes/vnv_env.txt (+ VICTORY_HOME=ext/vnv_home,
  TITLE_WATCHDOG=0, D3D12_BACKGROUND=0 as in our play env). Note the shipped set leaves out face relocation + heat haze
  (VICTORY_LEAVE_OUT) and has VICTORY_AMBIENT=0.8 (inactive while the builder runs, except frames it rests).
- 11:20 vnv job raised p3 -> p1 by hand (rtperf p1 jobs kept passing it since 10:14; lead-asked eval).
- 11:58 vnvus queued p1; vnvpus raised p3 -> p1 (same reason).
- Diag build: the tag fails --features diagnostics (copystat.rs mb() out of scope; host.rs local `timing` shadows
  fn timing()). local/vnv-1129-diag 3c1a5d01 = tag + 4-line fix (worktree ext/vg6-vnv). Runs use it.
- Warm state (lead): vnv1 COLD (shader cache 0 hits/3087 misses: the offline warm keys differ from the run's switches;
  2562 pipelines made, 2411 at once) -> speed not counted. vnv2 warm (3125/40, <=2 being made), vnvus1 warm (3142/49,
  168 made, <=3 at once). Ours rtpon01/02 + vnvpus1 warm (all hits, pipelines loaded).

## How its RT works vs ours (code + PRs, read only)
- Same model as ours: no DXR. Title's builder (53 compute programs from XboxBvhBuilder.dll) + title's traversal compute,
  only image_bvh*_intersect_ray emulated in DXIL, memory by address through the 64 KiB page directory (memory.rs);
  late wait = the same fxceless mechanism (stage 3 by default with the relay) in both trees.
- RT PRs in the release: #328 MEMORY_NEAR (walker page-lookup reuse, on); #1062 (59e7a013) MEMORY_OWNED (arena writes
  told, kernel not asked; on); #1504 WAVE_FOLDED (wave64 exact on 32-lane: 34 refused programs incl. ScreenProbes
  TraceRays_BVH_*ShaderBinning, hair shadows, tree culling; on); #1700 the builder's 3 wave64 programs (vnv's builder
  did not run on NVIDIA before: missing=3 of 53; ours ran all 53 already); #403 32-lane builder lowering + GPURT
  node answer (ours has it, cg-rt); #718 BVH_SIZE_ANSWER (compacted sizes answered at the call, dxr.rs); #1440 miss
  asks no memory; #971 arenas own budget; #625 bounded scans; #1809 bindless reads in RT shaders; #47/#1592 opt-in
  (builder-off only / ambient band, off). No hit-allocator or BVH-builder algorithm change.
- Their "9-14 -> 25+ fps" has no before/after run in the PRs; the speed items above are #328 (card) and #1062 (CPU).
  Measured here (last 60 s, frm.py): our kernel write-watch askings 5.8 GB / 5.9 ms a frame vs vnv 1.9 GB / 3.6 ms.

## A/B (same PC, Series S, RT on, DLSS Q 720->1080, FG off, STOP_AT f3100; judge ms/f, frm.py card busy last 60 s)
| run | save | ms/f | prep/back | card busy | VRAM | wall R/B | real window |
|---|---|---|---|---|---|---|---|
| ours rtpon01 / rtpon02 (play-rt3, warm) | menu | 100.2 / 47.8 | 29.6/6.2, 26.5/5.7 | 116 / 43 | 14.9 / 14.6 GB | 1.26 / 1.48 | 0.78 / 0.90 |
| ours cg-rtfast (+#328, rtperf) rtf31/33, rtppo x3 | menu | 41.3/39.2, 44-45 | 27/5.6 | ~35 (rtf12) | 14.4-14.7 | 1.95/1.62 | - |
| vnv2 / vnvw1 (warm) | menu | 49.6 / 50.2 | 31.9/10.4, 31.7/10.6 | 36 / 37 | 13.7 / 13.3 | 1.45 / 1.19 | 0.92 / 0.89 |
| vnv1 (cold), vnvc2 (half cold, builds beside 70%) | menu | 45.1, 52.7 (not counted) | 29/11 | 33 | 10.7, 11.9 | 1.04, 1.03 | - |
| ours vnvpus1 / vnv vnvus1 (warm) | user | 80.3 / 97.7 (5 s medians 68 / 50; vnv sits at the 33 ms cap, then 0.4-2.9 s stalls at the end) | 35/5, 24/5.5 | - | 13.6 / 13.2 | - | - |
- Device lost (0x887A0005 "suspended", tdr=0): vnvx1 (Series X default profile, f1601; 92.7 ms/f before) and vnvm1 (Series S, warm,
  f1245), back to back, both on the shared ext/victory_vg6 cache whose pipeline library vnv rewrites under its mapping
  ("replaced the file under the mapping 1 times"; cause not read further). vnvc1/2 on a private cache: no loss.
- Picture (sheet ext/shots/sheets/vnv_ab.jpg): window scene, bunk notes (cream), Lucia's eyes, hair, counselor: equal.
  vnv worse: rainbow glitter on the first shot after load (vnv2 f852-900; ours clean; both white out once after), the diner phone
  shot unlit (f1012 vs ours f1249). Office (user save): vnv background black, ours lit wall; console office_690 is dim
  between the two. Shipped vnv leaves out face relocation (no face fault seen in these shots).

## Verdict (11-29 13:25)
- Not faster than ours where ours is healthy: warm vnv 49.6/50.2 ms/f vs our fast mode 47.8 (play-rt3) and 39-45
  (cg-rtfast). Its card is lighter (36-37 vs 43 ms busy; ours with #328 ~35) but its CPU heavier (prep 32 + back 10.5
  vs 27 + 6): CPU-bound. It showed no slow mode in 2 warm menu runs (ours: rtpon01 100, rtf32 146). VRAM 1-1.5 GB less.
- Not more correct: menu scenes equal; worse on load glitter, device losses 2/7, diag build broken. Do not rebase.
- Ports, biggest first: (1) #328 MEMORY_NEAR: done in cg-rtfast, card -7 ms/f (fast mode 48 -> 39-45 ms/f).
  (2) #1062 MEMORY_OWNED (59e7a013): kernel askings 5.9 -> ~3.6 ms a frame measured, author -4..5 ms prep: expect
  -2..4 ms/f once CPU-bound. (3) #718 BVH_SIZE_ANSWER (+#1413 BVH trace summary): compacted sizes answered at the
  builder call; ours has only SIZES_WAIT (off). A test for rtperf's slow mode (stale sizes -> copies over neighbours
  -> long walks is a hypothesis, not read): if it is the cause, slow runs 100-146 -> ~45 ms/f.
