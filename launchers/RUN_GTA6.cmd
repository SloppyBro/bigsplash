@echo off
rem Menu: pick a build (mine, Foxhound, VIctory-NVIDIA, DexNom, Kelvaroq, Whiplash) and settings, then play.
rem Runs from the firewalled exe path (offline). Details: docs\tooling.md, harness\run_menu.ps1.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0harness\run_menu.ps1"
pause
