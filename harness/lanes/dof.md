# dof lane (V-dof: cutscene DOF focuses on the background). 2026-11-28
Shot: police-station "Yeah, we have the baby" (user save save_user_1128); console video 980.5-983 s (ext/shots/refvid/police/).
Frame number of the shot moves ~200 between runs. Office scene focuses correctly in all runs. rt2tr3 (default save): diner blurred.
Metric (scratch sharp.py): HF RMS face box vs wall-thermostat box, 960x540: console ratio 0.73-0.87, blurred runs 0.32-0.40
(face HF ~1.05-1.24), sharp runs face HF 2.5-4.5.
Blurred: arroomus1, prt2us1, dofg1, dofg2. Sharp: dofcb1 (RELAY=1 + SKIP_WC_BACK=0), dofw1 (base + logging), dofcapa-d (capsules).

DOF chain: CS_AutofocusSceneDepthScanInitialReduction 4996d173 -> FinalReduction c3ed1564 (RWTexture2D) -> PS_Autofocus 54816f6d
  -> CS_ComputeLensParameters 2bfdc19d (1 thread): autofocus texel, cbuffer clamp + manual-focus weight, spring with state.
Lens layout (capsule, scratch lens_vals.py): 0x1d6fde870 16B WC = spring state [focus m, velocity], read+written by 2bfdc19d;
  48B outputs (double-buffered 0x199106d60/d90 + 0x1de0ff960): [focus m, focal mm 35-100, f-number, focus mm, near, far mm, 1/24, 12];
  the title CopyBuffers 32 B from a CPU ring to 0x1d6fde850 (just before the state) every frame. Sharp police shot: focus 1.0-1.3 m.
WC skip is NOT the cause (dofw1, VICTORY_WC_WATCH, cg-dof 3734b6f6): every span holding 2bfdc19d's writes is "kept (small)".

Guard (lead rule; local/cg-dof ed1ab4ef VICTORY_SKIP_WC_GUARD, default on): a copy with a skipped piece sends up only
  CPU-changed dwords (keep_stores). dofg1/2: DOF still blurred 2/2; dofg2 f1303 baby head+arm BLACK. Not shippable.
  dofgl1/2 latch: SMOOTH 16.2/17.0 (latch controls 0/12 since 12:30: no signal). ms/f no visible cost (80.9 vs 84.8).
Black heads (separate bug, not chased): dofcb1 f1147-1163 + f1195, dofg2 f1303; both runs keep more GPU results.

Capsules dofcapa-d (play-rt2, ALSO=4996d173,c3ed1564,2bfdc19d, ext/caps/dofcap*): SHARP 4/4 (a f1247, b f1175, c f1200,
  d f1187); capture runs ~160 ms/f vs ~85 normal: the capture hides the bug (timing). No blurred capsule to diff.
Up-copy (dofu1/2, VICTORY_UP_WATCH 940b9e0e): 0x850 sent exactly 32 B each frame; 0x870 only twice at start (90.0); ruled out.
Blur metric (scratch blur_score.py, best match to user shot, HF subject x420-700 / wall x700-960): blurred 0.87-1.18
  (arroomus1 .96 prt2us1 .87 dofg1 1.02 dofg2 .88 dofu1 1.08 dofu2 1.18); sharp 1.68-2.43 (dofw1 dofcb1 dofcapa-d).
Queue: chain is in a graphics list (listing: draws follow 2bfdc19d in list 258); host runs all on one queue; 0 forced waits in all runs.
dofv1-4 (local/cg-dof3 ea7ec6b0 = play-rt3/cgbase a0d4895d + FOCUS_WATCH): v1 missed the shot (other scene); v2-4 SHARP 2.18/2.05/2.16.
  "used before the pass" = 0 on rt3 (was ~1/frame on rt2: fixed by 750f3f65/e4bc4bdc). 4996d173 reads 80x45 R32G32_FLOAT va 0x1da5d0000;
  2bfdc19d reads a 1x1 RGBA16F (PS_Autofocus). Focus over the shot 1.6 -> 1.06 m, smooth. State VA moves per run (0x...e870/ffe0/e850).
