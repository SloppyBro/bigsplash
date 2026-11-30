# switches lane (hygiene, area G; 11-30)
Branch local/cg-defaults off local/play-rt8 a0c60baa (23 commits, head 76412e1b), worktree ext/vg6-defaults.
Inventory: tools/switches.py -> SWITCHES.md (defaults table + DEAD candidates on top). Smoke log lines:
tools/switches_loglines.py. Smoke without cgbase_env.txt: switches_smoke.sh (vg6_build + vg6_try --job -, one job).

- Found: RELAY (stage 2), THIN, WIDE_BACK are already on by default in play-rt8: the launcher/cgbase lines are no-ops.
- Found: TEX_BY_ADDRESS set at all ("armed") does 3 things besides the pass: walker rebind (draw.rs bind), fault-buffer
  halves (memory.rs halves(): builder and readers get a buffer each), texture-marking bookkeeping. Rebind and halves
  became defaults of their own (f3fb14cc, 69074c33); the bookkeeping stays with TEX_BY_ADDRESS set.
- 23 default commits (SWITCHES.md table): 7 launcher switches + rebind + halves + 14 cgbase_env.txt switches.
  cargo check -p victory --features diagnostics: clean (no new warnings).
- Gates 76412e1b: T1 PASS (lap gate 287 s, validate 0 lost), T4 PASS (prod 29/0, ship 29/0, 158 s).
- Smokes (p2, queued 10:51): swm = menu save FG on, world+150; swu = user save 1128 FG off, world+280. Env: only
  GAMELOCK_PRIO=0 DLSS=quality FRAMEGEN BVH_BUILDER=1 STREAMLINE_DIR CACHE_DIR + Series S profile; no cgbase_env.
  Baselines (play-rt8, full env): psbr_menu_fg1 45.2 ms/f, packed 1739; brlc1-5 46.4-56.1 ms/f, packed 842-930 first.

## Minimal launcher env (prepared for the lead, NOT applied): PLAY_GTA6_RT.cmd once PLAY_REF has local/cg-defaults
```
set VICTORY_CONFIG=%USERPROFILE%\gta\ext\victory_vg6.toml
set VICTORY_KEYS=
set VICTORY_CAPTURE=
set GAMELOCK_PRIO=0
set VICTORY_DLSS=quality
rem Frame generation: 0 off, 1 on (PLAY_GTA6_RT_FG.cmd). Ctrl+Alt+G toggles it while playing.
set VICTORY_FRAMEGEN=0
rem Ray tracing with the game's own BVH builder: 1 on, 0 off.
set VICTORY_BVH_BUILDER=1
set VICTORY_STREAMLINE_DIR=%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64
rem Keep until arming is a default of its own (swmt1: without it 55-67 ms/f, with it 43.9).
set VICTORY_TEX_BY_ADDRESS=0
set PLAY_REF=local/play-rt9
```
Dropped (now code defaults, or already were): RELAY, TITLE_WATCHDOG, D3D12_BACKGROUND, ARENAS_MB, PLACED_ORDER,
PLACED_FILLS, MAP_FAST, XMEM_RT_LOW. Old explicit lines still work if left in.
cgbase_env.txt: keep as is while any launcher points at play-rt8 or older (play_vg6.sh and vg6_try.sh apply it to
every cgbase ref). Once all play builds carry these defaults it can shrink to VICTORY_CACHE_DIR (or play_vg6.sh/vg6_try.sh
skip it for refs that contain 76412e1b: owner port).

## Smoke results (minimal env, no cgbase_env) -> lead: cg-defaults stays out of play-rt9
- swm1/swmb1 (menu FG on): alive, reach 1, devlost 0, 58.5 / 55.3 ms/f (gpu 22.3/18.1) vs play-rt8 psbr_menu_fg1 45.2
  (gpu 8.3); swu1 (user save FG off): 66.8 ms/f, w90 176.9, gpu 31 vs brlc1-5 46.4-56.1. Packed 1569/1482/930 first.
  Every defaulted feature's log line present with play-rt8's values (switches_loglines.py); only "textures read by
  address ..." (armed) absent, as designed.
- Diff of effective settings (run env + start lines, psbr_menu_fg1 vs swmb1): every defaulted value logged equal; code
  reads of each switch match (one read site each, or the same rule). Left over: TEX_BY_ADDRESS armed (texture marking:
  held()/unmark() in memory.rs's fault and hold paths) and VICTORY_SHADER_SAVE (baseline only, extra work there).
- swmt1 = swmb env + VICTORY_TEX_BY_ADDRESS=0 (14:10): 43.9 ms/f, gpu 8.3, packed 1749 first (= psbr_menu_fg1 45.2,
  gpu 8.3, 1739). => the cost is the lost ARMING of TEX_BY_ADDRESS (n=1 armed vs 3 unarmed runs at 55-67 ms/f, packed
  1482-1569 / 930 first): the texture marking (texaddr::held/unmark in memory.rs) is not timing-only bookkeeping, it
  changes how the builder's structures land. Next (not done, lead's call): on cg-defaults make unset = armed (pass off),
  =1 pass, and a new explicit off; or keep TEX_BY_ADDRESS=0 in the launcher. Then 2 menu + 2 user runs.
