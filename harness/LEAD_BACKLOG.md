# LEAD_BACKLOG (lead only). Updated 2026-11-27 23:55. History: archive/LEAD_BACKLOG_until_11-27.md.

## Tooling (gaps found 11-27)
- T-asyncq: record lists sent to the title's async compute queue and its queue signals/waits (gs2 recordings note
  "lists sent to a queue other than the drawing one are not in the capture"). The replay serializes everything, so
  cross-queue races (a suspect for the banding latch) can't appear offline. Owner: port (recorder) + vrt (replay).
- T-hoststate: a record mode that also captures OUR descriptor heaps/tables as bound, so host-side descriptor bugs
  (stale slot, fallback heap) are visible offline; today the replay rebuilds them fresh.
- T-multiframe: short multi-frame recordings (3-10 frames) for temporal effects, streaming and latched states.
- T-places: golden frames beyond the opening, from saves (first: the user's 20:58 boat/open-water autosave;
  copy it to ref/ as a save fixture, never into git). gs2_boat.
- T-reaper: DONE 11-28 (stallwatch ORPHAN line: a vg6_try waiter with no queued/running job for 30 min).
- T-slotcov: slot_types for the ~37k reads it can't judge (tables set in earlier lists).
- T-hostbench: hostbench timing not validated (counts OK, 66.9 ms single-threaded). Low priority now (speed parked).
- T-isaspec: DONE 11-28 as T0 harness/lap/isa_oracle.sh (8.68M instructions, all names+lengths match AMD; console VALU = RDNA1 naming; operands next). Was: AMD machine-readable RDNA2 ISA XML (ext/GPUOpen-Tools_isa_spec_manager, MIT; XML from gpuopen.com/machine-readable-isa) as an independent decoder oracle: decode every instruction of the corpus both ways, diff opcode/operands/encodings. Owner lab (CPU, laptop OK).
- T-flip: NVlabs FLIP (ext/NVlabs_flip) perceptual error for A/B and replay_gate pictures, so 1-4% "same statistics" noise is told from real change by a calibrated number. Owner port, after u27. Also: textures skipped as noisy (37 in gs2_water since 11-28) should get a FLIP-vs-A/A check instead of no check.
- T-locum: Kalmarv/locum (ext/Kalmarv_locum, MIT, 0 stars, created 11-03: read before use, build from source only). Out-of-process locum-cli mem: VRAM residency/eviction by allocation (the Series X 17 GB spill), and a flight recorder that dumps on device removal. Kernel ETW likely needs elevation: USER OK FIRST. Its capture DLL proxies d3d12/dxgi (multi-frame host capture + draw-by-draw diff: T-hoststate/T-multiframe) but may clash with Streamline; evaluate later.
- T-memmodel: Neptune 1.0.2 src (ext/neptune_v102_src, from the user 11-28; read only; skip its bcpack-tables.bin, provenance unknown): victory-memory-model crate (formal CPU/GPU unified-memory contract, witnesses W1-W11 + mutants, fake GPU backend running the real tracker, 16 tests, no GPU) and VICTORY_CENSUS (what the tracker saw per range). Their open items: stale words sent UP (W1 upward), remaps telling no copy (W8), the title polls fences in memory (618 polls, 0 queue waits). Port the model + census as a host-side tool if the latch points at copy-back (latchsync).

## Visual correctness (systems)
- V-rt: the BVH builder path to cgbase (PRIORITIES #1).
- V-band: the grading latch (PRIORITIES #2).
- V-burst: the 19:54 prepare-failure burst (preparewhy logs it now): name it when it recurs.
- V-cube: cube-array face views (lab), then the slot_types proof.
- V-miss: the RT miss path interp vs card (lab, on the cgrt1 capture).
- V-gather: VIctory #3583 + #3613 (console-footprint gathers) and #3646 (rectangle completion): translator chains cgbase lacks; lab, after PAIRED_FIRST and cg-uppicks.

## Speed (parked by the user's direction; finish what is in flight only)
- S-fg: FG cost: Reflex sleep on the title present thread grows to 62-69 ms/frame from ~f1680 (dlssfgt1). Test VICTORY_REFLEX_SLEEP=0 (port, one smoke).
- S-heap: foxhound heap-record sync set (drops).
- S-uma: PROMOTED 11-28 to a main effort (lab): UMA_PLAN.md first.
- S-mem: skornuta/victory-memory-stack (27 patches, VRAM 12.6->8.55 GB Series X 4K, same picture): port in AGENTS.md order after memXL1 (port lane, behind the latch).

## Process
- P-noise: lanes still send duplicates (message + idle summary); keep enforcing "report once".
- P-ram: Claude Code reaps background helpers under memory pressure; the user may restart it with
  CLAUDE_CODE_DISABLE_BG_SHELL_PRESSURE_REAP=1 (their call).
- P-updates: Windows Update restarts are the remaining overnight risk (user: pause updates).
- T-exelock (11-29 03:40): a build outside the queue replaced the exe mid-job (rt3off2 ran ffe25aaa, died 0x80000003). vg6_build must refuse to replace the running job's exe (copy per-job exe, or lock while .runq/running non-empty).
- FG no-op (11-29 04:20): shown/rendered 1.00 in prt3 x3 and prt2us/prt22 (only psmoke_94f076c reached 1.99): frame generation is on (eOk) but presents no generated frames. Speed item, high value.
- VRAM 11-29 07:xx (mem lane): cg-sampled (VICTORY_SAMPLED_MARKS/EVICT, off) frees ~3.2 GB textures but card stays ~14 GB (texture queue refills host side to 6-6.7 GB) and marks cost +20-25 ms GPU: not for play. Real bug found: 12a5b703 (slot evict never freed: retire-queue refs) -> merge candidate. Next: cap texture queue; cheaper marks. play-rt3 off-side card 13.7-14.6 GB (menu), 13.7-13.8 (user save).
