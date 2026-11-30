@echo off
rem Play GTA VI: the CORRECT-RAY-TRACING candidate, 28 Nov 2026 (evening). EXPERIMENTAL and slow: about 75-100 ms a rendered frame
rem (about 13 fps rendered, about 27 shown with frame generation). Picture first, speed later.
rem Build: local/play-rt2 94f076c1 = cgbase bc94e6da (face fix, speed stack, late uploads, upstream fixes u26/u27, PAIRED_FIRST
rem   on by default: lights the common room with ray tracing) + local/dlss (DLSS, frame generation)
rem   + local/cg-rt (the game's own BVH builder, instance-node fix) + local/cg-arenas (arena room: no multi-second
rem   stalls after the world loads, the 28 Nov save loads). Smoke: psmoke_94f076c PASS, prt2 x2 + prt2us PASS.
rem Switches: DLSS quality + frame generation 2x + ray tracing (VICTORY_BVH_BUILDER=1), as PLAY_GTA6_BEST.cmd.
rem Ctrl+Alt+G toggles frame generation while playing. The first start of a new build is slow once.
rem Saves: %USERPROFILE%\gta\ext\victory_vg6\data (backup from 27 Nov in ext\victory_vg6\saves_backup_20261127).
setlocal
tasklist /FI "IMAGENAME eq DS4Windows.exe" | find /I "DS4Windows.exe" >nul || start "" "C:\Program Files\DS4Windows\DS4Windows.exe"
set VICTORY_CONFIG=%USERPROFILE%\gta\ext\victory_vg6.toml
set VICTORY_KEYS=
set VICTORY_CAPTURE=
set VICTORY_RELAY=2
set GAMELOCK_PRIO=0
set VICTORY_DLSS=quality
rem FG off by default (play-rt6: FG now costs only +4-7 ms, but rendered fps with FG is still below 20 on RT bursts). FG launcher: PLAY_GTA6_RT_FG.cmd
set VICTORY_FRAMEGEN=0
set VICTORY_BVH_BUILDER=1
rem The title has its own hang watchdog: a stall of 20-30 s (the ray-tracing builder right after the world loads,
rem psmoke_fae18da_1305) made it crash. Off for this build.
set VICTORY_TITLE_WATCHDOG=0
rem The NVIDIA driver recompiles pipelines in the background; with ray tracing that starved our D3D12 calls
rem right after the world loads (seconds a frame: burstprof2 4.4 s/frame, burstprof3 with it off 75 ms). Off here.
set VICTORY_D3D12_BACKGROUND=0
set VICTORY_STREAMLINE_DIR=%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64
rem Room for the ray-tracing builder's memory, reserved at start (without it: stalls of seconds, a crash on load).
set VICTORY_ARENAS_MB=2048
set VICTORY_PLACED_ORDER=1
set VICTORY_PLACED_FILLS=1
set VICTORY_TEX_BY_ADDRESS=0
set VICTORY_MAP_FAST=2
set VICTORY_XMEM_RT_LOW=1
set VICTORY_BVH_SIZE_ANSWER=1
set PLAY_REF=local/play-rt9
cd /d %USERPROFILE%\gta\ext
echo Starting GTA VI: correct-ray-tracing build (experimental, slow).
"C:\Program Files\Git\bin\bash.exe" $HOME/gta/harness/play_vg6.sh >> %USERPROFILE%\gta\ext\run_play_rt9.log 2>&1
echo Game exited (log: %USERPROFILE%\gta\ext\run_play_rt9.log)
pause
