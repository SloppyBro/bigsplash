@echo off
rem Play GTA VI with DLSS upscaling (quality), no frame generation. Added 27 Nov 2026, 23:59.
rem Build: local/play = 55dd349e (cgbase 09082fe5 + local/dlss). Smoke-tested: ~39.8 ms per frame (~25 fps) vs
rem ~44.8 with the game's own FSR 4 upscaler; picture checked no worse.
rem Saves: %USERPROFILE%\gta\ext\victory_vg6\data (backup from 27 Nov in ext\victory_vg6\saves_backup_20261127).
setlocal
tasklist /FI "IMAGENAME eq DS4Windows.exe" | find /I "DS4Windows.exe" >nul || start "" "C:\Program Files\DS4Windows\DS4Windows.exe"
set VICTORY_CONFIG=%USERPROFILE%\gta\ext\victory_vg6.toml
set VICTORY_KEYS=
set VICTORY_CAPTURE=
set VICTORY_RELAY=2
set GAMELOCK_PRIO=0
set VICTORY_DLSS=quality
set VICTORY_FRAMEGEN=
set VICTORY_STREAMLINE_DIR=%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64
cd /d %USERPROFILE%\gta\ext
echo Starting GTA VI with DLSS upscaling.
"C:\Program Files\Git\bin\bash.exe" $HOME/gta/harness/play_vg6.sh >> %USERPROFILE%\gta\ext\run_play_dlss.log 2>&1
echo Game exited (log: %USERPROFILE%\gta\ext\run_play_dlss.log)
pause
