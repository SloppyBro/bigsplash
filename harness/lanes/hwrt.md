# hwrt lane (11-30 night): should hardware DXR replace the emulated intersect/walkers?
Base local/play-rt11 200690d2. No port made (verdict below); the PR diff is in our repo as refs/remotes/trustno1/omain
(git diff ffdc55fa^1 ffdc55fa). A trial 3-way apply on a scratch worktree (removed) gave the conflict count below.
Host card here: RTX 4080 SUPER 16 GB, driver 621.24.

## Prior art (read only, nothing run). Stars/state as of 11-30 22:00.
| impl | approach | approximated / deviates from console | known bugs | adoption |
|---|---|---|---|---|
| dakisback2/VIctory-Nvidia-Linux (85b0b11b, ecc49d5b, 72f8316a, 5485daf7 "lift all 461 BVH queries") | origin of the VNV design (vkd3d-proton on Linux) | same family as VNV | no issue tracker activity | 0 stars |
| Yorivel/VIctory-NVIDIA native-rt-wip (VNV #1370 thread) | native DXR beside the console builder (BVH_NATIVE), traversal of 8 known programs replaced (list KNOWN); reads the hit triangle's real vertices from title memory via a pool of each build's index/vertex addresses; instance masks per loop | exact normals; known-program list | closest-hit GI/reflections ~1 s/frame for 2.6 M rays (open) | 1 star |
| maren-halv/VIctory-Fast 2472db1 | DXR 1.1 RayQuery + builder suppression + copy-back tripwire | not read in detail | nvrtum64.dll AV on entering 3D on RTX 5080 (#1370) | 61 stars |
| mrvdkpro/VIctory-NativeRT | ideas taken by VNV (index clamp, NaN vertices) | - | own README: crash 1 run in 3 | 1 star |
| Whiplash-AMD hwcopy.rs (VICTORY_HWRT=2) | title builder RUNS; host decodes the console BVH it wrote (leaves -> triangles, instance nodes -> DXR instances), one known program patched to RayQuery, hit put back as console values (node/leaf pointers, t, barycentrics) | non-opaque leaves (~7 %) not done; one program only | the patched program traced 0 rays in the world: no picture/speed change | 1 star; their timing: trace programs ~4 of 90 ms |
| vkd3d-proton | host DXR -> VK_KHR_ray_query/pipeline; no guest BVH | - | - | 3k stars; only relevant as the Linux carrier |
| console emulators (Xenia, RPCS3, Ryujinx, academic Vulkan-Sim) | none maps a guest BVH to host RT (web search 11-30) | - | - | - |


## Prerequisites vs our base (step 0)
- Divergence: merge base 0a435665 (11-25); VNV 3062 commits ahead of it, ours 363. PR = 14k lines (hwrt.rs 4.8k,
  rayquery.rs 7.6k, xboxbvh.rs 185) + ~1k lines of hooks in 20 files; 3-way apply: 56 conflict hunks (lower.rs 10:
  our paired wave64 mode vs their meetings; shader_cache 8; descriptor/host 6; opt.rs 6; emit/mod.rs 6).
- Host deps missing in ours: shadow::find (title memory by address), watch::materialize, list::external (ours has
  with_host_state), barstat; dxr::note_answer/shape_key come with the PR's dxr.rs (applied cleanly).
- Under HW RT our translated XboxBvhBuilder, BVH_SIZE_ANSWER, walker rebind/WALK_CACHE and RT heap low (XMEM_RT_LOW)
  are all bypassed (the DLL is replaced); no conflict, but none of our A1 fixes carry over.
- 9a427c14 (UNIFIED copy-back off) is VNV memory-model specific (we have no UNIFIED_BACK); their flicker note means
  DXR lighting depends on GPU-written title data reaching the host structures: same risk class as our office flicker.

## Speed ceiling (instead of a port first)
HW RT can at best remove walker + builder card time (RayQuery and host BLAS builds/refits cost > 0). Ceiling = same
build with RT work gone: play-rt11 200690d2, user save S, FG off, VICTORY_BVH_BUILDER=0 VICTORY_BVH_MISS=1 (node test
misses at once), else as p11ua1 (runs hwoffa1/hwoffb1, switches_smoke.sh, p2). Picture is RT-less (not judged).
- Base RT on (p11ua1/p11ub1, judge window): 42.9/43.6 ms/f, prep 24.2/22.6, gpu wait 4.9/7.2; frames p50 35.9/35.8,
  p99 113.9/116.3, 1% low 7.87/8.12 fps. Cut stretch (fh.py, 5-s windows) at world+110..135: p50 65-130 ms, worst
  480-670 ms; steady windows after it p50 29-35, p99 86-100 (a ~90-100 ms hitch ~1 % of frames, cause not read).

- Ceiling RT off (hwoffa1/hwoffb1): 34.6/35.7 ms/f (-8.1, -19 %), prep 23.1/23.9 (unchanged), gpu wait 1.1/1.4;
  frames p50 31.1/30.4 (-5), p99 74.0/82.4 (-37), 1% low 11.41/11.46 fps (+3.4). Dropped 114-122 draws + ~536 indirect
  a frame = the builder's programs, refused with BVH_BUILDER=0 (expected; they are RT work). devlost 0 both.
- Cut stretch RT off: world+113..129 p50 39-70, worst 270-580 ms (RT on 65-130 / 480-670): the cut spike is mostly NOT
  RT; RT adds to it. Steady p99 RT off 60-95 vs RT on 86-100.
- Reading: with RT gone the frame is prep-bound (23-24 ms prep, gpu wait ~1). HW RT lands between 35 and 43 ms/f
  (RayQuery + host BLAS builds/refits are not free: #4323 reporter measured lifted HW RT 76.6 vs RT off 52.1 ms on his
  tree, structures alone -2.7 ms). Upper bound of the whole stream: -8 ms/f mean, -37 ms p99, no cut-spike fix.

## Verdict (11-30 23:35)
Not now. Gain bounded at -8 ms/f (and the frame then waits on prep); the port is 14k lines + 56 conflicts on a tree
3062 commits away; upstream has an open device removal on our exact card + driver (#4323); as merged it needs three
band-aids the user rule forbids (synthetic normals, forced misses, budget-masked instances) and upstream saw MORE
lighting flicker under HW RT (9a427c14). Cheaper ways at the same -8 ms: walker per-step cost (reserved mirror,
xresearch dxil_limits s.2.4) and the CPU memory model (A), which is the limiter once RT cost goes. Revisit when #4323
is fixed upstream and a per-step walker fix has been measured; follow the design below.

## Design we would follow (if any)
Lift-to-RayQuery is the right mapping (the title's own RayQuery). NOT acceptable under the no-band-aid rule as merged:
(a) synthetic triangle vertices, (c) forced miss for unlifted loops, (d) budget-masked instances. Correct versions:
(a) read the hit triangle from the build's own index/vertex copies (Yorivel), (c) refuse HW RT for a program unless all
its loops lift (keep the console builder for the rest, or no HW RT), (d) build on request like the console (no mask).

## 12-01 RT-speed decision for Series X (rt-speed worker; no run queued: profxc1 already on disk, EFFICIENCY RULE)
Source: ext/vg6_profxc1.log (local/prof 0e12d532, X 960p->1440p, user save, FG off, VICTORY_PROFILE=1 on in A
segments). Parser: scratchpad profpass.py (top-16 lines only: the profiler prints 16 passes per 5 s, prof.rs .take(16)).
- Steady world windows (00:23:09-00:25:19 UTC, 19 lines): card stretches median 38.2 ms/f (31-71); walkers median
  9.7 ms/f (4.4-20.4) = ~25 % of card: f22a76fc (TraceRays, screen probes) 1.4-6.5, 6d7fe774 1.6-6.5, b58eb3ca 0.6-2.2,
  36f04a4e 0.4-2.0, 3592426e 0.3-2.1, a1b20bc4 (RTDistantShadowTrace) 0.4-1.6.
- Spikes = walkers: after world load 00:20:55-00:21:16 f22a 13-82 ms/f (walks 36-88 of card 52-116); the cut 00:22:58-
  00:23:04 walkers 85-100 ms/f of 116 (f22a 44-60, a1b2 17-25, 6d7f 15-22). = cpu.md A1 (walks over unbacked
  GPU-heap pages read as zeros) and A2 (title asks more rays; our per-ray cost amplifies).
- Builder: no single stage ever above 0.05 ms in a top-16 line (5279ae36, 5062bc7a, ffd93c8a 0.04-0.05); total from
  rtpt5 GPU_TIMING (serialized = upper bound) 0.7-0.9 ms/f. Ours: argument clamps 1.06 ms/f (all indirect, not RT only).
- Consumers (resolves, inject/filter, irradiance cache Shade a53a7977 0.2, light mixer) stay under every path: not counted.
- Frame: RT costs 11.6 ms/f (xbxc1 52.4 vs sxoff1 40.8) ~= walkers 9.7 + builder <=1 + CPU-side RT work.

Upstream (gh, 12-01 01:40): #4323 OPEN (last 11-30 22:49; 4090: LIFT=0 also dies -> structure side, not the lift;
not memory pressure; no TDR event). Candidate fix PR #4337 OPEN (+1065/-852): TLAS remap table filled from as_map
written at RECORD time, so a top level could name a BLAS whose build was not yet SUBMITTED; fix publishes per address
at submit. Author: 4/4 losses before, 0/7 after, not an isolated A/B; KruIN689 (5080) 0 losses with or without it
(can't show the fix), HW RT X native 1440p 24.7-28.2 fps. Also open: #4170 wave64/bvh32 lift (+2.1k), #4144 BLAS/TLAS
overhead (+2.1k), #4578 bound decoded meshlet cache 256 MB (#4314 VRAM growth). #4338 big-program aside (opt-in).
dakisback2 / Yorivel native-rt-wip: no commits since 11-29.

Estimates on this data (X, ms/f; frame ceiling with RT gone = 40.8, prep ~23):
| path | removes | adds | lines / days | expected X | risk |
| (a) faithful HW RT | walkers ~9.7 steady + spike walks; builder <=1; builder CPU work (SIZE_ANSWER, faults) | RayQuery ~1.5-3 + BLAS builds/refits (33-36 refits/f) ~0.5-1.5 card; CPU decode of meshlet/quant24 at stream-in; ~0.75-1 GB card (746 MB BLAS on 4090 + decode cache) at 93 % card use | port 14k + #4337 1k + our faithful parts (real hit triangles, refuse-unless-all-lift, build on request, post-loop BVH reads answered from real data) ~3k: 8-12 days | ~42-46 (-6..-10), cut/load spikes mostly gone | high: #4323 fix unproven, memory fit, upstream flicker 9a427c14, A1 fixes bypassed |
| (b) mirror buffer (+A1 backing) | 2 of 3 dependent loads per step: -25..-45 % walker (model; WALK_CACHE -14 % n.s. is the only measurement) = -2.4..-4.4; A1 backing removes the load-time long walks (p99) | tile-mapping updates on directory fills; fallback path for PC-memory pages | 800-1200 + 50-100: 4-6 days | ~48-50 (-2.5..-4.5), spikes shrink, load spike gone | medium-high, exact semantics |
| (c) both | not additive for walkers; mirror then also serves builder-free by-address title compute | | sum | ~42-46 | |
Neither reaches 33 ms alone: the CPU memory stream is required in every case.

## 12-01 step 1 (lead: after-load spike by root cause; then mirror). Branch local/bvhgeo (wt-bvhgeo) off local/prof 0e12d532.
Question (xmem xmt1): does a leaf's geometry number index its element's own geometry table or the batch's?
- Builder ISA: f6e47efa (build vertex stage, one dispatch per geometry) writes leaf dw12 = record dword +0x6c | 0x80,
  index buffer from record +0x30 (packed header read at its +0). 5062bc7a (update vertex stage) takes the structure at
  record +0x20 and the 32-byte geometry table at record +0x28 and indexes table[leaf number] with no element offset =>
  the table it is given must be the element's own (per element), as the semantics require.
- Empirical check (diag 1, VICTORY_BVH_TABLES=1): each f6e4/5062 dispatch's record (root view 0) read at recording
  and checked against the call that named the structure/index buffer: leaf number = position in structure vs batch;
  update table = element's geometries / a run of its own call's / another call's (stale) / none.
- bvt1 (a61f9306, X env, user save, world+60; ext/vg6_bvt1.log; 51.4 ms/f, p99 230, alive):
  (1) Every f6e4/5062 record (root view 0) reads ALL ZEROS in title memory at recording (12.6k + 5.5k dispatches/200 f):
      the records are GPU-written (an earlier builder stage) or live in memory the CPU side does not mirror. The CPU-side
      table check therefore cannot answer; an empirical answer needs a card-side read (copy the record + table to a
      read-back at the dispatch, or a translator note at 5062's desc load).
  (2) Lineage with copies followed: updates whose source came via COPIES always pass the geometries their leaves were
      built from (4530/6293/3544/1206/1194/1204 per 200 f). Updates of directly BUILT sources pass DIFFERENT index buffers
      446/557/278 per 200 f in f1014-1614 (the after-load window), then 18/21/11. Old and new ib lie in one ~0.6 MB range
      (0x1229f15c00..0x1229f96d98), consecutive/near slots, e.g. 0x1229f4ad60 -> 0x1229f3ed60; their 12-byte headers are
      0 in title memory (GPU-written ring, not on the CPU side). Reading (not proven): a per-frame GPU-written index ring
      (dynamic geometry re-emitted each frame at a new slot); legal for a DXR update if the CONTENT is the same.
      Next check: on the CARD, at the update, are the new slot's header/prim count equal to the build slot's (same mesh
      re-emitted) and is the slot written before 5062 reads it (writer order) - i.e. ring content/ordering on our side,
      not the table semantics (settled by the header + ISA above: per element).
- Queued bvl (64807c87 = a61f9306 + e99b83db capture read-back fix, X env, world+280, TABLES=1, PROFILE=1): covers
  the xcap1 world+215-275 walker blow-up window; compare "differ (built)" counts there with the walker ms/f.
HANDOVER (rt-speed worker, ~200k tokens, 12-01 02:10): branch local/bvhgeo 64807c87 (wt-bvhgeo, CARGO_TARGET_DIR
  wt-bvhgeo/target), diag-only (VICTORY_BVH_TABLES, diagnostics builds), not gated. Parser scratchpad profpass.py.
  Step 2 (mirror buffer) not started.

## 12-01 02:15 (rt-speed worker, fresh) step 2: card-side check of the update's index buffers
- 0558aaaa (diag, VICTORY_BVH_TABLES=1): at the first builder dispatch after a batched call, the first 512 B of each
  geometry's index buffer (<=4 per element; builds + updates of DIRECTLY built sources) are copied in list order (after a
  UAV barrier) from the copy the directory names (= what 5062 reads by address) into a read-back; also from the title
  buffer's own copy where that is another place; updates again at the list's close. When the list has run: update vs its
  source build's bytes (same / same 12-B header / another header / zeros; compared over 12 + 1 B per index: assumed
  packing), title-buffer copy vs builder copy, close vs read (written after the read?). Lines: "p ..." in "bvh tables".
  Mapping counts: builder reads a title buffer's copy / window / arena page / none (why). <=256 peeks/f.
- Lead 02:13: async capture (e99b83db) on hold (both async runs had the world+215-275 blow-up, 0/3 drain runs); xcd
  decides. b36e393d = 0558aaaa + revert of e99b83db (drain base). bvp parked; bvq queued (b36e393d, X env as bvl).
- xcap1 read (walk.py, card ms/f per 5 s): blow-up w+222-279 card 118-445 (f22a 38-181, 6d7f 10-120, 3592 5-86, b58e
  7-61); same window "pages that had no copy" 43-146/f (00:54:17-00:55:00, readers 5-129) with "faults in all 2048"
  (cap reached before: faulted pages never made, made=0) -> those reads stay zeros. Not yet separated from memory pressure.
- bvl1 (64807c87 async base, X env, TABLES+PROFILE; ext/vg6_bvl1.log): 46.3 ms/f, p99 105.6, >100 ms 18, alive. NO blow-up
  at w+215-280 (card 32-47 ms/f, f22a 1.0-2.8) -> item 1: does not repeat (1 run), so no coincidence to test there.
  Mismatched updates of built sources: f1016-1616 334/526/482 per 200 f (after-load spike, f22a 9-14 at w+17-33), the
  cut f3416-3616 117, else 0-75. Reader pages without a copy in w+200-280: 0-0.5/f (xcap1 blow-up: 5-129/f, cap 2048
  reached in both) -> the xcap1 blow-up goes with walkers reading uncopied pages (A1 class), not builder updates.
- bvq1 (b36e393d = DRAIN base; peeks inert: VICTORY_THIN replays the builder's calls on our threads, the thread-local
  wants never met a dispatch; 62.0 ms/f, p99 272.7): blow-up w+140-245 (card 50-915 ms/f, w+147: 6d7f 233, b58e 464)
  WITH the drain. Readers' pages without a copy 77-285/f there (made=0, "faults in all 2048"), 7-27/f after w+250.
  Mismatched updates there 6-170 per 200 f, no rise vs bvl1 (no blow-up, 9-75). => 3 runs: blow-up <-> readers touching
  uncopied pages past the FAULTS_ALL cap (A1 / rtperf "faults cap" class), not async capture alone, not builder updates.
- e32c191b: peeks go into the list's stream (crate::external::on_list, as DLSS work) at the call's place. bvr queued.
- bvr1 (e32c191b, peeks live, X env world+280; 60.3 ms/f with peek copies): moved index buffers of updates of directly
  built sources: at the builder's read "another header" 479/505 per 200 f in f1005-1405 (= the after-load spike, f22a 82
  ms/f at w+33), the build's bytes 834/1102; at the list's close "changed to the build's bytes (written AFTER the read)"
  184/215, changed otherwise 164/118. Later windows the same shape (another header N at read ~= written-after N at
  close, e.g. f4205-4405 28/28, f5205-5405 150/104). Same-address IBs: at close unchanged (2203/2209): the slot content
  is right only later in the list = the update reads before the slot's writer (ordering), our side or the title's.
  Builds: 1249/8053 IB peeks in f1005-1205 "not in the directory" (page without a copy at the call: the builder reads
  zeros there), 223 next window, 3-20 later, 763 at the cut; most build IBs in arena pages (CPU-written, not zero).
- c53452a0: trail = moved slots copied again before every noted command after the call (<=4 slots, 256 commands);
  names the first command after which a slot changed. bvs queued (world+60).
- bvu1 (5717ab43, world+60, 50.4 ms/f): moved slots: copy on the card, written by shaders, title memory (CPU side) ZEROS
  after the change (401/289 per 200 f) -> the ring is GPU-only. Trail (f1011-1411): of slots that changed after the
  read, 157+110 changed BEFORE the first command after the call (no command of the list between the read and the
  next copy), 46+4 after a later dispatch of compute 3b90165a77d95cdf in the same list (1785x1, 1760x1, 363x1, 284x1
  groups); 428/450 unchanged over 256 commands.
  CAVEAT (not settled): the peeks are CopyBufferRegion after a UAV barrier. D3D12 does not order a copy's read after
  earlier UAV writes by a UAV barrier, so the "before the first command" class may be our copy racing the slot's writer
  (3b90165a before the call), not the builder reading early. 5062's loads are UAV accesses and ARE ordered by the
  title's barrier. So "the update reads a stale slot" is NOT proven.
HANDOVER (rt-speed worker, ~190k tokens, 12-01 03:50): branch local/bvhgeo 5717ab43 (wt-bvhgeo; diag only, no gates);
  b36e393d reverts async capture (on hold). Parsers: scratchpad tables.py (bvh tables counts), walk.py (walker ms/f).
  Next, in order:
  (1) Make the read peek a UAV access: a small compute copy of ours (D3DCompile cs_5_1, root SRV src + root UAV dst,
      as indirect.rs does) instead of CopyBufferRegion, dst moved to COPY_SOURCE for the read-back. If "another
      header at read" stays, also read what 5062 really reads: the record's table (+0x28) entry's IB through the
      directory on the card.
  (2) If the stale read stands: 3b90165a writes the ring slot after the update in list order, which is the title's
      order too. Then check who writes the slot between frames (the ring reused) and what the console's update reads.
      If it goes away: the IB-ring "moved" updates are legal (same mesh) and closed. The after-load spike is then
      elsewhere: build IB pages "not in the directory" at the call (1249/8053 in f1005-1205: the builder reads zeros).
      The root fix there is to ready the pages the call's geometry descs name (IB/VB ranges) before the builder's
      dispatches (memory::ready per range, via external::on_list), not via faults, which are capped at 2048 per run.
  Blow-up (xcap1 async, bvq1 drain): tracks readers' pages without a copy past FAULTS_ALL=2048 (made=0), not updates.

## 12-01 03:55 (RT-correctness/stutter worker, fresh) step 1 + step 2 (root fix: RT memory present per console semantics)
### Prior art: RT memory residency (read only, ext/ clones)
| impl | approach | approximated / deviates | known bugs | adoption |
|---|---|---|---|---|
| ours (xpace 905b71b9) | directory + arenas; builder dispatches ready their root views (256 KiB / 4 MiB UAVs) + packed structures at submission; everything else by fault notes, 128/f, 2048/run (FAULTS_ALL) | after the cap every unnoted title page reads 0 for the run | walker blow-ups track readers' no-copy pages past the cap (bvq1, xcap1, xpe1) | - |
| VNV 43ae63fd (vg6-vnv 3c1a5d01, #688) | same model; cap replaced by a recycled budget VICTORY_RT_FAULT_MB=1024: faulted pages beyond it given back oldest first (not young, not packed-owned) | still faults (a frame late, 128/f); recycling = a page read later may be gone again; no card-written check (raising the cap here gave stale copies: rtwfr1/2 BLACK/RED room) | - | default on in a 10.8k-star repo |
| VNV 49269a79 (11-29) | a packed structure replaced at the same address keeps its pages in place (was: given back + re-placed while the submission's directory already pointed to the old places; "rays walked packed bytes as nodes until their iteration limit: frames of seconds") | - | NOT in ours (land() still calls gone()): a second blow-up candidate, not yet counted | merged |
| oberon_miranda 24378dd | = VNV recycle (VICTORY_RT_FAULT_MB) | as VNV | - | fork |
| foxhound 9f8838b | FAULTS_ALL 2048 const (our origin) | as ours | - | fork |
| Whiplash-NVIDIA | caps by switch (VICTORY_FAULTS<=512, FAULTS_ALL<=16384) + decay 16 pages/f so the cap recovers | still demand faults; magic numbers | - | 1 star |
| VKtory 1867bc2 | Vulkan carrier of the same memory.rs model (docs/fork-ray-tracing.md) | same | - | fork |
| XCL (64b3f355) | real UMA: one committed region of title memory opened as a D3D12 heap (OpenExistingHeapFromAddress, <=4095 MB), shaders read title memory in place over PCIe | no copies, no faults; PC-memory bandwidth; 4 GiB window | RT not wired (no TLAS yet) | other title set |
| HW RT ports (table above) | host BLAS/TLAS from the build inputs: residency = host DXR objects | see above | see above | see above |
Reading: nobody lands the memory a builder call names at the call; all keep demand faults (capped, recycled or decayed).
XCL's in-place heap is the faithful end state (= the mirror buffer idea); landing named ranges is the step that fits our copy model.

### Step 1: is the update's "another header at read" an ordering bug or our peek racing? (local/bvhgeo d81eaeee)
- d81eaeee: peeks are dword loads of a compute program of ours through root UAVs after the UAV barrier (ordered as the builder's
  own loads; VICTORY_BVH_PEEK_COPY=copy = old CopyBufferRegion), title state replayed after; trails off in this mode.
- Run bvw (X env, user save, world+60, TABLES=1) queued 03:51.
- bvw1 (62.6 ms/f diag w/ peeks): moved-IB updates f1011-1211 "another header at read" 0 (bvr1 copies: 479/505), "the build's
  bytes" 1948, unchanged at close 1954; later windows the same. VERDICT: the stale read was our CopyBufferRegion racing the
  slot's writer; the IB-ring updates are legal (same mesh re-emitted). CLOSED. Left: build IBs "not in the directory" 1183 in
  f1011-1211 (builder reads zeros) -> step 2 geometry landing.

### Step 2: classify the pages, land what the builder's calls name (local/rtland 6fc2a5ce on local/xpace 905b71b9)
- VICTORY_RT_NAMED=1: every noted page classed (structure named <=8 f ago / before / named by a top level's instances,
  instances, geometry IB/VB/transform, scratch, title buffer, card-written texture, uncommitted, held, other by region
  0x18../0x1c../rest), readers vs builders, all and left without a copy: line "rt named pages" (10 s). Parser: scratchpad named.py.
- VICTORY_RT_LAND=1 (implies NAMED): memory::land_named at the call's place in its list (external::on_list under THIN):
  dest (builder-told max size), update source, scratch (prebuild scratch sizes), geometry, top-level instances + the BLASes
  they name (known size, else first page), copy dest/source; title-buffer copy where one holds it, else arena page with title
  memory's bytes; card-written texture pages left out (stale-copy rule); counts placed/held/cardtex/refused.
  Approximations: unknown index formats taken as 4 B/index (<=16 MiB); unknown structure sizes = first page.
- Run rln (8577a758: + counter of packed structures replaced at their address; NAMED only, X env + pacing + profile, world+280) queued 03:56. Next: rla (LAND) x2 vs rln/xpe/xpf.
- 49c4f1f8: VICTORY_PACKED_KEEP=1 = port of VNV 49269a79 (replaced packed structure keeps its pages; provenance in commit), off
  by default. Lead 04:00: port it if rln shows same-address replacements in blow-up windows; judge PACKED_KEEP and RT_LAND
  separately, one run each on the X env (blow-ups are scene-located, so live toggles would compare different scenes).
- Queued: rln (8577a758, NAMED), rla (49c4f1f8, RT_LAND=1). Then rpk (PACKED_KEEP=1 + NAMED) per rln's counter.
- rln1 (8577a758 NAMED, X env + pacing + profile, world+280; ext/vg6_rln1.log): 45.0 ms/f, p50 41.7 p99 120.3 >100 26.
  Cap used up by w+20 (faults in all 1633 -> 2048). Walker blow-ups w+121 (walkers 213 ms/f of card 253) and w+141-181
  (56-143 ms/f). Readers' pages LEFT WITHOUT A COPY in w+141-181: ~1/f, all uncommitted (no memory there: nothing to land);
  structure/geometry/instances/card-texture classes ~0 all run (structure named before 0.2/f at w+101-111 only).
  Packed structures replaced at their address per 10 s: 24/73/49/26 at w+111-141 (else 0-17) = right before the blow-up.
  READING (n=1): in this run the blow-up is NOT readers on uncommitted-past-cap pages; the earlier no-copy correlation
  (bvq1 77-285/f) looks like a co-symptom (walks over garbage chase stray addresses). Fits 49269a79 (packed bytes walked as
  nodes, lasts while the structure stays in the scene). rpk (PACKED_KEEP=1 + NAMED) queued 05:13; rla (LAND=1) running.
- rla1 (49c4f1f8 RT_LAND=1, same env): 53.6 ms/f, p50 44.0 p99 170.3 >100 96 (rln1 45.0/120/26). Landing per frame after the
  load: placed 0-17, HELD 700-1600 (load: 2400-4600), card textures 0, refused 12-37 (not the title's / uncommitted).
  => what the builder's calls name was ALREADY present; nothing was missing to land. Walker blow-ups stay (w+110-121
  81-115 ms/f, w+171-242 44-112). Replacements 33/67/26 at w+111-131 again right before the first blow-up. Picture
  (scratch rla_sheet.jpg, w+60..265 vs rln1): faces/boat clean, no stale-copy artefacts.
  VERDICT RT_LAND: no effect on the mechanism (its premise, named memory missing, is false on this base); not a fix. It stays
  in the branch, off. VICTORY_RT_NAMED stays as the diag.
- rpk1 (49c4f1f8 PACKED_KEEP=1 + NAMED): 73.7 ms/f, p50 58.3 p99 443 >100 101 (rln1 45.0/120/26, rla1 53.6/170/96).
  Replacements per 10 s 14/54/20/17 at w+101-131 as in the base runs, but the blow-up that followed them in rln1/rla1
  (w+110-121, 81-213 ms/f walkers) is ABSENT (walkers 15/15/2). Instead walkers stay raised over w+141-271 (18-92 ms/f;
  rln1 calm 3-4 at w+191-251) with readers' no-copy pages 8-20/f (uncommitted 8-20, other 2-6). Picture (rpk_sheet.jpg):
  clean, same as rln1. n=1 a side, opposite shapes: NO VERDICT on 49269a79 yet. Concern: in our land() order the new
  packed bytes may go up after the builder's unpack of the kept pages (refresh steps deduped earlier in the list), i.e.
  packed bytes over an unpacked structure for its lifetime = the long raised stretch. Not read yet.

### HANDOVER (RT-correctness/stutter worker, ~190k tokens, 12-01 05:50)
Branches: local/bvhgeo d81eaeee (step 1, diag; CLOSED: ring updates legal). local/rtland 49c4f1f8 (worktree ext/wt-rtland;
check with CARGO_TARGET_DIR=ext/wt-bvhgeo/target): VICTORY_RT_NAMED (diag classes + replaced counter), VICTORY_RT_LAND (not a
fix: named memory was already held), VICTORY_PACKED_KEEP (VNV 49269a79 port, undecided). Parsers: scratchpad named.py, wsheet.py.
Findings: (1) the no-copy-past-cap counter is NOT the blow-up driver (rln1: blow-up with ~1 no-copy page/f, all uncommitted).
(2) Same-address packed replacements burst right before the first blow-up in 3/3 runs (rln1, rla1, rpk1); KEEP removed that
blow-up in rpk1 but walkers stayed raised later.
Next, in order: (a) a mechanism counter for "walks over garbage": per walker dispatch, rays that exit at the traversal's
iteration limit (translator note, as the fault notes) -> judges KEEP/base without symptom runs; (b) read the submission
order of land()'s Host step vs the arena/directory refresh steps (host.rs Step::Host, shadow refresh dedup) to see whether
the kept pages get the new packed bytes before the builder's rehydration stage reads them; fix per console semantics
(the bytes are in memory when the title's queue reaches the call); (c) then rpk2 + base repeat if still needed.

## 12-01 06:00 (RT stutter worker, fresh hand-over) the land order bug (branch local/landorder c8ad9aa3; run branch local/landorder12 c34f9d9d = play-rt12 4ddde909 + it)
(b) READ (host.rs submit, memory.rs ready/land): a submission refreshes its copies in front of its steps (refresh_front, on
  with JOIN_PARTS); land() is a Step::Host (not a title write for the refresh model, so nothing re-asks after it) and the
  list's later bring_up refreshes are the same (shadow, range) keys, deduped once a list, and skipped as "ahead" anyway.
  So what land() writes into the arenas and the directory reaches the card side ONE SUBMISSION LATE, after the builder's
  unpack in this one. Bites when the bytes come between recording and submission (queue waited for streaming) or pages
  are placed at the land: the builder unpacks old bytes / zeros, the next refresh sends the new packed dwords over it =
  packed bytes walked as nodes for the structure's lifetime (rpk1's long raised stretch). With gone() (no KEEP) the
  directory move is late too = VNV 49269a79's symptom; their tree has the same land()/defer_host order (vnv_memory.rs),
  so KEEP only hides the directory half of it. Console: bytes are in memory when the queue reaches the call.
(c) FIX c8ad9aa3 VICTORY_LAND_STAGE (on; =0 old): each land brings the arena range and the directory entry it wrote to
  the copies' CPU side at once (Shadow::update), so this submission's card copy carries them. Counters, line "rt walks"
  (5 s): lands / late (bytes the arena lacked at submission) / placed at land / again (same header after 8 f) / bytes not
  on the card side after the land (0 with the fix). (a) VICTORY_LIMIT_COUNT=1 (shader cache key): image_bvh programs add
  their lanes at a loop's iteration limit (back edges; plain-jump loops not counted) to dword 0 of their fault section,
  once a wave: "builders/readers lanes at the limit per frame". Parser: scratchpad rlo.py.
- Run rlo (X env as rpk1 + RT_NAMED + LIMIT_COUNT, NO PACKED_KEEP: the order fix alone) queued 06:00 (switches_smoke p2).
- rlo1 (c34f9d9d, LAND_STAGE on, no KEEP, RT_NAMED + LIMIT_COUNT; ext/vg6_rlo1.log): 54.9 ms/f p50 54.0 p99 135 >100 53
  (play-rt12 base: pacing paces the cutscene differently, so world-time windows are NOT the same scenes as rln1/rpk1).
  MECHANISM: "late" (title bytes the arena lacked at the land) = 0 KB in EVERY 5 s window: the bytes were always in the
  arena from recording-time bring(); the only late items were pages placed at the land (0-53 per 5 s; the count of late
  lands missed them, f2cb30b2 fixes the count), now staged ("left" 0 all run). Walker limit counter works: readers' lanes
  at the iteration limit per frame calm 0-12, blow-ups 1,300-5,645 (w+117-125, after 55 replacements, 42 placed) and
  5,301-21,688 (w+250-271, 22 placed); builders 0 all run. Walkers ms/f 37-52 and 18-21 there; 7-11 between.
  Picture (scratch rlo_sheet.jpg): clean (faces, boat, water), same as rln1/rpk1.
  VERDICT: the order bug is real but small (placed-at-land pages only) and is NOT the blow-up driver: blow-ups stay, and
  the walks really do run to the iteration limit (thousands of lanes/f). LAND_STAGE kept on (console order, cost nil).
  KEEP undecided still (not run with the fix). No base repeat (counter answers it).
### HANDOVER (RT stutter worker, 12-01 06:25)
Branches: local/landorder f2cb30b2 (= rtland 49c4f1f8 + LAND_STAGE + LIMIT_COUNT + count fix); run branch
local/landorder12 c34f9d9d (play-rt12 + landorder c8ad9aa3; worktree ext/wt-rtland, now on local/landorder).
Next: the limit counter is the mechanism counter. Find WHICH structure the limit-hitting walks are in: at a lane's
limit, note the node address it stands at (its page) beside the count (e.g. a few dwords after dword 0), then class
those pages host-side (structure landed when / replaced / placed at land / again / never landed / builder output) -> the
real driver. Suspects: (1) structures the builder unpacks from pages placed at the land (limit bursts sit with placed
22-42 per 5 s); (2) "again" re-lands (same header after 8 frames, 13-69 per 5 s in bursts) resend PACKED bytes whole
over a structure the card holds unpacked: if the builder call that named it is not an unpack, nothing unpacks it again.

## 12-01 06:30 (RT stutter worker) name the bad data the limit walks run over
- local/landorder d08a9b13 (run branch local/limits12 b0967f42 = landorder12 + it, worktree ext/wt-limits12):
  VICTORY_LIMIT_COUNT now also samples, per wave with lanes at the limit (first 15 waves, then 1 in 64; atomics only),
  the node address of the iteration's last node test (dominating test in the loop), its offset, 4 results, program
  hash; host classes each (packed: once / placed at land / again same header / replaced; gone; arena other; buffer;
  no copy) -> line "rt limit" (5 s) + "rt limit sample" lines; plus lands again with no title write since the last,
  and packed lands by the builder call that named the address (RT_NAMED roles: built/updated from/copied from/to).
- Run rls (X env as rlo + RT_NAMED + LIMIT_COUNT) queued 06:31 p2; laptop gate (LIMIT_COUNT=1) running.
- rls1/rlt1 (limits12 10138e8d/d6633a00, X env, user save): walks DO run to the 4,096-iteration cap from the office on.
  Program map (sample hash = FNV of the console code; loop offsets matched in the ISA): 89fc49a8 = f22a76fc
  (TraceRays) loop 0x1730..0x21ac (node test 0x1994); a7e3cb3c = b58eb3ca loops 0xd78..0x185c, 0x3968..0x443c;
  ac121840 = 6d7fe774 loops 0x2528..0x36cc, 0x50c0..0x615c; 2a2b8f82/47d72ea5/1f64bb1d = other walkers.
  b48d48f8 (RayMiss) has no node test: not a walker, not counted.
  FOR THE LIGHTING LANE: rlt1 w+40-96 (office/cutscene start, X env) 640-1,430 waves/5 s (~5-10 waves/f) at the cap
  in f22a76fc, b58eb3ca, 6d7fe774 every window; blow-ups later (w+101-277: 3k-120k waves/5 s). So f22a76fc probe rays
  that never finish (cut at the cap = their result is whatever state the walk had) occur in the office too: a
  plausible source of the extra energy. Not yet shown on the S save; node class pending (rlu).
- The node test in these loops sits under an EXEC branch, so it never dominates the back edge: rls1/rlt1 samples were
  all "no node test". c1381adb (landorder): the node test itself samples in its loop's last iteration (rlu queued 07:19).
- Lands: every packed land's builder call is a method we do not parse (role "no call": the rehydrate batch, not
  Build...Batched2X/Copy); lands again with the same header 0-81/5 s, 30-60 % of them with no title write on the
  structure's pages since its last land (rls1).
- FROM rtc (11th hand, 07:35): rtc's GI loop programs (FinalGather, TemporalResolve, Inject, Prefilter, spatial filters)
  match console semantics on true inputs; the extra energy enters through the screen-probe trace (f22a76fc). Ask: in
  rlu, per frame (or the shortest window) f22a76fc's waves at the cap and their node class around world frames
  2280-2340 (S save office, the GI ramp); a per-frame f22a76fc count beside pop_luma would let rtc correlate teeth
  with cut walks. rtc's capsule rtwk (f22a76fc/b48d48f8 + neighbours, f2294-95) queued 07:27.
- rlu1 (limits12 9ea5d333, node tests sample their last iteration): NAMED THE NODES. Of ~10k samples NONE lies in a
  packed structure (nor one gone, nor before one): all are "in an arena page with no packed structure" (0x1e98..-0x1fa..,
  0x236.., 0x23a..; one node 0x1e9d3f240 recurs across f22a76fc/6d7fe774/b58eb3ca/2a2b8f82/47d72ea5) or "no copy"
  (0x3d0..-0x3ff.., 0x44c.., 0x5e8..-0x5f0.., 0x383..). Results: 7f800000 3f800000 0 0 (a triangle of zeros) or all ones.
  The no-copy addresses look like 2x / 3x the arena ones (0x1e9..*2 = 0x3d2.., 0x1f8..*3 = 0x5e8..), the same range
  the builder lane's 190fbf0e faults hit (0x30fa80000-0x3e1580000, builder.md): a hint that a node address is formed
  as base + a pointer that holds the base already (f22a76fc 0x1b00-0x1c84: instance node -> BLAS base = dword 15 (<<8),
  root = dword 14 & 0x3fffffff; node = base<<8 + (ptr>>3)<<6). Not proven: rlv (k-multiple check, page kinds) queued.
  So suspects (a)/(b) (packed lands) are NOT where the walks run out; LIMIT_SAMPLES=1 costs walkers ~5x (rlu1 284 ms/f).
- rlv1 (limits12 f1cd6ba6, LIMIT_SAMPLES=1, world+135): samples outside packed structures by page kind: in arena pages
  ALL "structure named <=8 frames ago" (runtime-built by Build...Batched2X/copy, not packed); no-copy ones are
  UNCOMMITTED and address/k lies in an arena page for most (/2 421, /3 179, /4 16 of ~760): k x base supported, not
  proven (the /k test is loose: any held page). Office window: hits 12-22k waves w+20-98 in rls1/rlt1 (no node-test
  sampling) but 159/1,150 in rlu1/rlv1 (with it, 71-284 ms/f): office hits depend on code shape/timing -> suspect a
  race or convergence effect there, not settled.
- rlw (limits12 e79327a1 = landorder c8acb31e, queued 08:31): per arena sample (and the arena page of address/k) the
  structure a builder call named there (role), whether its page was placed AFTER that call (builder stores lost) and
  whether the page was given back by gone() and placed again (runtime structure's card-only bytes lost).

### HANDOVER (RT stutter worker, ~330k tokens, 12-01 08:35)
Branches: local/landorder (worktree ext/wt-rtland) = f2cb30b2 + diag: VICTORY_LIMIT_COUNT samples (56127145..),
  VICTORY_LIMIT_SAMPLES=1 (node tests sample their last iteration; costs walkers ~5x, diag only), "rt limit" line
  (classes, loops, roles, kinds, /k, history), RT_NAMED call roles. Run branch local/limits12 (worktree
  ext/wt-limits12) = landorder12 + merges of landorder; latest e79327a1. Gates (lap, LIMIT_COUNT=1): PASS c1381adb
  (later commits host-only or the LIMIT_SAMPLES switch). Parser harness/tools/rt_limit.py <log> [--loops] [--from S --to S].
Findings: the walks at the 4,096 cap stand in RUNTIME-BUILT structures (arena pages, zeros: triangle of zeros / all-ones
  results) or at uncommitted addresses ~k x those (k 2-4). Packed lands (suspects a, b) are not where they stand; all
  packed lands come from a builder method we do not parse (the rehydrate batch). Program map in the 06:30 notes.
Open: rlw (queued 08:31, world+135). Next: read rlw's "history [...]": "placed AFTER" -> builder stores lost (page not
  held when the builder wrote; fix: hold/land the build dest before the call, console: memory is there); "re-placed" ->
  gone() gave back a page a runtime structure lives in (fix: a page another structure was built in is not "theirs").
  If neither: the /k addresses = a base added to an absolute pointer (read f22a76fc 0x1b00-0x1c84, instance dwords 14/15,
  and builder 190fbf0e 0x4b24, builder.md). Then fix behind a switch, one X-env run (LIMIT_COUNT=1 without SAMPLES).
- rlw1 (e79327a1, ext/vg6_rlw1.log; NOANCHOR, so its world times are shifted: the blow-ups show at w+5-35 and w+101-127)
  history of the ~5k samples' arena pages: placed BEFORE the naming call in all but 3 (k2 "built, placed AFTER" 3),
  and given back + re-placed 0. So builder stores are NOT lost to late placement, and gone() does NOT free runtime
  structures' pages. Where the walks stand (k1 = the address itself, by the last call that named that structure):
  "updated in place" (refit) ~1,450, "copied to" (compaction dest) ~720, "built (top)" ~215, "built (bottom)" ~25;
  the /k addresses fall in "updated in place" ~520, "copied from" ~250, "copied to" ~160 structures.
  VERDICT: the bad data are ZEROS INSIDE RUNTIME STRUCTURES THAT ARE REFIT IN PLACE OR ARE COMPACTION-COPY DESTINATIONS
  (plus TLAS nodes), and walks also land at k x a structure's address. Neither packed lands (a, b) nor page reuse (c) is
  the cause. Next worker: (1) do the copy-dest structures hold zeros because the copy ran before its source was built,
  or read the source through another copy? Check the order of the Copy call vs the source's build or refit, and which
  host copy each one reads and writes. (2) Does a refit in place read a source header that holds an absolute root
  pointer (k x)? Use the builder lane's 190fbf0e 0x4b24 note. Stopped here as the lead asked.

### HANDOVER (RT stutter+flicker worker, code reading only, ~145k tokens, 12-01)
No run, no commit: neither hypothesis holds on reading, so no concrete defect to switch.
- (1) "base added to an absolute pointer": NOT in our code. Read: bvh_address (intersect.rs 386, = bvh::node_address,
  base from desc dword0/1<<8 + (ptr>>3)<<6), v_lshlrev_b64 (lower.rs 9836), memory_page/entry/view, memory_near(_words)
  (page-compared, dominance-bounded), root_memory. Title code is self-consistent: TLAS build 190fbf0e writes instance
  node dw14 = BLAS header dw12 & 0x3fffffff (relative root), dw15 = desc.AS>>8 (alignbit 0x898); walker f22a76fc
  0x1964 forms pointer64 = (dw15<<5) + ptr with descriptor base 0 (s[24:27] = 0, 0x80000000, ...) = BLAS + (ptr>>3)<<6;
  TLAS refit 5279ae36 and 35e51bb2 read dw15<<8 + (dw14>>3)<<6 the same way. A 32-bit child pointer cannot hold an
  absolute >32 GiB address, so a clean k x base cannot come from node data either.
- (2) compaction copy: XboxBvhBuilder.dll Copy (export 0x21980 -> 0xc550, capstone) acts ONLY for mode 1 (COMPACT;
  CLONE and others return without recording anything) and records a compute dispatch: SetPipelineState, root UAV 0 =
  source, root UAV 1 = dest, root constant 2 = 0x4000, Dispatch(512,1,1). Both go through the one title-memory
  directory (root_memory), so there is no second host copy of the source. CopyMemoryToMemoryX (list.rs 1551, copies
  CPU title memory / buffer shadows only) is NOT used by the builder's copy. Side note: named::copy (dxr.rs 779) labels
  mode-0 calls "copied from/to" although the builder copies nothing for them (the rlw role counts may include such).
- Strongest open lead (numbers, not proven): 190fbf0e's bad BLAS addresses come from the INSTANCE DESCS AS THE GPU
  READS THEM. bfz1 frame 1224: CPU-side descs all readable (other=0), yet 190fbf0e had 50 uncommitted pages/f at
  0x3de310000/0x3e43e0000; the desc table (constants c2/c3 = 0x1dc583580) lies in a TITLE BUFFER (upload ring,
  class buffer:0x1dc530000). So the GPU likely reads a stale/other version of the ring (garbage qwords as AS), i.e. a
  refresh-timing gap between the title's CPU desc writes and the build dispatch (record-time vs submission-time take).
  Next: compare per frame the desc bytes the CPU has at SUBMISSION vs what the shadow held when the dispatch ran
  (diag: dump 64 descs of the build from the shadow after the list completes; compare with title memory then).
