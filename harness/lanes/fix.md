# lane fix (notes, <=30 lines)
## B1 (11-28 evening): local/cg-b1 in ext/vg6-b1 = cgbase bc94e6da + codetable, dgcf, slotevict, wstrim, witness (c83208a2)
- conflict: copystat.rs memory minute (wstrim fields + slot-evict suffix both kept, evict last).
- T1 PASS (0 lost, 3 gained). T4 PASS prod+ship.
- T3 FAIL vs baseline 6e52e57b (old): cell #42063, water #1453 and intro timing (+0.6 ms) are also in cgbase's
  own gates (b7ba0def, 34b8afc8). Window #47920 (CS_RayBudgeting_Fill 80x46) new; its DXIL is unchanged. The only
  window shaders that differ from 34b8afc8 are 7 codetable rebases (table = old suffix, index - base, 0 other
  lines; checked with scratch cmp_codetable.py). Rerun of gs2_window queued to test for noise.
- gs2_window rerun: PASS, same as the baseline -> #47920 was replay noise (full run kept in .gate/<sha>.t3.run1).
- Smoke PASS (world f1013@40.5s, devlost 0, 37.0 ms/f). cgbase fast-forwarded bc94e6da -> c83208a2 (ff-only in vg6-cgmerge).
## B2 (night 11-29): local/cg-b2 in ext/vg6-b2. First on cgbase c83208a2 = ecc05034 (kept as local/cg-b2-ecc0); rebased 01:10 on a0d4895d = b086a69f (not gated)
- conflict both times: emit/mod.rs div_fixup GPU test: kept HostShader half_views/array_views (uppicks-wt side).
- ecc05034: T1 PASS (0 lost, 3 gained); card tests 17 pass 0 fail; smoke PASS 35.5 ms/f; boat A/B b2boatb/b2boatw same picture (black 12.5/12.7 %, luma 70.2/70.7), 38.0 vs 36.5 ms/f.
- T3 FAIL: gs2_intro timing 42.43 ms (A/A 40.65-40.87, same-gate baseline replay 40.75); cell/window CHANGED (#42063, #47813: as earlier cgbase gates). Alone: uppicks 41.01 PASS, water (intro only) 40.48 PASS. NOT merged.
- b086a69f (rebased on a0d4895d): T1 PASS (0 lost, 3 gained), T4 PASS prod+ship, smoke psmoke_b086a69 PASS (world f984@41.0s, devlost 0, ~35.6 ms/f).
- T3 gs2_intro FAIL (timing) x2: 41.37 / 41.34 ms vs own baseline replay 40.82 / 40.89 (+0.55 / +0.45 ms, ~1.2 %); #42680 (225:796) moves in opposite directions run to run = A/A noise.
- Bisect: ca2fa208 (a0d4895d + uppicks-wt only) 40.99 vs 40.51 (+0.48 ms): the cost is uppicks (#1437/#353/#52/#222); water alone +0.01 (rgate-7f87755b8).
- Accepted by the lead (correctness first, +0.5 ms on intro). local/cgbase fast-forwarded a0d4895d -> b086a69f (ff-only, vg6-cgmerge). T3 baseline NOT advanced (no --save run).
