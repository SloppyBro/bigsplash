' RUN_GTA6: the build menu (harness\run_menu.ps1) with no console window. Double-click this file.
Set sh = CreateObject("WScript.Shell")
dir = CreateObject("Scripting.FileSystemObject").GetParentFolderName(WScript.ScriptFullName)
sh.Run "powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File """ & dir & "\harness\run_menu.ps1""", 0, False
