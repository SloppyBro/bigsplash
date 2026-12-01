@echo off
rem Menu: pick a build (mine, Foxhound, VIctory-NVIDIA, DexNom, Kelvaroq, mandy, Whiplash) and settings, then play.
rem Runs from the firewalled exe path (offline). Details: docs\tooling.md, harness\run_menu.ps1.
rem Starts RUN_GTA6.vbs, which shows no console window (double-click that one to avoid even this brief one).
start "" wscript "%~dp0RUN_GTA6.vbs"
