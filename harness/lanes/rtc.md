# rtc lane (11-29 evening): RT correctness, who writes what the walkers read by address
Base: local/play-rt5 24d30c9b. Handover: lanes/rtperf.md end. Worktree ext/vg6-rtc.

## Step 1: last-writer attribution
- local/rtc-diag d3b3596c (on cg-rtstore e68d5e14): VICTORY_RTC_WRITERS=1 notes every title write range at record
  (targets/depth, UAV views + root UAVs, copies, resolves, clears, CopyMemory DMA, immediate writes, builder views),
  joins them to the timeline at the title's ExecuteCommandLists, watches faulted pages, logs `rtc_writers`/`rtc_writer`
  (class, kind/back, pipeline, frames ago, before/among/after the walkers). Also the ORDER reset fix (order map of the
  frame before kept for order_of). + 47c45dba window vs title-buffer backing, rtc_held (arena-held pages by last
  writer, every 100 f); + 3cdd09e7 per-reader sections of the faults buffer (read_by=); + d54dce99 rtc_uncommitted
  (faulted "uncommitted" pages partly readable at 4 KiB). Head d54dce99.
- Run rtcw (menu x1 f2600, FAULT_CLASSES+STORES+GPU_TIMING+RTC_WRITERS): queued p2 18:33.
