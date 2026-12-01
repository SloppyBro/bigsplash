# SWITCHES: the VICTORY_* switches (hygiene lane, area G; 11-30)
Remake the inventory: `python harness/tools/switches.py [--ref <ref>]` (the hand-written part above the generated
inventory heading is kept). Smoke log lines of the defaulted features: `python harness/tools/switches_loglines.py <label|log>...`.

## Defaults made on local/cg-defaults (off play-rt8 a0c60baa; one commit each). NOT in play-rt9 (see TEX_BY_ADDRESS)
Every explicit value keeps its old meaning (`=0` still turns an on-by-default switch off). Unset now = the play setting.

| switch | was (unset) | now (unset) | explicit values | commit | from |
|---|---|---|---|---|---|
| ARENAS_MB | 0 (none) | 2048 | number as before (not a number: 0) | f91f774e | RT launcher |
| PLACED_ORDER | off | on | 0 off, else on (live start rule too) | a91b9f0a | RT launcher |
| PLACED_FILLS | off | on | 1 on, else off (live start rule too) | 6e5cbebe | RT launcher |
| MAP_FAST | 0 | 2 | 0/1/2 as before (not a number: 0) | 35597837 | RT launcher |
| XMEM_RT_LOW | off | 1 | 1, high as before; 0/other off | e1b0c3d0 | RT launcher |
| TITLE_WATCHDOG | runs | stopped (known build) | 0 stopped, other (1) runs | bbd59b12 | RT launcher |
| D3D12_BACKGROUND | driver default | off | 0 off, other (1) driver default | dc43b810 | RT launcher |
| TEX_REBIND (walker rebind) | on, but only with TEX_BY_ADDRESS set | on, always | 0 off | f3fb14cc | RT launcher's TEX_BY_ADDRESS=0 |
| FAULT_SPLIT (fault halves) | off (diag `=1` or TEX_BY_ADDRESS set) | on, every build | 1 on, other off (TEX_BY_ADDRESS set still forces on) | 69074c33 | RT launcher's TEX_BY_ADDRESS=0 |
| TEXTURE_NO_WAIT | off | on | 1 on, else off | e863d336 | cgbase_env |
| CARD_REHASH_RUNS | off | on | 1 on, else off | 15d41544 | cgbase_env |
| JOIN_COPIES | off | on | 1 on, else off | e7152733 | cgbase_env |
| INDIRECT_WINDOW | off | on | 1 on, else off | bc01eb48 | cgbase_env |
| RELAY_COPY | off | on | 1 on, else off | e6995026 | cgbase_env |
| CARD_STEPS | 0 | 2 | 1, 2 as before; other 0 | 3729a6ec | cgbase_env |
| INDIRECT_BATCH | 1 | 2 | 0, 2 as before; other 1 | bf9e67f7 | cgbase_env |
| MAP_THREADS | 8 | 1 | numbers, auto as before | cdb29922 | cgbase_env |
| CARD_AWAKE | off | on | 1 on, turns, other off | f9041e9d | cgbase_env |
| SHOW_AFTER | off | on | 0 off, else on | 67278687 | cgbase_env |
| JOIN_PARTS | 1 | 8 | numbers as before (not a number: 1) | c946ae26 | cgbase_env |
| UPLOAD_AHEAD | off | on | 0 off, else on | 3f81a436 | cgbase_env |
| LEVELS_ON_DEMAND | off | on (tier-2 card still needed) | 1 on, else off | 04ff6821 | cgbase_env |
| CARD_BUFFERS_MIN_KB | budget's MiB default | 64 | numbers as before (0: MiB default) | 76412e1b | cgbase_env |

Gates 76412e1b: T1 PASS, T4 PASS. Already defaults on play-rt8 (launcher/cgbase lines are no-ops): RELAY (stage 2),
THIN, WIDE_BACK. Real choices: BVH_BUILDER, DLSS, FRAMEGEN, STREAMLINE_DIR, CACHE_DIR, CONFIG (+ KEYS/CAPTURE, PLAY_REF).

### TEX_BY_ADDRESS (the confusing one)
- `=1`: the tile-out pass (texels written to title memory by address). Default stays off.
- Set at all (`0` too) = "armed": texture marking (texaddr::held/unmark, also inside memory.rs's fault and hold
  paths), the tile-out hooks in `State::bind`, and (play-rt8) the walker rebind and the fault halves. On cg-defaults
  the rebind and the halves no longer need it.
- MEASURED 11-30: arming is NOT inert. cg-defaults with the minimal env (unarmed) ran 55-67 ms/f (gpu 18-31; menu
  packed 1482-1569 first); the same exe + TEX_BY_ADDRESS=0 (armed, swmt1) 43.9 ms/f, gpu 8.3, packed 1749
  (= play-rt8 psbr_menu_fg1 45.2, 8.3, 1739). n=1 armed vs 3 unarmed. Keep TEX_BY_ADDRESS=0 in launchers until arming
  is a default of its own (lanes/switches.md).
- play-rt10 ef986f31 (on cg-defaults): arming IS a default now. Unset = `0` = armed, pass off (the play setting);
  `=1` the pass; NEW `=off` = not armed (the old unset). The launcher line can go on builds that carry ef986f31.
- CARD_WRITES_KEPT (local/faces, play-rt10; on unless 0): uploads of title memory into textures the card copies
  into are made in the list's prelude and left out only where copies submitted before wrote every uploaded
  subresource whole (play-rt10 9a94ffc3; counter line "uploads into textures the card copies into").

### Side effects to know
- T4's "prod" column (no variables) now runs the play defaults, so prod and ship test nearly the same set.
- Harness runs of cgbase refs still get cgbase_env.txt (vg6_try, play_vg6): same values, so no change there.
  Smokes without it: switches_smoke.sh. Older play builds (play-rt8 and before) still need cgbase_env.txt as it is.

## DEAD candidates (not deleted; for a later, reviewed pass)
Status DEAD in the table below = never set by a launcher, harness script, env file or a runq job of the last 3 days.
Before retiring one: read its read site (some are set by code paths the scan cannot see, e.g. a child process's
environment built at run time), and grep harness/archive for old uses. Default-on switches never set are PLAY with
"off-switch never used": their feature is in play; retiring them means hard-wiring the feature on.

