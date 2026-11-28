@echo off
rem Play GTA VI with victory-gta6, the cgbase build (CGBJ codec-d/cool_fox + our keepers, built locally; the old
rem fxceless build is local/play-fx). Double-click to start; close the game window to stop. Network stays blocked
rem (firewall rule on this exe path).
rem Controllers: an Xbox pad (USB, Bluetooth or wireless adapter) works directly through XInput: sticks, triggers
rem   (LT aim / RT fire), all buttons, rumble.
rem   DualSense / DualShock 4: DS4Windows is started below and shows the pad as an Xbox pad (rumble works there).
rem   Without DS4Windows (builds with local/scenes 4beccb8+): the pad is read directly over USB or Bluetooth
rem   (buttons, sticks, triggers; no rumble/lights/gyro), only while no Xbox/XInput pad is connected.
rem   Cross = A, Circle = B, Square = X, Triangle = Y, Options = Menu, Create/Share = View.
rem   To try that, close DS4Windows and comment out the "tasklist ... DS4Windows" line below.
rem Keyboard (game window focused): W/A/S/D move, I/J/K/L camera, Enter = A, Backspace = B, Esc = menu, Tab = view,
rem arrow keys = D-pad.
rem Saves: %USERPROFILE%\gta\ext\victory_vg6\data (copied from your earlier VIctory play, so Continue works).
rem Switches: play_vg6.sh sets CGBJ's launcher set (harness/ref/cgbase_env.txt, no ambient fill) and the Series S profile.
rem Update 27 Nov (cgbase 09082fe5): the remap fixes, the restored wave64 passes, working scripted keys and the
rem window caption. This update has a new shader cache key; the test runs already refilled the shared cache
rem (ext/cgbj_cache), but the first start may still be slow once. The previous build is local/play-cg1.
setlocal
tasklist /FI "IMAGENAME eq DS4Windows.exe" | find /I "DS4Windows.exe" >nul || start "" "C:\Program Files\DS4Windows\DS4Windows.exe"
set VICTORY_CONFIG=%USERPROFILE%\gta\ext\victory_vg6.toml
set VICTORY_KEYS=
set VICTORY_CAPTURE=
set VICTORY_RELAY=2
set GAMELOCK_PRIO=0
cd /d %USERPROFILE%\gta\ext
echo Starting GTA VI (victory-gta6). The first start after an update compiles shaders and is slow for a minute or two.
rem play_vg6.sh first puts back the play build (test runs swap the exe), then starts the game.
"C:\Program Files\Git\bin\bash.exe" $HOME/gta/harness/play_vg6.sh >> %USERPROFILE%\gta\ext\run_play_vg6.log 2>&1
echo Game exited (log: %USERPROFILE%\gta\ext\run_play_vg6.log)
pause
