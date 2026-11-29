# vrt: RT on cgbase, 2026-11-28
- Branches: cg-rt (instance all-ones, #403, hang watch, clock fix f2379f29); cg-rtcap = + capture-cg (bvh_check fb0ebaa3).
- Structures (cgrt5/9): bottoms 83-91% clean; big top 604 instances, all 566 sane ones land on bottom headers: intact.
- PF cost (DRED timing): +5.8 ms GPU (ray binning +2.7, RaytraceVBuffer +1.8, builder +2.0), not +28.
- BURST CAUSE (burstprof4 profiles + typeperf/proclog: no paging, no builds): memory.rs arenas top out at 13 (reserve window
  [4 GiB, 2^37) full); every no-copy page retries a failing VirtualAlloc2 under the MEMORY mutex. Slow runs all at 13 arenas,
  fast burstprof3 at 8. To lead + lab: stop retrying per frame; recycle/reserve arenas (no-copy pages = lost RT accesses); 64 MB leak.
- GI (window lacks warm sun bounce): cggi1 caught 1 dispatch; cggi2 (2 frames, 30 GI programs) queued. Interp BVH T# by lab
  (capture-cg aaf2fda1); cggi1 217 DIFF: few texels interp nonzero vs card 0, not the directory fallback (db0bfb0e switch).
