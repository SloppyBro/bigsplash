# Keep the PC awake while the effort runs (non-persistent: no power-plan or registry change).
# SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) holds off idle SLEEP for as long as this process lives;
# the display may still turn off. Kill the process (or close it) and Windows' normal sleep timer applies again.
# Started by the lead (stallwatch.sh restarts it if it is gone). Writes its pid to harness/.slots/KEEPAWAKE.
Add-Type -Namespace Win32 -Name Power -MemberDefinition @"
[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint esFlags);
"@
$ES_CONTINUOUS = [uint32]"0x80000000"; $ES_SYSTEM_REQUIRED = [uint32]"0x00000001"
Set-Content -Path "%USERPROFILE%\gta\harness\.slots\KEEPAWAKE" -Value $PID -Encoding ascii
while ($true) {
  [void][Win32.Power]::SetThreadExecutionState($ES_CONTINUOUS -bor $ES_SYSTEM_REQUIRED)
  Start-Sleep -Seconds 60
}