## Inventory: local/play-rt8 a0c60baa (467 switches; generated by tools/switches.py 2026-11-30 14:12)
PLAY 177 EXPERIMENT 24 DIAG 140 DEAD 126. Jobs: .runq/done/*.job of the last 3 days. RT = PLAY_GTA6_RT.cmd, cg = cgbase_env.txt, launch = other PLAY_*.cmd, scr = harness scripts/env files setting it, jobs = runq jobs (values).
Parse/default are heuristic (read the site before acting).


### app/dataflow

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| DATAFLOW | DIAG | path/file | unset |  |  |  | 1 |  | dataflow.rs:29 |  |

### app/main

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| HOST_WAVE | EXPERIMENT | number | unset |  |  |  | 3 |  | main.rs:330 (+1) | no job in the window; scripts: lap.sh rec_ledger.py+ |
| VIEW_LIMIT | EXPERIMENT | number | unset |  |  |  | 1 |  | main.rs:323 | no job in the window; scripts: vg6_build.sh |

### app/replay

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| HOST_MAX_WAVE | PLAY | number | max_wave |  |  |  | 1 |  | replay.rs:560 (+1) |  |

### app/run

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| CRASH_SAVE | DEAD | value | ? |  |  |  |  |  | run.rs:260 |  |
| HANG_WATCH_S | EXPERIMENT | number | unset |  |  |  |  | 12 (20,8,4) | run.rs:222 |  |
| POKE | DEAD | ? | ? |  |  |  |  |  | run.rs:311 |  |
| SKIP_CPU_CHECK | PLAY | ? | ? |  |  |  |  |  | run.rs:8 | config |
| WATCH | DEAD | ? | ? |  |  |  |  |  | run.rs:280 |  |

### app/translate

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| DUMP_MATCH | DEAD | value | ? |  |  |  |  |  | translate.rs:523 |  |
| EMIT_DUMP | DIAG | path/file | unset |  |  |  | 1 |  | translate.rs:1007 (+8) |  |
| FAIL_DUMP | DEAD | ? | ? |  |  |  |  |  | translate.rs:562 |  |
| HOST_RDNA | DEAD | on if =1 | off |  |  |  |  |  | translate.rs:277 (+1) |  |
| PAIRS | DEAD | value | ? |  |  |  |  |  | translate.rs:290 |  |
| SHADER_CENSUS | DIAG | path/file | unset |  |  |  | 1 |  | translate.rs:690 (+1) |  |
| TRANSLATE_ONLY | DEAD | value | ? |  |  |  |  |  | translate.rs:498 |  |
| WARM_SECONDS | DEAD | number | unset |  |  |  |  |  | translate.rs:180 |  |

### core/config

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| CACHE_DIR | PLAY | path/file | unset |  | %USERPROFILE%/gta/ext/cgbj_cache |  | 2 | 21 (%USERPROFILE%/gta/ext/cgbj_cache,%USERPROFILE%/gta/ext/vnv_cache,%USERPROFILE%/gta/ext/peppa_cache) | config.rs:88 |  |
| CONFIG | PLAY | path/file | unset | C: |  | =C: BEST=C: DLSS=C: FG=C: RT6=C: RT8=C: RT_FG=C: | 14 | 3 (C:) | config.rs:125 (+2) |  |
| DATA_DIR | PLAY | path/file | unset |  |  |  |  |  | config.rs:91 | config |
| GAME_DIR | PLAY | path/file | unset |  |  |  |  |  | config.rs:95 (+2) | config |
| TEST_TITLES | PLAY | path/file | unset |  |  |  |  |  | config.rs:82 (+2) | config |

### core/logging

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| LOG | PLAY | ? | ? |  |  |  |  |  | logging.rs:21 | config |

### gpu/ab

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| AB | EXPERIMENT | number | unset |  |  |  |  | 4 (10) | ab.rs:26 |  |

### gpu/ambient

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| AMBIENT | EXPERIMENT | number | unset |  |  |  | 1 | 7 (0.8) | ambient.rs:97 |  |
| AMBIENT_AIR | PLAY | number | 0.0 |  |  |  | 1 | 7 (1) | ambient.rs:110 |  |
| AMBIENT_SHADE | DEAD | number | unset |  |  |  |  |  | ambient.rs:120 |  |

### gpu/book

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| BOOK | DIAG | on unless =0 | on |  |  |  |  |  | book.rs:77 |  |
| SLOT_CHECK | DEAD | on if set, not 0 | off |  |  |  |  |  | book.rs:86 |  |

### gpu/capsule_cap

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| CAPSULE | DIAG | value | ? |  |  |  | 2 | 34 (C:,%USERPROFILE%/gta/ext/caps/cggi5,%USERPROFILE%/gta/ext/caps/cgcap3h) | capsule_cap.rs:64 (+2) |  |
| CAPSULE_AFTER | DIAG | on unless =0 | on |  |  |  | 3 | 6 (0) | capsule_cap.rs:1216 |  |
| CAPSULE_AFTER_DECLARED | DIAG | on unless =0 | on |  |  |  |  |  | capsule_cap.rs:1381 |  |
| CAPSULE_AFTER_MB | DIAG | number | 2048 |  |  |  |  | 16 (8192,6144,4096) | capsule_cap.rs:1289 |  |
| CAPSULE_AFTER_ONLY | DIAG | value | ? |  |  |  |  | 11 (b0fc38d36f25b863,0dd520d405264736,20b78ee1) | capsule_cap.rs:1389 |  |
| CAPSULE_ALSO | DIAG | value | ? |  |  |  | 1 | 32 (0dd520d405264736,0560ac646b358460,f22a76fcb967ee59) | capsule_cap.rs:913 |  |
| CAPSULE_BEFORE | DIAG | on unless =0 | on |  |  |  |  |  | capsule_cap.rs:1185 |  |
| CAPSULE_BY_ADDRESS | DEAD | on if =1 | off |  |  |  |  |  | capsule_cap.rs:1062 |  |
| CAPSULE_FRAMES | DIAG | number | 400u64 |  |  |  | 1 | 34 (2,1,8) | capsule_cap.rs:134 (+2) |  |
| CAPSULE_FREE_GB | DIAG | number | 8 |  |  |  |  | 5 (4) | capsule_cap.rs:1272 |  |
| CAPSULE_MAX_GB | DIAG | number | 8 |  |  |  | 1 | 28 (8,4,12) | capsule_cap.rs:275 |  |
| CAPSULE_READ_TEXTURE_MB | DIAG | number | 4 |  |  |  |  | 16 (64) | capsule_cap.rs:1069 |  |
| CAPSULE_TEXTURE_MB | DEAD | number | 256 |  |  |  |  |  | capsule_cap.rs:1077 |  |
| CAPSULE_TRACE | DIAG | value | ? |  |  |  |  | 2 (0x212738000:0x1000) | capsule_cap.rs:110 |  |
| CAPSULE_WHEN | DIAG | number | u64::MAX |  |  |  | 1 | 34 (frame:1150,frame:2700,frame:1750) | capsule_cap.rs:192 (+2) |  |
| CAPSULE_WINDOW | DEAD | value | ? |  |  |  |  |  | capsule_cap.rs:933 (+1) |  |
| RECORD | DIAG | on if set (any value) | off |  |  |  | 2 | 4 (%USERPROFILE%/gta/ext/rec/gs2_cell,%USERPROFILE%/gta/ext/rec/gs2_intro_r,%USERPROFILE%/gta/ext/rec/gs2_water) | capsule_cap.rs:299 (+2) |  |

### gpu/capture

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| CAPTURE | DIAG | path/file | unset |  |  | = BEST= DLSS= FG= RT6= RT8= RT_FG= | 2 |  | capture.rs:15 |  |
| CAPTURE_FRAMES | DIAG | number | unset |  |  |  | 3 |  | capture.rs:25 |  |
| CAPTURE_WORLD | DIAG | on if set (any value) | off |  |  |  | 2 |  | capture.rs:120 |  |
| CAPTURE_WORLD_ALSO | DEAD | number | unset |  |  |  |  |  | capture.rs:43 |  |
| DUMP_TARGETS | DEAD | on if set, not 0 | off |  |  |  |  |  | capture.rs:374 |  |

### gpu/census

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| CENSUS | DIAG | on if =1 | off |  |  |  |  | 1 (1) | census.rs:23 |  |
| CENSUS_SECONDS | DEAD | number | 10 |  |  |  |  |  | census.rs:29 |  |
| SKIP_WC_BACK | PLAY | on unless =0 | on |  |  |  | 1 | 9 (0,1) | census.rs:64 (+1) |  |
| SKIP_WC_COMPARE | DEAD | on if =1 | off |  |  |  |  |  | census.rs:79 |  |
| SKIP_WC_KEEP | PLAY | number | 1 << 20 |  |  |  | 1 | 2 (1048576) | census.rs:122 (+1) |  |

### gpu/copystat

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| BARRIER_TEST | DEAD | value | ? |  |  |  |  |  | copystat.rs:275 |  |
| COPY_MODE | DEAD | value | ? |  |  |  |  |  | copystat.rs:179 |  |
| SLOT_EVICT | EXPERIMENT | on if =1 | off |  |  |  | 1 | 15 (1) | copystat.rs:741 (+1) |  |

### gpu/cores

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| FAST_CORES | PLAY | number | 2 |  |  |  |  |  | cores.rs:48 |  |

### gpu/descriptor

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| DYNAMIC_SLOTS | DEAD | number | unset |  |  |  |  |  | descriptor/host.rs:1630 |  |
| HEAP_SYNC | PLAY | on unless =0 | on |  |  |  |  |  | descriptor.rs:168 (+1) | off-switch never used |
| HEAP_SYNC_ASIDE | PLAY | on unless =0 | on |  |  |  |  |  | descriptor.rs:183 | off-switch never used |
| HEAP_SYNC_EARLY | PLAY | number | 4u64 |  |  |  |  |  | descriptor.rs:195 |  |
| KEEP_SHOWN | DEAD | number | 1 |  |  |  |  |  | descriptor/host.rs:4893 (+2) |  |
| KEEP_VIEWS | PLAY | on unless =0 | on |  |  |  |  |  | descriptor/host.rs:4817 | off-switch never used |
| LENT_HEAP | PLAY | on unless =0 | on |  |  |  |  |  | descriptor.rs:591 | off-switch never used |
| QUICK_MIRROR | PLAY | on unless =0 | on |  |  |  |  |  | descriptor/host.rs:4978 | off-switch never used |
| RAW_VIEWS | PLAY | on unless =0 | on |  |  |  |  |  | descriptor/host.rs:1542 | off-switch never used |
| RAW_VIEW_CLAMP | PLAY | on unless =0 | on |  |  |  |  |  | descriptor/host.rs:23 | off-switch never used |
| SHOW_AFTER | PLAY | on if set, not 0 | off |  | 1 |  | 3 | 24 (1,0) | descriptor/host.rs:317 |  |
| SLOT_HOLDS | PLAY | on unless =0 | on |  |  |  |  |  | descriptor/host.rs:3278 | off-switch never used |
| STALE_TEXTURES | DEAD | value | ? |  |  |  |  |  | descriptor/host.rs:859 |  |
| TABLED_TEXTURES | DEAD | ? | ? |  |  |  |  |  | descriptor/host.rs:964 |  |
| TEXTURE_AWAY_MS | PLAY | number | AWAY_MS |  |  |  |  |  | descriptor/host.rs:2320 |  |
| VIEW_BYTES | PLAY | on unless =0 | on |  |  |  |  |  | descriptor/host.rs:1378 | off-switch never used |
| VIEW_COPY | PLAY | off if =0 | on |  |  |  |  |  | descriptor/host.rs:3681 | off-switch never used |
| VIEW_EXTENT | PLAY | on unless =0 | on |  |  |  |  |  | descriptor/host.rs:4010 | off-switch never used |
| VIEW_INLINE | PLAY | on unless =0 | on |  |  |  |  |  | descriptor.rs:901 | off-switch never used |

### gpu/draw

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| BAKE_EXACT | PLAY | on unless =0 | on |  |  |  |  |  | draw.rs:204 | off-switch never used |
| BAKE_TEXTURES_MS | DEAD | ? | ? |  |  |  |  |  | draw.rs:188 |  |
| EARLY_TEXTURES_MS | DEAD | ? | ? |  |  |  |  |  | draw.rs:188 |  |
| HEAP_SPREAD | PLAY | on unless =0 | on |  |  |  |  |  | draw.rs:627 | off-switch never used |
| INDIRECT_BATCH | PLAY | value | ? |  | 2 |  | 2 | 21 (2) | draw.rs:379 |  |
| INDIRECT_WINDOW | PLAY | on if =1 | off |  | 1 |  | 2 | 21 (1) | draw.rs:347 |  |
| MESH_TEST | DEAD | value | ? |  |  |  |  |  | draw.rs:532 (+1) |  |
| RECHECK_SOON | DIAG | on unless =0 | on |  |  |  |  |  | draw.rs:212 |  |
| SCISSOR_TEST | DEAD | value | ? |  |  |  |  |  | draw.rs:523 |  |
| WRITE_SKIP | PLAY | on unless =0 | on |  |  |  |  |  | draw.rs:280 | off-switch never used |

### gpu/dxgi

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| DISPLAY_MODE | PLAY | number | unset |  |  |  |  |  | dxgi.rs:238 | config |

### gpu/faultbook

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| FAULT_BOOK | DIAG | number | unset |  |  |  | 1 |  | faultbook.rs:87 |  |
| FAULT_BOOK_AT | DEAD | number | unset |  |  |  |  |  | faultbook.rs:88 |  |

### gpu/frame

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| LATE_WAITS | DEAD | on if =1 | off |  |  |  |  |  | frame.rs:150 |  |

### gpu/host

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| BURY_ASIDE | EXPERIMENT | on if =1 | off |  |  |  | 1 | 1 (1) | host.rs:591 (+1) |  |
| BURY_LAG | PLAY | number | default |  |  |  |  |  | host.rs:559 |  |
| CARD_ALL | DEAD | on if =1 | off |  |  |  |  |  | host/upcheck.rs:954 (+1) |  |
| CARD_AWAKE | PLAY | value | ? |  | 1 |  | 1 | 14 (1) | host/awake.rs:66 |  |
| CARD_REHASH_RUNS | PLAY | on if =1 | off |  | 1 |  | 3 | 21 (1) | host.rs:2302 |  |
| CARD_SPANS | DEAD | on if =1 | off |  |  |  |  |  | host/spans.rs:69 |  |
| CARD_STEPS | PLAY | on if =1 | off |  | 2 |  | 2 | 22 (2,0) | host/card_steps.rs:79 |  |
| COPIES_IN_PLACE | PLAY | on unless =0 | on |  |  |  |  |  | host/place.rs:43 | off-switch never used |
| D3D12_BACKGROUND | PLAY | off if =0 | on | 0 |  | RT6=0 RT8=0 RT_FG=0 | 1 | 200 (0) | host.rs:1065 |  |
| D3D12_DEBUG | PLAY | on if set, not 0 | off |  |  |  | 1 | 3 (1) | host.rs:992 (+1) | config |
| D3D12_GBV | PLAY | on if set, not 0 | off |  |  |  |  |  | host.rs:1003 | config |
| D3D12_WARP | PLAY | on if set, not 0 | off |  |  |  | 3 |  | host.rs:1041 (+2) | config |
| FETCH_CHECK | DIAG | on if =1 | off |  |  |  | 1 | 1 (1) | host/torn.rs:35 |  |
| FG_NATIVE_QUEUE | EXPERIMENT | on if =1 | off |  |  |  |  | 1 (1) | host.rs:1092 |  |
| HEAP_PASS_ASIDE | PLAY | on unless =0 | on |  |  |  |  |  | host/aside.rs:47 | off-switch never used |
| JOIN_COPIES | PLAY | on if =1 | off |  | 1 |  | 3 | 21 (1) | host.rs:4091 |  |
| JOIN_PARTS | PLAY | number | 1 |  | 8 |  | 2 | 21 (8) | host.rs:3332 (+1) |  |
| KEEP_FREED | PLAY | on unless =0 | on |  |  |  |  |  | host.rs:425 | off-switch never used |
| PANEL | DEAD | on if set, not 0 | off |  |  |  |  |  | host/panel.rs:39 |  |
| PLACED_FILLS | PLAY | on if =1 | off | 1 |  | RT6=1 RT8=1 RT_FG=1 |  | 123 (1,0) | host/place.rs:210 (+1) |  |
| PLACED_ORDER | PLAY | on if set, not 0 | off | 1 |  | RT6=1 RT8=1 RT_FG=1 | 1 | 136 (1) | host/card_steps.rs:106 (+2) |  |
| RELAY_COPY | PLAY | on if =1 | off |  | 1 |  | 2 | 21 (1) | host.rs:2707 |  |
| RESIDENCY_PRIORITY | DEAD | on if =1 | off |  |  |  |  |  | host.rs:363 |  |
| SEND_BAR | DEAD | on if =1 | off |  |  |  |  |  | host/send.rs:135 |  |
| SEND_OWN | PLAY | on unless =0 | on |  |  |  |  |  | host/send.rs:27 | off-switch never used |
| SWEEP | PLAY | on unless =0 | on |  |  |  |  |  | host.rs:486 | off-switch never used |
| TEXTURE_KEEP | PLAY | on unless =0 | on |  |  |  |  |  | host.rs:179 (+1) | off-switch never used |
| TITLE | PLAY | ? | ? |  |  |  | 2 |  | host.rs:9725 | config |
| TRAIL | PLAY | on unless =0 | on |  |  |  |  |  | host.rs:652 | off-switch never used |
| UNDER_WORDS | PLAY | on unless =0 | on |  |  |  |  |  | host/send.rs:60 | off-switch never used |
| UPCOPY_CHECK | DEAD | on if =1 | off |  |  |  |  |  | host/upcheck.rs:33 |  |
| WAIT_RESIDENT | PLAY | on unless =0 | on |  |  |  |  |  | host.rs:220 | off-switch never used |
| WALLS_TRACE | DEAD | on if =1 | off |  |  |  |  |  | host.rs:4159 (+1) |  |

### gpu/hosttrace

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| HOST_TRACE | DEAD | number | default |  |  |  |  |  | hosttrace.rs:68 |  |
| HOST_TRACE_AT | DEAD | path/file | unset |  |  |  |  |  | hosttrace.rs:71 |  |
| HOST_TRACE_FRAMES | DEAD | path/file | unset |  |  |  |  |  | hosttrace.rs:71 |  |
| HOST_TRACE_WHEN | DEAD | number | default |  |  |  |  |  | hosttrace.rs:70 |  |

### gpu/indirect

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| INDIRECT_REST | DEAD | on if =1 | off |  |  |  |  |  | indirect.rs:323 |  |
| INDIRECT_WIDE | PLAY | on unless =0 | on |  |  |  |  |  | indirect.rs:288 | off-switch never used |

### gpu/inplace

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| INPLACE | DEAD | number | 0 |  |  |  |  |  | inplace.rs:89 |  |
| INPLACE_MB | PLAY | number | 4096 |  |  |  |  |  | inplace.rs:97 |  |
| INPLACE_PROBE | DEAD | number | 0 |  |  |  |  |  | inplace.rs:62 |  |
| INPLACE_PROBE_MB | DEAD | number | 64usize |  |  |  |  |  | inplace.rs:1270 |  |

### gpu/land

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| LAND | PLAY | on unless =0 | on |  |  |  |  |  | land.rs:46 | off-switch never used |
| LAND_ANYTIME | PLAY | on unless =0 | on |  |  |  |  |  | land.rs:475 | off-switch never used |
| LAND_BESIDE | PLAY | on unless =0 | on |  |  |  |  |  | land.rs:62 | off-switch never used |
| LAND_SKIP | DEAD | on if =1 | off |  |  |  |  |  | land.rs:69 |  |
| LAND_TAKEN | PLAY | on unless =0 | on |  |  |  |  |  | land.rs:511 | off-switch never used |
| LAND_THREADS | PLAY | number | 2 |  |  |  |  |  | land.rs:54 |  |
| UNDER_THREADS | PLAY | number | 6usize |  |  |  |  |  | land.rs:336 |  |
| VIEW_THREADS | PLAY | number | if records { 6usize } else { 4 } |  |  |  |  |  | land.rs:351 |  |

### gpu/list

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| COPY_OVER_TITLE | DEAD | value | ? |  |  |  |  |  | list.rs:1159 |  |
| CUT_WRITES | DEAD | on if =1 | off |  |  |  |  |  | list.rs:2287 |  |
| LIST_POOL | PLAY | on unless =0 | on |  |  |  |  |  | list.rs:254 | off-switch never used |
| READ_BACK | PLAY | on unless =0 | on |  |  |  |  |  | list.rs:1253 | off-switch never used |
| THIN | PLAY | on unless set otherwise (off in unit tests) | on |  | 1 |  | 2 | 21 (1) | list/thin.rs:62 (+2) |  |
| THIN_THREADS | PLAY | number | 8usize |  |  |  |  |  | list/thin.rs:320 |  |
| WAIT_ASK | DEAD | on if =1 | off |  |  |  |  |  | list.rs:2075 |  |

### gpu/live

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| LIVE_AT | EXPERIMENT | path/file | unset |  |  |  | 1 | 5 (f1900:VICTORY_PLACED_FILLS=0,f1900:VICTORY_TEX_BY_ADDRESS=1,f1900:VICTORY_TEXTURE_SMOOTH_MB=64) | live.rs:117 (+1) |  |
| LIVE_FILE | DEAD | path/file | unset |  |  |  |  |  | live.rs:118 (+1) |  |
| TEX_BY_ADDRESS | PLAY | on if =1 | off | 0 |  | RT8=0 RT_FG=0 |  | 75 (0,1) | live.rs:52 (+2) | =1 runs the tile-out pass; SET AT ALL (0 too) arms marking + fault halves (+ walker rebind on play-rt8) |

### gpu/memory

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| BVH_SIZES_WAIT | DEAD | on if =1 | off |  |  |  |  |  | memory.rs:997 |  |
| BVH_TRACE | DEAD | on if =1 | off |  |  |  |  |  | memory.rs:1279 |  |
| FAULTS_ALL | PLAY | number | 2048 |  |  |  |  | 2 (16384) | memory.rs:115 |  |
| FAULT_SPLIT | EXPERIMENT | on if =1 | off |  |  |  |  | 4 (1) | memory.rs:133 | fault buffer halves (builder / readers); play-rt8: diagnostics only, or armed by TEX_BY_ADDRESS |
| MEMORY_ARENAS_MOST | PLAY | number | usize::MAX |  |  |  |  |  | memory.rs:476 |  |
| MEMORY_DUMP | DEAD | path/file | unset |  |  |  |  |  | memory.rs:1385 |  |

### gpu/picked

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| PICKED_MB | PLAY | number | 32 |  |  |  |  |  | picked.rs:76 |  |
| PICKED_WRITES | DEAD | value | ? |  |  |  |  |  | picked.rs:60 |  |

### gpu/pipeline

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| ACTIVATE_RAYS | PLAY | off if =0 | on |  |  |  |  |  | pipeline/make.rs:80 (+1) | off-switch never used |
| BVH_BUILDER | PLAY | on if =1 | off | 1 |  | BEST=1 RT6=1 RT8=1 RT_FG=1 | 1 | 265 (1,0) | pipeline.rs:359 (+2) |  |
| BVH_QUARANTINE | DEAD | on if =1 | off |  |  |  |  |  | pipeline.rs:333 |  |
| EARLY_ALL | DEAD | on if =1 | off |  |  |  |  |  | pipeline/library.rs:786 |  |
| LIBRARY_HANDLE | PLAY | on unless =0 | on |  |  |  |  |  | pipeline/library.rs:95 | off-switch never used |
| LIBRARY_LOCK | DEAD | on if =1 | off |  |  |  |  |  | pipeline/library.rs:432 |  |
| LIBRARY_MAP | PLAY | on unless =0 | on |  |  |  |  |  | pipeline/library.rs:86 | off-switch never used |
| LIBRARY_TRIM | PLAY | on unless =0 | on |  |  |  |  |  | pipeline/library.rs:375 | off-switch never used |
| PIPELINE_BOOK | DIAG | on if =1 | off |  |  |  | 1 | 7 (1) | pipeline/known.rs:43 |  |
| PIPELINE_COMPUTE_WAIT | PLAY | on unless =0 | on |  |  |  |  |  | pipeline/make.rs:285 | off-switch never used |
| PIPELINE_LOWEST | PLAY | on unless =0 | on |  |  |  | 1 | 1 (1) | pipeline/make.rs:573 |  |
| PIPELINE_SLOW | PLAY | off if =0 | on |  |  |  |  |  | pipeline/make.rs:420 | off-switch never used |
| PIPELINE_WAIT_LONG | DEAD | on if =1 | off |  |  |  |  |  | pipeline/make.rs:400 |  |
| PIPELINE_WAIT_MS | EXPERIMENT | number | unset |  |  |  | 1 | 1 (150) | pipeline/make.rs:211 |  |
| PIPELINE_WAIT_SHARED | PLAY | on unless =0 | on |  |  |  |  |  | pipeline/make.rs:321 | off-switch never used |
| PIPELINE_WORKERS | EXPERIMENT | number | unset |  |  |  | 1 | 1 (6) | pipeline/make.rs:557 |  |
| ROOT_SRV_DIRECT | DEAD | ? | ? |  |  |  |  |  | pipeline/host.rs:355 |  |
| RT_RESOLVE | DEAD | on if =1 | off |  |  |  |  |  | pipeline/make.rs:71 |  |
| SAMPLER_ORDER | DIAG | on unless =0 | on |  |  |  |  |  | pipeline/samplers.rs:82 |  |
| SCREEN_WAIT_MS | PLAY | number | 10_000 |  |  |  |  |  | pipeline/make.rs:225 |  |
| SHADER_SAVE | EXPERIMENT | path/file | unset |  |  |  | 1 |  | pipeline.rs:170 | no job in the window; scripts: vg6_try.sh |
| SKIP_PIPELINES | DEAD | number | unset |  |  |  |  |  | pipeline.rs:525 |  |

### gpu/pool

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| RIPE_BLOCKS | PLAY | number | 12 |  |  |  | 1 | 7 (0) | pool.rs:101 |  |
| TEXTURE_POOL | PLAY | on unless =0 | on |  |  |  | 1 | 7 (1) | pool.rs:84 |  |

### gpu/popwatch

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| POP_ALL | DEAD | on if =1 | off |  |  |  |  |  | popwatch.rs:314 |  |
| POP_FOLDER | DEAD | path/file | unset |  |  |  |  |  | popwatch.rs:295 |  |
| POP_WATCH | DIAG | number | unset |  |  |  |  | 2 (150-330) | popwatch.rs:46 |  |

### gpu/queue

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| ASYNC_SUBMIT | DEAD | on if =1 | off |  |  |  |  |  | queue/behind.rs:920 (+2) |  |
| CUT_WAITS | PLAY | on unless =0 | on |  |  |  |  |  | queue.rs:113 | off-switch never used |
| GPU_LOAD_MS | DEAD | number | 0 |  |  |  |  |  | queue.rs:867 |  |
| MAP_ASYNC | EXPERIMENT | on if =1 | off |  |  |  |  | 9 (1,2) | queue.rs:1253 |  |
| MERGE_SUBMISSIONS | PLAY | on unless =0 | on |  |  |  | 1 | 1 (1) | queue/behind.rs:875 (+1) |  |
| MERGE_SUBMISSIONS_US | PLAY | number | 200 |  |  |  |  |  | queue/behind.rs:882 |  |
| QUEUE_WAIT | PLAY | on unless =0 | on |  |  |  |  |  | queue.rs:75 | off-switch never used |
| SPLIT_WAITS | PLAY | on unless =0 | on |  |  |  |  |  | queue.rs:94 | off-switch never used |
| SUBMIT_DEPTH | PLAY | number | 64 |  |  |  |  |  | queue/behind.rs:889 |  |
| SUBMIT_FRAMES | PLAY | number | 1 |  |  |  |  |  | queue/behind.rs:897 |  |
| WAIT_FORCE | PLAY | on unless =0 | on |  |  |  |  |  | queue.rs:123 | off-switch never used |

### gpu/remapland

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| REMAP_LANDING | PLAY | on unless =0 | on |  |  |  |  |  | remapland.rs:78 | off-switch never used |

### gpu/replay

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| RECORD_ALWAYS | DIAG | on unless =0 | on |  |  |  | 1 |  | replay/record.rs:70 |  |
| RECORD_AT | DEAD | path/file | unset |  |  |  |  |  | replay/record.rs:65 |  |
| RECORD_FRAMES | DEAD | number | unset |  |  |  |  |  | replay/record.rs:66 |  |
| REPLAY_GBV | DIAG | on if set (any value) | off |  |  |  | 1 |  | replay/play.rs:3549 |  |
| REPLAY_MASTERS_PC | DEAD | on if =1 | off |  |  |  |  |  | replay/play.rs:1865 |  |
| REPLAY_PEEK | DEAD | on if set (any value) | off |  |  |  |  |  | replay/play/diverge.rs:975 |  |
| REPLAY_STAMPS | DIAG | ? | ? |  |  |  | 4 |  | replay/play.rs:3296 |  |
| REPLAY_WARP | DIAG | on if =1 | off |  |  |  | 1 |  | replay/play.rs:3572 |  |

### gpu/resource

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| ALIAS_COPY | PLAY | on unless =0 | on |  |  |  |  |  | resource.rs:1560 (+1) | off-switch never used |
| CARD_ROOM_FOR_TARGETS_MB | DEAD | number | unset |  |  |  |  |  | resource.rs:1893 |  |
| DEPTH_TWINS | PLAY | on unless =0 | on |  |  |  |  |  | resource.rs:465 (+2) | off-switch never used |
| HELD_LEVELS | PLAY | on unless =0 | on |  |  |  |  |  | resource.rs:1291 | off-switch never used |
| LAZY_TEXTURES | PLAY | on unless =0 | on |  |  |  |  |  | resource.rs:1627 | off-switch never used |
| PLACED_FILLER | DEAD | on if =1 | off |  |  |  |  |  | resource.rs:3446 |  |
| SLOT_EVICT_LOW_PERCENT | PLAY | number | 85 |  |  |  |  |  | resource.rs:2361 |  |
| SLOT_EVICT_MB | PLAY | number | high.saturating_sub(10) |  |  |  |  |  | resource.rs:2362 |  |
| SLOT_EVICT_PERCENT | PLAY | number | 85 |  |  |  |  |  | resource.rs:2360 |  |
| TEXTURE_BUDGET_MB | DEAD | number | unset |  |  |  |  |  | resource.rs:1845 |  |
| TEXTURE_ROOM_PERCENT | DEAD | number | unset |  |  |  |  |  | resource.rs:1932 |  |
| TEXTURE_SWEEP | PLAY | on unless =0 | on |  |  |  |  |  | resource.rs:2186 (+1) | off-switch never used |
| VRAM_TARGET | DEAD | number | unset |  |  |  |  |  | resource.rs:2212 |  |

### gpu/safecopy

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| SAFE_COPY | PLAY | on unless =0 | on |  |  |  |  |  | safecopy.rs:325 | off-switch never used |

### gpu/shader_cache

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| TRANSLATOR | PLAY | ? | ? |  |  |  |  |  | shader_cache.rs:57 | config |

### gpu/shadow

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| CARD_BUFFERS | PLAY | on unless =0 | on |  |  |  |  |  | shadow.rs:166 (+1) | off-switch never used |
| CARD_BUFFERS_MB | EXPERIMENT | ? | ? |  |  |  | 1 | 1 (2048) | shadow.rs:225 |  |
| CARD_BUFFERS_MIN_KB | PLAY | number | unset |  | 64 |  | 2 | 21 (64) | shadow.rs:232 |  |
| CARD_BUFFERS_MIN_MB | DEAD | ? | ? |  |  |  |  |  | shadow.rs:224 |  |
| CARD_ROOM_FOR_BUFFERS | PLAY | on unless =0 | on |  |  |  |  |  | shadow.rs:284 | off-switch never used |
| CARD_WINDOWS_MB | DEAD | number | 0 |  |  |  |  |  | shadow.rs:457 |  |
| RELAY | PLAY | on unless set otherwise (off in unit tests) | on | 2 | 2 | =2 BEST=2 DLSS=2 FG=2 RT6=2 RT8=2 RT_FG=2 | 3 | 251 (2,1) | shadow.rs:929 (+3) |  |
| WIDE_BACK | PLAY | on unless =0 | on |  | 1 |  | 2 | 21 (1) | shadow.rs:1460 |  |
| WINDOWS_BAR_MB | DEAD | number | 0 |  |  |  |  |  | shadow.rs:495 |  |
| WINDOWS_OWN | DEAD | on if =1 | off |  |  |  |  |  | shadow.rs:533 |  |

### gpu/streamline

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| DLSS | PLAY | number | unset | quality |  | BEST=quality DLSS=quality FG=quality RT6=quality RT8=quality RT_FG=quality | 3 | 256 (quality,1) | streamline.rs:505 |  |
| DLSS_JITTER | DEAD | number | unset |  |  |  |  |  | streamline.rs:525 |  |
| FG_BUFFERS | PLAY | number | ours.max(3) |  |  |  |  |  | streamline.rs:927 |  |
| FG_PACE | PLAY | number | "" |  |  |  |  | 2 (present) | streamline.rs:982 |  |
| FG_TRACE | DEAD | on if =1 | off |  |  |  |  |  | streamline.rs:1080 |  |
| FG_VRAM_RESERVE | EXPERIMENT | number | unset |  |  |  |  | 7 (0,fifth) | streamline.rs:1660 |  |
| FRAMEGEN | PLAY | on if set, not 0 | off | 0 |  | BEST=1 DLSS= FG=1 RT6=0 RT8=0 RT_FG=1 | 1 | 242 (0,1) | streamline.rs:496 |  |
| FRAMEGEN_CYCLE | DEAD | number | 0 |  |  |  |  |  | streamline.rs:1626 |  |
| FRAMEGEN_HUDLESS | PLAY | on unless =0 | on |  |  |  |  |  | streamline.rs:1990 | off-switch never used |
| FRAMEGEN_UI | PLAY | on unless =0 | on |  |  |  |  |  | streamline.rs:1784 | off-switch never used |
| FRAMEGEN_X | EXPERIMENT | number | unset |  |  |  |  | 2 (0) | streamline.rs:1579 |  |
| PRESENT_QUEUE | PLAY | off if =0 | on |  |  |  |  |  | streamline.rs:2130 | off-switch never used |
| REFLEX_MODE | EXPERIMENT | number | 0 |  |  |  |  | 5 (0,1) | streamline.rs:843 |  |
| REFLEX_SLEEP | PLAY | on unless =0 | on |  |  |  |  | 2 (0) | streamline.rs:1023 |  |
| SL_DROP_PROXY | EXPERIMENT | on if =1 | off |  |  |  | 1 |  | streamline.rs:876 | no job in the window; scripts: dlss_check.sh |
| STREAMLINE_DIR | PLAY | path/file | unset | C: |  | BEST=C: DLSS=C: FG=C: RT6=C: RT8=C: RT_FG=C: | 2 | 256 (%USERPROFILE%/gta/ext/sdk/streamline-v2.14.16/bin/x64,C:) | streamline.rs:561 |  |
| STREAMLINE_LOG | DIAG | value | ? |  |  |  | 1 |  | streamline.rs:608 (+1) |  |

### gpu/texaddr

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| RTC_FRAMES | DIAG | ? | ? |  |  |  |  | 2 (1300-3800) | texaddr.rs:810 |  |
| RTC_ORDER | DIAG | ? | ? |  |  |  | 1 | 2 (1) | texaddr.rs:799 |  |
| RTC_PROBE | DIAG | ? | ? |  |  |  | 1 | 9 (1) | texaddr.rs:804 |  |
| RTC_PROBE_KIND | DEAD | ? | ? |  |  |  |  |  | texaddr.rs:1082 |  |
| RTC_PROBE_PARTS | DIAG | value | ? |  |  |  |  | 4 (reset,states,locks) | texaddr.rs:1269 |  |
| TEX_REBIND | PLAY | on unless =0 | on |  |  |  |  | 6 (1) | texaddr.rs:703 | walker rebind; play-rt8: only while TEX_BY_ADDRESS is set (armed) |

### gpu/texback

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| TEXTURE_BACK | DEAD | value | ? |  |  |  |  |  | texback.rs:34 |  |
| TEXTURE_BACK_SEED | DEAD | on if =1 | off |  |  |  |  |  | texback.rs:66 |  |

### gpu/texture

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| COMMITTED_QUERY | DEAD | on if =1 | off |  |  |  |  |  | texture.rs:1785 |  |
| LATE_UPLOADS | PLAY | on unless =0 | on |  |  |  |  |  | texture.rs:914 (+1) | off-switch never used |
| MAPPED_BY_PAGE | DEAD | on if =1 | off |  |  |  |  |  | texture.rs:1880 |  |
| MAPPED_BY_VIEWS | PLAY | on unless =0 | on |  |  |  |  |  | texture.rs:1870 | off-switch never used |
| TEXTURE_COPY | DEAD | on if =1 | off |  |  |  |  |  | texture.rs:458 |  |
| TEXTURE_FILL | PLAY | on unless =0 | on |  |  |  |  |  | texture.rs:394 | off-switch never used |
| TEXTURE_GUARD | PLAY | on unless =0 | on |  |  |  |  |  | texture.rs:1387 | off-switch never used |
| TEXTURE_HOT | PLAY | on unless =0 | on |  |  |  |  |  | texture.rs:133 | off-switch never used |
| TEXTURE_NO_WAIT | PLAY | on if =1 | off |  | 1 |  | 4 | 21 (1) | texture.rs:376 |  |
| TEXTURE_ONCE | PLAY | on unless =0 | on |  |  |  |  |  | texture.rs:685 | off-switch never used |
| TEXTURE_SAME | PLAY | on unless =0 | on |  |  |  |  |  | texture.rs:1708 | off-switch never used |
| UPLOAD_AHEAD | PLAY | on if set, not 0 | off |  | 1 |  | 2 | 21 (1) | texture/ahead.rs:46 (+2) |  |

### gpu/tiles

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| LEVELS_MIN_KB | DEAD | number | unset |  |  |  |  |  | tiles.rs:120 |  |
| LEVELS_ON_DEMAND | PLAY | on if =1 | off |  | 1 |  | 3 | 21 (1,0) | tiles.rs:81 |  |

### gpu/timeline

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| TIMELINE | EXPERIMENT | number | unset |  |  |  |  | 1 (165+171.5) | timeline/record.rs:467 |  |
| TIMELINE_AT | PLAY | number | 60.0 |  |  |  |  |  | timeline/record.rs:473 |  |
| TIMELINE_FRAMES | PLAY | number | 60.0 |  |  |  |  |  | timeline/record.rs:474 |  |

### gpu/titlewrite

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| COPY_BESIDE | DEAD | on if set (any value) | off |  |  |  |  |  | titlewrite.rs:103 (+1) |  |
| SAME_RECORDS | DIAG | on unless =0 | on |  |  |  |  |  | titlewrite.rs:185 |  |
| STORE_BESIDE | DEAD | ? | ? |  |  |  |  |  | titlewrite.rs:78 |  |
| WRITE_SITES | DEAD | ? | ? |  |  |  |  |  | titlewrite.rs:273 (+1) |  |

### gpu/upload

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| ARENAS_MB | PLAY | number | 0 | 2048 |  | RT6=2048 RT8=2048 RT_FG=2048 |  | 214 (2048) | upload.rs:142 |  |
| UPLOAD_LOW | PLAY | on unless =0 | on |  |  |  |  |  | upload.rs:42 | off-switch never used |

### gpu/watch

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| ASK_EARLY | PLAY | number | 2.0 |  |  |  |  |  | watch.rs:503 |  |
| ASK_ONCE | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:624 | off-switch never used |
| GUARD_ASK | DEAD | on if =1 | off |  |  |  |  |  | watch.rs:2196 |  |
| GUARD_HOLES | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:2419 | off-switch never used |
| GUARD_HOT | DEAD | number | 0 |  |  |  |  |  | watch.rs:1885 (+1) |  |
| GUARD_REST | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:1811 (+1) | off-switch never used |
| KNOWN_HOLES | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:1539 | off-switch never used |
| LIGHT_REFRESH | DIAG | on unless =0 | on |  |  |  |  |  | watch.rs:963 |  |
| MEMORY_OWNED | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:118 | off-switch never used |
| OPEN_ONE_VIEW | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:1789 | off-switch never used |
| PAGE_PARTS | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:54 | off-switch never used |
| PAGE_WRITES | DEAD | value | ? |  |  |  |  |  | watch.rs:2793 |  |
| PORT_GUARD | EXPERIMENT | A/B (VICTORY_AB) or env | - |  |  |  | 1 | 1 (1) | watch.rs:1003 (+1) |  |
| PORT_GUARD_PLAN | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:1035 (+1) | off-switch never used |
| TAKE_PARTS | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:924 | off-switch never used |
| VIEW_GUARD | PLAY | on unless =0 | on |  |  |  |  |  | watch.rs:2466 | off-switch never used |

### gpu/wstrim

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| TRIM_BELOW_MB | EXPERIMENT | number | 0 |  |  |  |  | 1 (12000) | wstrim.rs:48 |  |
| TRIM_GENTLE | PLAY | on unless =0 | on |  |  |  |  |  | wstrim.rs:55 | off-switch never used |

### hle/image_watch

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| IMAGE_WATCH | DEAD | ? | ? |  |  |  |  |  | image_watch.rs:51 |  |

### hle/modules

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| AUDIO_CAPTURE | DEAD | on if set (any value) | off |  |  |  |  |  | modules/audio/capture.rs:69 (+1) |  |
| AUDIO_CAPTURE_OF | DEAD | ? | ? |  |  |  |  |  | modules/audio/capture.rs:49 |  |
| DLSS_REACTIVE | DEAD | on if =1 | off |  |  |  |  |  | modules/dlss.rs:664 |  |
| DSTORAGE_HALF | DEAD | on if =1 | off |  |  |  |  |  | modules/dstorage.rs:1305 |  |
| DSTORAGE_IO | DEAD | value | ? |  |  |  |  |  | modules/dstorage.rs:301 |  |
| DSTORAGE_LOG | DIAG | path/file | unset |  |  |  |  | 4 (%USERPROFILE%/gta/ext/stream_logs/stma1.tsv,%USERPROFILE%/gta/ext/stream_logs/stmb1.tsv,%USERPROFILE%/gta/ext/stream_logs/stmc1.tsv) | modules/dstorage.rs:715 (+1) |  |
| DSTORAGE_RETRIES | PLAY | number | 12 |  |  |  |  |  | modules/dstorage.rs:1667 |  |
| DSTORAGE_STAGING_MB | DEAD | number | unset |  |  |  |  |  | modules/dstorage.rs:236 |  |
| DSTORAGE_TRACE | DEAD | number | 0 |  |  |  |  |  | modules/dstorage.rs:1057 |  |
| INPUT_LOG | DIAG | path/file | unset |  |  |  | 1 |  | modules/gameinput.rs:574 |  |
| KEYS | PLAY | value | ? |  |  | = BEST= DLSS= FG= RT6= RT8= RT_FG= | 2 |  | modules/gameinput.rs:1313 | config |
| MAP_FAST | PLAY | number | 0 | 2 |  | RT8=2 RT_FG=2 |  | 47 (2,0) | modules/xmem.rs:1519 (+1) |  |
| MAP_LEAN | PLAY | on unless =0 | on |  |  |  |  |  | modules/xmem.rs:1228 | off-switch never used |
| MAP_STATS | DIAG | on unless =0 | on |  |  |  |  |  | modules/xmem.rs:1657 |  |
| MAP_THREADS | PLAY | number | 8 |  | 1 |  | 2 | 28 (1,8) | modules/xmem.rs:1913 (+1) |  |
| ONE_PAD | PLAY | on unless =0 | on |  |  |  |  |  | modules/gameinput.rs:179 | off-switch never used |
| RELAUNCHED_FROM | DEAD | ? | ? |  |  |  |  |  | modules/lifecycle.rs:325 |  |
| SECTION_WINDOW | PLAY | on unless =0 | on |  |  |  |  |  | modules/xmem.rs:517 | off-switch never used |
| STREAM_NOTICE | PLAY | on unless =0 | on |  |  |  |  |  | modules/xmem.rs:748 | off-switch never used |
| STREAM_PRIORITY | PLAY | on unless =0 | on |  |  |  |  |  | modules/xmem.rs:1242 | off-switch never used |
| TITLE_PRIORITIES | PLAY | off if =0 | on |  |  |  |  |  | modules/kernel.rs:431 | off-switch never used |
| WINDOW_MAX | PLAY | number | unset |  |  |  |  |  | modules/lifecycle.rs:182 | config |
| XMA_DUMP | DEAD | ? | ? |  |  |  |  |  | modules/audio.rs:667 |  |
| XMEM_RT_LOW | PLAY | on if =1 | off | 1 |  | RT8=1 RT_FG=1 |  | 29 (1,high) | modules/xmem.rs:124 |  |

### hle/runtime

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| EFFICIENCY_MODE | PLAY | on if =1 | off |  |  |  |  |  | runtime.rs:382 | config |
| PROCESS_PRIORITY | PLAY | on if =1 | off |  |  |  |  |  | runtime.rs:415 | config |
| TITLE_POKE | DEAD | value | ? |  |  |  |  |  | runtime.rs:56 (+2) |  |
| TITLE_WATCHDOG | PLAY | off if =0 | on | 0 |  | RT6=0 RT8=0 RT_FG=0 | 3 | 244 (0) | runtime.rs:46 (+2) |  |

### loader/console_insn

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| CLZERO_ASK | DEAD | ? | ? |  |  |  |  |  | console_insn.rs:28 |  |
| PATCH_CLZERO | PLAY | on unless =0 | on |  |  |  |  |  | console_insn.rs:76 | off-switch never used |
| PATCH_WAITS | PLAY | on unless =0 | on |  |  |  |  |  | console_insn.rs:57 | off-switch never used |

### loader/crash

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| STACKS_AT_KILL | DEAD | on if =1 | off |  |  |  |  |  | crash.rs:513 |  |

### loader/profile

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| PROFILE | DIAG | ? | ? |  |  |  |  | 3 (45,40) | profile.rs:64 |  |

### loader/stacks

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| STACKS | DEAD | ? | ? |  |  |  |  |  | stacks.rs:27 |  |

### shader/emit

| switch | status | parse | default | RT | cg | launch | scr | jobs | read at | note |
|---|---|---|---|---|---|---|---|---|---|---|
| BVH_BOUNDS | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:232 (+1) | off-switch never used |
| BVH_FENCES | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:204 (+1) | off-switch never used |
| CAPSULE_CHAIN | DIAG | on unless =0 | on |  |  |  | 1 |  | emit/capsule_replay.rs:153 |  |
| CAPSULE_OLD | DEAD | on if set (any value) | off |  |  |  |  |  | emit/capsule_replay.rs:448 |  |
| CAPSULE_REPLAY | DIAG | value | ? |  |  |  | 1 |  | emit/capsule_replay.rs:140 |  |
| DESC_WHY | DEAD | on if set (any value) | off |  |  |  |  |  | emit/lower.rs:8117 (+1) |  |
| DXIL | EXPERIMENT | path/file | unset |  |  |  | 1 |  | emit/validator.rs:122 | no job in the window; scripts: lap_gate.py |
| F16_NEAREST | DEAD | on if =1 | off |  |  |  |  |  | emit/lower.rs:1775 (+1) |  |
| FAULT_NOTES_WAVE | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:212 (+1) | off-switch never used |
| FIRSTLANE_OWN | DEAD | on if =1 | off |  |  |  |  |  | emit/lower.rs:10616 (+1) |  |
| FIRST_HALF | PLAY | on unless =0 | on |  |  |  |  |  | emit/lower.rs:2391 (+1) | off-switch never used |
| GROUP_SYNC | DEAD | on if =1 | off |  |  |  |  |  | emit/mod.rs:192 |  |
| HELPER_OWN | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:169 (+1) | off-switch never used |
| LDS_BOUNDS | EXPERIMENT | on if =1 | off |  |  |  |  | 1 (0) | emit/lower.rs:1209 (+1) |  |
| LDS_FIRST_INIT | DEAD | on if =1 | off |  |  |  |  |  | emit/lower.rs:6302 |  |
| LDS_FLAGS | PLAY | on unless =0 | on |  |  |  |  |  | emit/lower.rs:1376 (+1) | off-switch never used |
| LDS_LOOP_ATOMICS | PLAY | on unless =0 | on |  |  |  |  |  | emit/lower.rs:1216 (+1) | off-switch never used |
| LOOPS_WAVE | DEAD | value | ? |  |  |  |  |  | emit/mod.rs:997 |  |
| LOOP_EXIT_LIMIT | DEAD | on if =1 | off |  |  |  |  |  | emit/mod.rs:150 (+1) |  |
| MEMORY_NEAR | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:223 (+1) | off-switch never used |
| MESH_OUTPUT_STRICT | DEAD | on if set (any value) | off |  |  |  |  |  | emit/lower.rs:6009 (+1) |  |
| RDNA_FLOAT | DEAD | number | unset |  |  |  |  |  | emit/mod.rs:274 |  |
| SHADER_LOOP_LIMIT | DEAD | number | unset |  |  |  |  |  | emit/mod.rs:157 |  |
| SHADER_OPT | DEAD | number | unset |  |  |  |  |  | emit/mod.rs:254 |  |
| SHADER_SOURCE_HASH | DEAD | ? | ? |  |  |  |  |  | emit/mod.rs:316 |  |
| SHADER_SWITCHES | DEAD | value | ? |  |  |  |  |  | emit/mod.rs:319 |  |
| STRICT_JOINS | DEAD | on if set (any value) | off |  |  |  |  |  | emit/lower.rs:14526 (+1) |  |
| WARP | DEAD | on if =1 | off |  |  |  |  |  | emit/host.rs:68 (+2) |  |
| WATER_TILE_SLOTS | PLAY | on unless =0 | on |  |  |  |  |  | emit/water_tile_slots.rs:56 | off-switch never used |
| WAVE_DEEP_SKIPS | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:692 (+1) | off-switch never used |
| WAVE_DUMP | DEAD | on if set (any value) | off |  |  |  |  |  | emit/lower.rs:1634 |  |
| WAVE_LOCAL | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:574 (+2) | off-switch never used |
| WAVE_OWN_BITS | PLAY | on unless =0 | on |  |  |  |  |  | emit/lower.rs:1788 (+1) | off-switch never used |
| WAVE_PAIRED | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:841 | off-switch never used |
| WAVE_PAIRED_FIRST | PLAY | on unless =0 | on |  |  |  |  | 11 (1,0) | emit/mod.rs:837 (+1) |  |
| WAVE_WHY | DEAD | on if set (any value) | off |  |  |  |  |  | emit/lower.rs:2208 (+8) |  |
| WAVE_WIDE | PLAY | on unless =0 | on |  |  |  |  |  | emit/mod.rs:790 (+2) | off-switch never used |

### Read only in unit tests (95, DIAG; not switches of a run)

TEST_D3D_DEBUG (crates/victory-gpu/tests/replay.rs:1598) BCPACK_CASES (bcpack.rs:1722) BCPACK_TABLES (bcpack.rs:1721) XMA_REFERENCE (xma.rs:1788) XMA_STREAMS (xma.rs:1743) A (ab.rs:123) B (ab.rs:123) NONE_SUCH (ab.rs:129) CAPSULE_WARP_TEST (capsule_cap.rs:1539) MEMORY_MAP (copystat.rs:532) LIST_VIEWS (descriptor/host.rs:6777) BIND_CACHE (draw.rs:1218) CARD_ACCOUNTING (draw.rs:2503) FULL_CARD_PASS (draw.rs:776) HEAP_RECHECK (draw.rs:791) HEAP_TEXTURES (draw.rs:2585) LIST_SLOTS (draw.rs:5064) READY_ONCE (draw.rs:4951) REUPLOAD_WHEN_FULL (draw.rs:784) ROOT_UAV_MB (draw.rs:1940) ROOT_VIEW_MB (draw.rs:877) TEXTURE_CATCHUP (draw.rs:2706) TEXTURE_STAGE_MB (draw.rs:2593) TEXTURE_STAGE_MS (draw.rs:2700) THREAD_DIMENSIONS (draw.rs:4788) UNWATCHED_FRAMES (draw.rs:1029) BENCH_HOLES (host.rs:11369) COPY_ASK (host.rs:8911) D3D12_DRED (host.rs:1823) DECLARE_ONCE (host.rs:4115) DIRECT_WRITES (host.rs:9102) FG_PRESENT_THREAD (host.rs:9337) FILL_TITLE (host.rs:3037) FRONT_TEXTURES (host.rs:8496) GPU_TIMING (host.rs:1902) INDIRECT_CARD_BUDGET (host.rs:1893) JOIN_LISTS (host.rs:3332) JOIN_MORE (host.rs:3338) LAND_ASIDE (host.rs:3547) LATE_WAIT (host.rs:2586) LATE_WAIT_LISTS (host.rs:2812) LATE_WAIT_WRITES (host.rs:2822) LAZY_PRELUDE (host.rs:1384) REFRESH_AHEAD (host.rs:8279) REFRESH_FRONT (host.rs:8298) SCRATCH_POOL (host.rs:2021) SEND_CHANGED (host.rs:11060) TEST_ROUNDS (host.rs:11049) WIDE_FILLS (host.rs:8468) WIDE_MERGE (host.rs:2321) WIDE_REFRESH (host.rs:8207) WIDE_TEXTURES (host.rs:8507) HOST_BENCH (hosttrace.rs:231) BENCH_CS (indirect.rs:996) BENCH_N (indirect.rs:1798) BENCH_S (indirect.rs:1221) BENCH_THREADS (indirect.rs:1932) BENCH_WARP (indirect.rs:1048) BLOCK_WAY (indirect.rs:1795) PC_DXC (pipeline/host.rs:1095) HOST_TRACE_TEST_DIR (queue/coherence_tests.rs:1317) T4_LOG (queue/coherence_tests.rs:65) T4_NEXT_FRAME (queue/coherence_tests.rs:1567) T4_TEST_DEFAULTS (queue/coherence_tests.rs:38) T4_THIRD (queue/coherence_tests.rs:1572) CARD_HASH_LEN (shadow.rs:4333) EXACT_BACK (shadow.rs:2089) KEEP_SNAPSHOTS (shadow.rs:2563) KEEP_SNAPSHOTS_MB (shadow.rs:2574) LAND_ECHO (shadow.rs:2026) MEMORY_CARD_MB (shadow.rs:5300) QUICK_FIND (shadow.rs:4865) REFRESH_CHECK (shadow.rs:3869) SNAPSHOT_POOL (shadow.rs:1294) UNDER_WIDE (shadow.rs:2173) WIDE_SPIN (shadow.rs:1479) WINDOW_KB (shadow.rs:5156) WINDOW_TAILS (shadow.rs:5195) BENCH_FILE (texture.rs:2313) TILES_TEST_CARD (tiles.rs:797) HOST_LOCK_CHILD (host.rs:172) SAVE_CHILD (modules/xgamesave.rs:1050) SAVE_OP (modules/xgamesave.rs:1050) SAVE_STOP (modules/xgamesave.rs:998) EXIT_CHILD (threads.rs:407) TRAP_LOG (thunks.rs:160) CONSOLE_DXC (emit/diff_tests.rs:655) DIFF_ONLY (emit/diff_tests.rs:1188) PROBE (emit/wave64_tests.rs:1002) REF_PS (emit/mod.rs:1987) REF_VS (emit/mod.rs:1988) TEST_CARD (emit/wave64_tests.rs:935) TRANSLATE_FILE (emit/mod.rs:1340) DECODE_DIR (gfx10/mod.rs:357) DECODE_OUT (gfx10/mod.rs:357)
