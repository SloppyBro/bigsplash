# vrt: RT builder on cgbase, 2026-11-28
- Branches: cg-rt (instance all-ones, trustno1 #403, hang watch, clock fix f2379f29), cg-rtcap = + capture-cg (bvh_check fb0ebaa3).
- Bottoms (cgrt5/9 card bytes): 83-91% walk clean, traversal = brute force; few-ray diffs = edge numerics (logged, not chased).
- TLAS (cgrt9, rtq/resolve_targets.py): big top 604 instances (header count = walked, none dropped), 119 bottoms; via the
  directory all 566 with sane root pointers land on bottom headers; the other 38 carry roots 0x101/0x3f7fffff (not instance
  nodes as decoded: walker artifact). No directory slot is shared by two pages. Instances look intact.
- RT cost (rtcostd1/d0, DRED timing): PF on 57.8 vs off 52.0 ms GPU (+5.8, not +28): ray binning BVH +2.7, RaytraceVBuffer
  +1.8, builder +2.0; gathers -2.4. Timing serializes commands; lab's +28 is another counter.
- Load burst: burstprof 4 s dumps = title-side stalls (xmem unmap/copy_page_mappings, D3D driver compiles), list threads idle;
  burstprof2 profile: driver D3D Background threads 158 s CPU/60 s (library served all pipelines); list threads in driver
  calls (texture::alias copies, per-list buffer creation). burstprof3 (VICTORY_D3D12_BACKGROUND=0) queued. Memscope held.
- GI target (lead: window lacks warm sun bounce): cggi1 queued p1, 30 GI programs at window f1750, interp vs card per stage.
