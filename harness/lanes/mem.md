# lane mem (notes, short)
## 11-29 04:25: sampled marks (slot eviction for textures picked by index)
- local/cg-sampled in ext/vg6-sampled = cgbase a0d4895d + b6c0ff9e (test target fix, same lines as cg-b2) + 72d51d8c.
  Port: trustno1 #1074 a410fd0 (marks: u251 bit per slot, read-then-atomic-OR after each image op), #1145 f3b7e62
  (evict by marks), 3f5ba8c (cache key); skornuta 0009-0012 (own pipeline library, copy age >= idle, park by view key,
  queue parks slots of textures let go unread). Switches: VICTORY_SAMPLED_MARKS=1, VICTORY_SAMPLED_EVICT=1 (+SLOT_EVICT=1),
  VICTORY_SAMPLED_IDLE_S (30). Memory minute suffix "sampled marks: ...".
- Unit tests PASS on PC: off = same DXIL bytes, marks validate (dxil.dll), queue parking, stamps/coverage. Card/WARP
  marks test (waterfall_tests::sampled_marks_name_the_slots_the_lanes_sampled) not run yet (lab_cardtests job).
- Gates: offline_check run (T1 laptop, T4 WARP, T3 rgate-72d51d8c).
- Test build local/play-rt3-sampled 063cd231 (ext/vg6-playsampled) = play-rt3 89627396 + cg-sampled, clean merge.
  A/B: vramsmoff/vramsmon (menu save, x3, run 1 warm-up), then vramusoff/vramuson (user save copy, x2).
- Gates 72d51d8c: T1 PASS (same counts as cgbase), T4 PASS, T3 CHANGED = cgbase's own diffs vs old baseline: 2720/2720
  emitted hashes identical to cg-h4 a0d4895d (laptop gate validate.txt), so OFF is translation-identical. Card test PASS (hw+WARP).
- vramsmoff x3 (menu, off): card 13.7/14.6/13.7 GB at last minute, 82-88 ms/f, black 0.1, null_views 0.
- vramsmon x3: all NOANCHOR, stalled 120 s in loading: marks change every DXIL -> cold NVIDIA driver cache
  (4 slow CS cold: off 112 s vs on 134 s; control runs hit the warm cache). Warm-up run vramwarm (STALL_MIN 1500).
- POP_WATCH is silent with DLSS/FG (composed present skips it): pop check = came-back counts + judge black/null_views.
- 12a5b703: slot eviction gave EVERY candidate up (slot refs it reset sit in the retire queue -> references()>1):
  vramsmonb1 20,740 slots reset, 20,700 given up, 0 freed. Fixed (allow 1 + retired). T1/T4 PASS.
- 02c76b4b: null texture deref in the queue parking check (vramsmonc2 DEAD at draw.rs unread_evicted). T1/T4 PASS.
- vramsmond x2 (menu, evict+marks): 21k textures / 3.1-3.3 GB let go, ~3,000 came back (28-99 within 2 s), 0 black,
  null_views 0; but card 14.0-14.2 GB (off 13.7-14.6: the queue refills) and ms 114-135 vs 82-88, gpu 70-90 vs 37-46.
- vramusoff x2 (user save, off): card 13.7 GB, 76-89 ms/f. Pending: vramuson, vramsmmk (marks only), vramsmev (evict only).
- 06:55 VERDICT (menu save x2 each, world+300; user save x2 each):
  off: card 13.7-14.6 GB, 82-88 ms/f, gpu 37-46. evict only: 3-8 textures 0 MB (15.8k blocked), 87-93 ms, gpu 44-48.
  marks only: gpu 60-72 (+~20-25 ms), 102-114 ms. evict+marks: 21k textures 3.1-3.3 GB let go, ~3k back (28-99 <2 s),
  black 0, null_views 0, card 14.0-14.2 GB (queue refills host textures to ~6-6.7 GB), 114-135 ms, gpu 70-90.
  user save: off card 13.7-13.8, 76-89 ms, gpu 20-25; on card 13.2-13.4, 83-88 ms, gpu 26-34, 9-16k let go, 203-787 back <2 s.
  => marks unlock eviction but do not shrink the card here and cost ~20-25 ms GPU: keep OFF; not for the play build.
  Next if pursued: cheap marks (likely PS early-Z lost to the UAV write: force early depth only for color-only PS
  without discard, checked against alpha-to-coverage at pipeline time; or a marks pipeline variant 1 frame in N), and
  a card-side cap on the texture queue so freed MB stay free.
