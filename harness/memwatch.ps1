# Exit (to notify the lead) when free RAM drops below the threshold; print the top consumers.
param([int]$MinFreeGB = 4, [int]$IntervalSec = 20)
while ($true) {
    $os = Get-CimInstance Win32_OperatingSystem
    $free = $os.FreePhysicalMemory / 1MB
    if ($free -lt $MinFreeGB) {
        "LOW MEMORY at {0}: {1:N1} GB free" -f (Get-Date -Format HH:mm:ss), $free
        Get-Process | Sort-Object PrivateMemorySize64 -Descending | Select-Object -First 8 Name, Id,
            @{n='PrivGB';e={[math]::Round($_.PrivateMemorySize64/1GB,1)}},
            @{n='WS_GB';e={[math]::Round($_.WorkingSet64/1GB,1)}} | Format-Table -AutoSize | Out-String
        foreach ($p in Get-Process gta6rt -ErrorAction SilentlyContinue) {
            $c = (Get-CimInstance Win32_Process -Filter "ProcessId=$($p.Id)").CommandLine
            "{0}: {1}" -f $p.Id, $c.Substring(0, [Math]::Min(90, $c.Length))
        }
        exit 0
    }
    Start-Sleep -Seconds $IntervalSec
}
