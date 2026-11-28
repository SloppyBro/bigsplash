# Per-run resource timeline, 1 line per ~1 s, until the stop file exists (started/stopped by res_sampler.sh).
#   powershell -NoProfile -File res_sampler.ps1 <out.csv> <stopfile> <slotsdir>
# Columns: t (local ISO time), proc_cpu (% of the whole machine), proc_cpu_core (% of one core, i.e. sum over threads;
# >100 = more than one core busy), proc_thread_max (busiest thread, % of one core), ws_mb, private_mb, sys_cpu,
# core_max (busiest logical CPU %), avail_mb, commit_mb, disk_rd_mbs, disk_wr_mbs, faults_s, gpu_ded_mb, gpu_shr_mb
# (\GPU Process Memory of victory.exe), builds (light builds active: number of .slots/LIGHTBUILD_* files).
param([string]$Out, [string]$Stop, [string]$Slots)
$ErrorActionPreference = 'SilentlyContinue'
$ncpu = [Environment]::ProcessorCount
"t,proc_cpu,proc_cpu_core,proc_thread_max,ws_mb,private_mb,sys_cpu,core_max,avail_mb,commit_mb,disk_rd_mbs,disk_wr_mbs,faults_s,gpu_ded_mb,gpu_shr_mb,builds" | Out-File -Encoding ascii $Out
$base = @('\Processor(*)\% Processor Time', '\Memory\Available MBytes', '\Memory\Committed Bytes', '\Memory\Page Faults/sec',
          '\PhysicalDisk(_Total)\Disk Read Bytes/sec', '\PhysicalDisk(_Total)\Disk Write Bytes/sec',
          '\Process(victory)\% Processor Time', '\Process(victory)\Working Set', '\Process(victory)\Private Bytes')
$prevThreads = @{}; $prevT = $null
while (-not (Test-Path $Stop)) {
    $p = Get-Process victory -ErrorAction SilentlyContinue | Select-Object -First 1
    $paths = $base
    if ($p) { $paths = $base + @("\GPU Process Memory(pid_$($p.Id)_*)\Dedicated Usage", "\GPU Process Memory(pid_$($p.Id)_*)\Shared Usage") }
    $s = Get-Counter -Counter $paths -SampleInterval 1 -MaxSamples 1
    $now = Get-Date
    $v = @{}; $cores = @(); $ded = 0; $shr = 0
    foreach ($c in $s.CounterSamples) {
        $path = $c.Path
        if ($path -like '*\processor(_total)\*') { $v.sys = $c.CookedValue }
        elseif ($path -like '*\processor(*)\*') { $cores += $c.CookedValue }
        elseif ($path -like '*available mbytes') { $v.avail = $c.CookedValue }
        elseif ($path -like '*committed bytes') { $v.commit = $c.CookedValue / 1MB }
        elseif ($path -like '*page faults/sec') { $v.faults = $c.CookedValue }
        elseif ($path -like '*disk read bytes/sec') { $v.rd = $c.CookedValue / 1MB }
        elseif ($path -like '*disk write bytes/sec') { $v.wr = $c.CookedValue / 1MB }
        elseif ($path -like '*\process(victory)\% processor time') { $v.pcpu = $c.CookedValue }
        elseif ($path -like '*\process(victory)\working set') { $v.ws = $c.CookedValue / 1MB }
        elseif ($path -like '*\process(victory)\private bytes') { $v.priv = $c.CookedValue / 1MB }
        elseif ($path -like '*dedicated usage') { $ded += $c.CookedValue / 1MB }
        elseif ($path -like '*shared usage') { $shr += $c.CookedValue / 1MB }
    }
    # busiest thread: CPU time deltas of the process's threads (cheap: one Threads enumeration)
    $tmax = ''
    if ($p) {
        $cur = @{}
        foreach ($th in $p.Threads) { try { $cur[$th.Id] = $th.TotalProcessorTime.TotalMilliseconds } catch {} }
        if ($prevT) {
            $dt = ($now - $prevT).TotalMilliseconds; $m = 0
            foreach ($k in $cur.Keys) { if ($prevThreads.ContainsKey($k)) { $d = $cur[$k] - $prevThreads[$k]; if ($d -gt $m) { $m = $d } } }
            if ($dt -gt 0) { $tmax = [math]::Round(100 * $m / $dt, 1) }
        }
        $prevThreads = $cur; $prevT = $now
    }
    $builds = @(Get-ChildItem -Path $Slots -Filter 'LIGHTBUILD_*' -ErrorAction SilentlyContinue).Count
    $cm = if ($cores.Count) { ($cores | Measure-Object -Maximum).Maximum } else { '' }
    $pc = if ($v.ContainsKey('pcpu')) { [math]::Round($v.pcpu / $ncpu, 1) } else { '' }
    $pcc = if ($v.ContainsKey('pcpu')) { [math]::Round($v.pcpu, 1) } else { '' }
    $line = '{0},{1},{2},{3},{4},{5},{6},{7},{8},{9},{10},{11},{12},{13},{14},{15}' -f $now.ToString('s'), $pc, $pcc, $tmax,
        [math]::Round([double]$v.ws), [math]::Round([double]$v.priv), [math]::Round([double]$v.sys, 1), [math]::Round([double]$cm, 1),
        [math]::Round([double]$v.avail), [math]::Round([double]$v.commit), [math]::Round([double]$v.rd, 1), [math]::Round([double]$v.wr, 1),
        [math]::Round([double]$v.faults), [math]::Round($ded), [math]::Round($shr), $builds
    $line | Out-File -Encoding ascii -Append $Out
}
