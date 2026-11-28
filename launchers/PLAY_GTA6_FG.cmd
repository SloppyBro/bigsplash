@echo off
rem Play GTA VI with DLSS upscaling AND DLSS frame generation (2x on an RTX 40 card). Updated 27 Nov 2026, 23:59.
rem Build: local/play = 55dd349e (cgbase 09082fe5 + local/dlss: startup crash fixed, present queue). Smoke-tested
rem with exactly these settings: starts, reaches gameplay, 2.00 frames shown per rendered frame.
rem HONEST NOTE: frame generation currently costs ~30 ms per rendered frame here, so the game renders ~15 fps and
rem shows ~30 fps, with the input lag of 15. PLAY_GTA6_DLSS.cmd (upscaling only, ~25 fps) is usually the better choice.
rem Ctrl+Alt+G while playing cycles frame generation off / on.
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
set VICTORY_STREAMLINE_DIR=%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64
cd /d %USERPROFILE%\gta\ext
echo Starting GTA VI with DLSS upscaling and frame generation.
"C:\Program Files\Git\bin\bash.exe" $HOME/gta/harness/play_vg6.sh >> %USERPROFILE%\gta\ext\run_play_fg.log 2>&1
echo Game exited (log: %USERPROFILE%\gta\ext\run_play_fg.log)
pause
