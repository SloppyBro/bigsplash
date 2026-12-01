# laptop lane (Linux offline worker), 2026-11-26 19:00. Tool docs: docs/tools/laptop.md
1. T1 (`lap.sh gate`) now also compiles the Windows builds (cargo check, windows-gnu): play (default features, capsule stubs) and diagnostics. Either failing FAILs T1. Control: vrt's e5d6798 FAILs (stub `capsule_cap::reads` missing); cgbase 21ed568 PASSes both (+~1 min).
2. T1 otherwise: emitted-code hashes, VICTORY_* forwarded, wave-64 control (BLIND FAIL if nothing changes), per-base baselines (cgbase 01e44d3 chain), gate-full on 25,889 containers.
3. T3 replay_gate on the PC card: gs_intro/window/cell/water baselines at 4be5a3d (M=0); recording check, contracts both sides, A/A masks, timing NOT JUDGED when over budget or noisy. gs2_* frames are auto-baselined by the watcher as port records them.
4. offline_check.sh: T1 (laptop) + T4 (drops) + T3 (queued) per commit -> .gate/<sha>.all; watcher live on harness/ref/offline_watch.txt.
5. Farm (card under Wine+vkd3d-proton vs wave_interp 8b610b30, linux-tools ce2f2d6): buffers by guest address, textures by tagged id, append lists as multisets. cgcap1t retake in the cgbase farm since 17:46.
6. lab's xlate1 a/b/c/d: cgcap3d identical across configs (provisional). cgcap3e first set (lab's 34 seqs) running; then the pass switches to cgcap3f (superset with the view heap + CB_INDEXED): lap/switch_3f.sh, 3f first = programs not clean in 3e. Duplicate 3e driver killed; stopbatch.sh now stops xlate1_run drivers too.
7. T3 timing rule live (judged within 2% of budget and A/A < 2%). gs_* re-save PARKED by the lead (gs2_* replaces them); gs_water more-aa held, lap/gs2water_aa.sh queues it for gs2_water. rgate-1d7a50f: CHANGED, not a clean tool check (2cc4c197 retranslates).
8. Waiting on vrt: capsule-lacking indexed heap reads, needed for lab's interp fixes.
9. Rules kept: ~/sandbox only, no sudo, no game on the laptop, atomic script edits, baselines advance only after a PASS.
10. Next: cgcap3e first-set table to lab, re-save of the gs timing baselines, gs2_* checks as port pings.
