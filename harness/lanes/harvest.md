# harvest lane (11-28 night, harvest2 11-29). Triage: harness/HARVEST.md. Keep <=40 lines.

## Done before 11-29 01:35 (details: git history of this file)
- H2 pre-test: ordered static-sampler library -> fewer cloud blocks (h2lib ~15 vs h2so2 ~5, noisy); port cg-samplers.
- H1 cg-h1 ffbb7d79 (#1273, #1557, dgcf 744c09ba/2a1965f2/f308ac60, #882, #3150, #1121 off): T1/T4/smoke PASS,
  MERGED c83208a2 -> ffbb7d79. Not taken: #3173, #1124 (conflicts), dgcf 5e7faabe (needs reaper).

## harvest2 (11-29 01:35-): H2 cell, H8 LDS, batch cg-h2, H3
- H2 cell (save_menu_v1, RT env; keys reach the bunk room ~f2700-3300, door/window glass in shot): play-rt2 h2ca1/2:
  window + door glass filled with blotchy orange glow (= user 2319a/2320b) 2/2; play-rt2-samplers h2cs1/2: see-through
  glass (bars, detail) 2/2. Back wall of the room: luma 63 vs 61, no change (the user's near-black close view is not
  reached by the keys). h2ca2 was a "warm" run (orange room), the others cool: confound noted.
- H8 LDS: local/cg-lds 76a41e3d (foxhound 9f8838b looped LDS atomics fence, no meeting + LDS bounds; hand port onto
  CGBJ split_lds). T1 PASS; T3 FAIL timing gs2_intro 41.67 vs 40.78 (bounds' select per access) -> b315fccd bounds
  opt-in. Boat cut to the wide cloud shot, first 3 frames: 0 clear-sky squares in h2lds1/2 and h2ldsnb1 (bounds off)
  vs 5-8 in the first frame of h2sob1/h2sob2/h2so2. Play A/B build local/play-rt2-lds 9374b946 (ext/vg6-rt2lds).
- Batch local/cg-h2 70b2c623 (ext/vg6-h2) = cgbase ffbb7d79 + cg-samplers 53113462 + cg-lds b315fccd:
  T1/T4 PASS, smoke PASS (35.1 ms/f, 265 dropped), T3 CHANGED (intro PASS 40.62; cell #42063 flap, water GI
  zeros 61->62% as H1). MERGED: local/cgbase ffbb7d79 -> 70b2c623 (02:55).
- H3 local/cg-h3 ebad0efd (ext/vg6-h3, on cg-h2): #1421, #1285 picked; #1516, #3715, #3716 hand ports (#3008 = #1285,
  not taken). T1 PASS (0 lost), T4 PASS (235 s). T3 CHANGED explained, OFFLINE (no replays): vs cg-h2 the batch
  changes 4 programs in all 4 goldens (27eda70a, 3506a565, 93fb87bd, d3e5b737), every one a pure reorder
  (harness/tools/llequiv.py on dxc -dumpbin: same effects in order, same value multiset; negative control fails as it should). So
  no H3 commit can move a T3 picture: #42680 @225:796 is the known flapper (CHANGED in 6 of 19 gs2_intro gates,
  noisy at its other 3 cuts in all 19); water #12/#43538 'most[2]' also CHANGED in ffbb7d79, 76a41e3d, c83208a2.
  #3715's host half (victory-gpu sampler.rs: MIP_NONE -> LOD 0..0, as the static path already did) is invisible
  to T3 (cgbase replay tool): kept on the PR's RDNA2 reasoning. Verdict: keep all 5.
  Smoke PASS psmoke_ebad0ef1 (37.8 ms/f, 268 dropped; H2 35.1; last cgbase smokes 34.6-37.5; T4 WARP + a cargo
  check ran beside it). MERGED: local/cgbase 70b2c623 -> ebad0efd (ff, 03:20).
- H4 local/cg-h4 (ext/vg6-h4, on cgbase ebad0efd): #1111 pick, #1541 hand port (no indirect hold/targets_synced
  here), dgcf e11479ae pick, 6ad1eff1 pick (1 conflict). Not taken now: VIctory #3647 (opt-in; conflicts in 5
  files), #1407 (424 L, translator + pipelines: own batch).
  Gates a0d4895d: T1 PASS (0 lost), T4 PASS (99 s), T3 SKIPPED (victory-shader untouched), card tests 8/8 on the
  4080 + WARP 9/9 (twins, 257-slice array, placed 3D UAV, sparse mips), smoke PASS psmoke_a0d48951 (34.8 ms/f,
  265 dropped; scene scores within the H2/H3 smokes). No picture A/B of #1541 yet. MERGED: cgbase ebad0efd ->
  a0d4895d (ff, 03:30). Next (H5): #3647 opt-in port, #1407 own test.
