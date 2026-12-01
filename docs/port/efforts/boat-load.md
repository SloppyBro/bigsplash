# Effort: boat-scene loading hitch (every run, w+100-140)

## Measured (S user save, boat vs calm)

| Per frame | Boat | Calm |
|---|---|---|
| title copies done on the CPU | 111 MB, 19.1 ms | 41 MB, 7.3 ms |
| texture uploads | 215 MB | 36 MB |
| submitting thread waiting for in-flight work | 11.6 ms | 0 |
| guard-lock waits (all threads) | 24 ms (17 without the sampler) | 1.8 ms |
| title page mapping | 2.3-4.2k pages/s; mapping calls 124 ms/s, longest 42 ms | ~20 ms/s |

Card 27-60 % busy while the submitting thread takes 100-450 ms/f. CPU profile (xsc1): `shadow::wide` 19 %,
`Staging::refresh` 11 %, write-watch queries 9 %, `stale_under_flights` 7 %, `Batch::flush` 6 %.

## Causes and fixes

| Cause | Fix | State |
|---|---|---|
| a constant fill of a placed copy's destination waited for the flight even when it came before the copy (one submission) | `VICTORY_PLACED_READERS` (b208d4dd, `local/xread`): only fills behind the copy count; those are cut and run on the card behind it | S: waits 39 -> 0 lines, flight wait 5.9 -> 0.8 ms/f, guard waits 33 -> 18 ms/f; X not run |
| guard lock held by our hooks on view map/unmap (`watch::title_memory_remapped`/`_unmapping`/`_changed`) while calling VirtualProtect; contention on the Windows address-space lock with the title's mapping calls (each ~10x slower) | design: protection changes outside the GUARDS lock, one VirtualProtect per remapped view, re-armed lazily on first GPU use | not built; probe `GUARD_HOT=250` only -5 % re-protects, inconclusive |

Not this cause: VIctory-NVIDIA #3943 (MEMORY mutex, a steady calm cost), #4143, #4393, #4294, #4340. VIctory-NVIDIA
a3c6f78f (`CARD_FORWARD`) found 0 cases; keep out of builds.
