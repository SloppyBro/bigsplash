@echo off
rem Play GTA VI: the "best of" build, 28 Nov 2026.
rem Build: local/play-best = cgbase 81684f45 (face fix #927, speed stack, late texture uploads, trustno1 fixes)
rem   + local/dlss 0f1f6f0a (DLSS, frame generation on its own present queue)
rem   + local/cg-rt (ray tracing: the game's own BVH builder ON, instance-node fix)
rem   + local/cg-cubearray-rb (cube-map arrays read as 2D slices).
rem Switches: DLSS quality + frame generation 2x + ray tracing (VICTORY_BVH_BUILDER=1).
rem EXPERIMENTAL: ray tracing costs ~20 ms/frame and frame generation ~30 ms/frame today, so expect a low base
rem frame rate (frame generation doubles what you see). Ctrl+Alt+G toggles frame generation while playing.
rem If it is too slow: PLAY_GTA6_DLSS.cmd (same family, no RT, no FG) once the play build is moved back.
rem Saves: %USERPROFILE%\gta\ext\victory_vg6\data (backup from 27 Nov in ext\victory_vg6\saves_backup_20261127).
setlocal
tasklist /FI "IMAGENAME eq DS4Windows.exe" | find /I "DS4Windows.exe" >nul || start "" "C:\Program Files\DS4Windows\DS4Windows.exe"
set VICTORY_CONFIG=%USERPROFILE%\gta\ext\victory_vg6.toml
set VICTORY_KEYS=
set VICTORY_CAPTURE=
set VICTORY_RELAY=2
set GAMELOCK_PRIO=0
set VICTORY_DLSS=quality
set VICTORY_FRAMEGEN=1
set VICTORY_BVH_BUILDER=1
set VICTORY_STREAMLINE_DIR=%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64
cd /d %USERPROFILE%\gta\ext
echo Starting GTA VI: best-of build (DLSS + frame generation + ray tracing).
"C:\Program Files\Git\bin\bash.exe" $HOME/gta/harness/play_vg6.sh >> %USERPROFILE%\gta\ext\run_play_best.log 2>&1
echo Game exited (log: %USERPROFILE%\gta\ext\run_play_best.log)
pause
