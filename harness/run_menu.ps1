# RUN_GTA6 launcher (lead 12-01): a small window to pick a build and settings, then play.
# Options a build has no switch for are greyed out. Every build except mandy runs from the firewalled exe path
# (ext\VIctory\target\release), so it stays offline. Upstream builds: harness\up_build.sh.
# Started by RUN_GTA6.vbs with no console window; messages go to small windows, the game's output to its log.
param([string]$Snapshot)   # test hook: save the menu as a picture to this path and exit (no game)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
# Sharp text on a scaled (4K) screen: the process tells Windows it draws at the real DPI, and the forms scale
# their 96-DPI layout up (AutoScaleMode Dpi) instead of Windows stretching a bitmap.
Add-Type -Namespace Win -Name Dpi -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(System.IntPtr value);'
[void][Win.Dpi]::SetProcessDpiAwarenessContext([IntPtr]-4)   # per-monitor v2
[Windows.Forms.Application]::EnableVisualStyles()
$UiFont = New-Object Drawing.Font('Segoe UI', 9)

# A small window for progress and errors (the menu runs without a console).
$script:status = $null
function Show-Status($text) {
  if (-not $script:status) {
    $s = New-Object Windows.Forms.Form; $s.SuspendLayout(); $s.Text = 'GTA VI'; $s.Font = $UiFont
    $s.Width = 420; $s.Height = 110; $s.FormBorderStyle = 'FixedDialog'; $s.MaximizeBox = $false; $s.MinimizeBox = $false
    $s.StartPosition = 'CenterScreen'; $s.TopMost = $true
    $l = New-Object Windows.Forms.Label; $l.Left = 14; $l.Top = 14; $l.Width = 380; $l.Height = 50; $s.Controls.Add($l)
    $s.AutoScaleDimensions = New-Object Drawing.SizeF(96, 96); $s.AutoScaleMode = 'Dpi'; $s.ResumeLayout($false)
    $s.Tag = $l; $s.Show(); $script:status = $s
  }
  $script:status.Tag.Text = $text; [Windows.Forms.Application]::DoEvents()
}
function Close-Status { if ($script:status) { $script:status.Close(); $script:status = $null } }
function Show-Error($text) { Close-Status; [void][Windows.Forms.MessageBox]::Show($text, 'GTA VI', 'OK', 'Warning') }

$G     = '%USERPROFILE%\gta'
$H     = "$G\harness"
$R     = "$G\ext\VIctory\target\release"
$Game  = "$G\ext\victory_game\game_scarlett_master.exe"
$Bash  = 'C:\Program Files\Git\bin\bash.exe'
$SL    = "$G\ext\sdk\streamline-v2.14.16\bin\x64"
$Save  = "$G\ext\victory_vg6\data"            # the user's save; shared by the VIctory-family builds
$Mandy = "$G\ext\ProjectLeonida_mandy"
$FullScript = "$G\ext\up\foxhound\scripts\fullscreen.ps1"   # borderless full screen for any victory window

# Capability table (checked in each build's source, 1 Dec 2026).
#   Res: output sizes; Panel: on-screen stats panel; NativeFull: the build's own full-screen switch;
#   Save: can use the shared save folder (same data layout as ours).
$Builds = [ordered]@{
  'My build (play-rt12)'                             = @{ Key='mine';     Res=@('1920x1080','2560x1440','3840x2160'); Rt=$true;  Dlss=$true;  Fg=$true;  Panel=$true;  NativeFull=$false; Save=$true;  Note='RT off: no ray-traced light (too bright, not console-like)' }
  'VIctory-NVIDIA (latest; F1 = in-game settings)'   = @{ Key='trustno1'; Res=@('1920x1080','2560x1440','3840x2160'); Rt=$true;  Dlss=$true;  Fg=$true;  Panel=$true;  NativeFull=$true;  Save=$true;  Fps=$true; Note='RT runs on the card''s RT cores. Choices saved in its F1 menu override these.' }
  'Foxhound (latest; its recommended: X, 4K, DLSS Performance)' = @{ Key='foxhound'; Res=@('1920x1080','2560x1440','3840x2160'); Rt=$true;  Dlss=$true;  Fg=$true;  Panel=$true;  NativeFull=$true; Save=$true;  Note='its RT: ~3 fps, broken picture (off is its default)' }
  'DexNom (latest; marked outdated)'                 = @{ Key='dexnom';   Res=@('1920x1080');                         Rt=$true;  Dlss=$false; Fg=$false; Panel=$false; NativeFull=$false; Save=$true;  Note='FSR only' }
  'Kelvaroq (latest; own runtime)'                   = @{ Key='kelvaroq'; Res=@('1920x1080');                         Rt=$false; Dlss=$false; Fg=$false; Panel=$false; NativeFull=$false; Save=$false; Note='own runtime: only the console choice applies' }
  'mandy (ProjectLeonida, D3D12 runtime)'            = @{ Key='mandy';    Res=@('1920x1080','2560x1440','3840x2160'); Rt=$true;  Dlss=$true;  Fg=$true;  Panel=$false; NativeFull=$true;  Save=$false; Note='its own start script; see Setup' }
  'Whiplash-NVIDIA (local copy: 3 source files missing)' = @{ Key='whiplash'; Res=@('1920x1080','2560x1440');         Rt=$true;  Dlss=$true;  Fg=$true;  Panel=$true;  NativeFull=$false; Save=$true;  Note='does not build: needs the original download' }
}

# ---------- window ----------
$f = New-Object Windows.Forms.Form
$f.SuspendLayout()   # the 96-DPI layout below is scaled to the screen at ResumeLayout
$f.Font = $UiFont; $f.StartPosition = 'CenterScreen'
$f.Text = 'GTA VI - run a build'; $f.Width = 480; $f.Height = 432; $f.FormBorderStyle = 'FixedDialog'; $f.MaximizeBox = $false
function Add-Label($text, $y) { $l = New-Object Windows.Forms.Label; $l.Text = $text; $l.Left = 12; $l.Top = $y + 3; $l.Width = 110; $f.Controls.Add($l) }
function Add-Combo($items, $y) { $c = New-Object Windows.Forms.ComboBox; $c.DropDownStyle = 'DropDownList'; $c.Left = 125; $c.Top = $y; $c.Width = 330; $c.Items.AddRange([object[]]$items); $c.SelectedIndex = 0; $f.Controls.Add($c); $c }
function Add-Check($text, $y, $on) { $c = New-Object Windows.Forms.CheckBox; $c.Text = $text; $c.Left = 125; $c.Top = $y; $c.Width = 330; $c.Checked = $on; $f.Controls.Add($c); $c }

Add-Label 'Build' 12;    $cbBuild   = Add-Combo ([string[]]$Builds.Keys) 12
Add-Label 'Console' 44;  $cbConsole = Add-Combo @('Series X (sharper)', 'Series S (faster)') 44
Add-Label 'Output' 76;   $cbRes     = Add-Combo @('1920x1080') 76
Add-Label 'DLSS' 108;    $cbDlss    = Add-Combo @('Quality', 'Balanced', 'Performance') 108
Add-Label 'Frame rate' 140; $cbFps   = Add-Combo @('30 (the console''s rate)', 'Uncapped') 140
$chRt    = Add-Check 'Ray tracing' 172 $true
$chFg    = Add-Check 'Frame generation (window must stay in front)' 196 $false
$chPanel = Add-Check 'Show FPS / stats panel' 220 $false
$chFull  = Add-Check 'Full screen (borderless)' 244 $true
$chSave  = Add-Check 'Use my save (shared by all builds that can)' 268 $true
$lbNote = New-Object Windows.Forms.Label; $lbNote.Left = 12; $lbNote.Top = 296; $lbNote.Width = 450; $lbNote.Height = 48; $lbNote.ForeColor = 'DimGray'; $f.Controls.Add($lbNote)
$btSetup = New-Object Windows.Forms.Button; $btSetup.Text = 'Setup...'; $btSetup.Left = 245; $btSetup.Top = 350; $btSetup.Width = 100; $f.Controls.Add($btSetup)
$btPlay  = New-Object Windows.Forms.Button; $btPlay.Text = 'Play'; $btPlay.Left = 355; $btPlay.Top = 350; $btPlay.Width = 100; $f.Controls.Add($btPlay); $f.AcceptButton = $btPlay

$btSetup.Add_Click({
  $msg = "mandy one-time setup:`n`n" +
         "1) d3d12\Get-NVIDIA-DLSS.cmd: NVIDIA's DLSS/frame-generation files (~70 MB) into d3d12\nvidia-sdk.`n" +
         "2) Full asset export + shader translation (Build.bat): ~400 GB of work space (export alone ~370 GB); needs Python 3.12+, .NET 8 SDK, Vulkan SDK, LLVM 21+ (AMDGPU llvm-mc), VS 2022 + Windows SDK 10.0.26100. Only for mandy's recompiled runtime; Play (D3D12 runtime) does not need it.`n`n" +
         "Yes = step 1 only.  No = steps 1 and 2.  Cancel = nothing."
  $r = [Windows.Forms.MessageBox]::Show($msg, 'mandy setup', 'YesNoCancel', 'Question')
  if ($r -eq 'Cancel') { return }
  Start-Process -FilePath "$Mandy\d3d12\Get-NVIDIA-DLSS.cmd" -WorkingDirectory "$Mandy\d3d12" -Wait
  if ($r -eq 'No') { Start-Process -FilePath "$Mandy\Build.bat" -WorkingDirectory $Mandy }
})

function Get-Src($key) { switch ($key) { 'whiplash' { "$G\ext\whiplash_src\Whiplash-NVIDIA" } 'mine' { '' } 'mandy' { $Mandy } default { "$G\ext\up\$key" } } }
function Get-Exe($key) { switch ($key) { 'kelvaroq' { 'kelvaroq.exe' } 'whiplash' { 'whiplash-nvidia.exe' } default { 'victory.exe' } } }

function Update-Form {
  $b = $Builds[$cbBuild.SelectedItem]
  $isX = $cbConsole.SelectedIndex -eq 0
  $res = @($b.Res | Where-Object { $isX -or $_ -eq '1920x1080' -or $b.Key -in @('mine', 'mandy') })
  $cbRes.Items.Clear(); $cbRes.Items.AddRange([object[]]$res)
  $cbRes.SelectedIndex = [Math]::Min($(if ($isX) { 1 } else { 0 }), $res.Count - 1)
  $cbRes.Enabled = $res.Count -gt 1
  $chRt.Enabled = $b.Rt; $chRt.Checked = $b.Rt -and $b.Key -ne 'foxhound'
  $cbDlss.Enabled = $b.Dlss
  $cbFps.Enabled = [bool]$b.Fps; if (-not $b.Fps) { $cbFps.SelectedIndex = 0 }
  $chFg.Enabled = $b.Fg; if (-not $b.Fg) { $chFg.Checked = $false }
  $chPanel.Enabled = $b.Panel; if (-not $b.Panel) { $chPanel.Checked = $false }
  $chSave.Enabled = $b.Save; $chSave.Checked = $b.Save
  $btSetup.Enabled = $b.Key -eq 'mandy'
  $src = Get-Src $b.Key
  $lines = @()
  if ($b.Note) { $lines += $b.Note }
  if ($b.Key -notin @('mine', 'mandy') -and -not (Test-Path "$src\target\release\$(Get-Exe $b.Key)")) { $lines += 'Not built yet: Play builds it first (several minutes).' }
  $lines += 'CPU/GPU load: NVIDIA overlay (Alt+R) or Game Bar (Win+G). Greyed out = no switch in this build.'
  $lbNote.Text = $lines -join "`n"
}
$cbBuild.Add_SelectedIndexChanged({ Update-Form }); $cbConsole.Add_SelectedIndexChanged({ Update-Form })
$btPlay.Add_Click({ $f.DialogResult = 'OK'; $f.Close() })
Update-Form
$f.AutoScaleDimensions = New-Object Drawing.SizeF(96, 96); $f.AutoScaleMode = 'Dpi'
$f.ResumeLayout($false)
if ($Snapshot) {
  $f.Add_Shown({ $f.Refresh(); $bmp = New-Object Drawing.Bitmap $f.Width, $f.Height; $f.DrawToBitmap($bmp, (New-Object Drawing.Rectangle 0, 0, $f.Width, $f.Height)); $bmp.Save($Snapshot); $f.Close() })
  [void]$f.ShowDialog(); exit 0
}
if ($f.ShowDialog() -ne 'OK') { exit 0 }

# ---------- choices ----------
$b       = $Builds[$cbBuild.SelectedItem]
$console = $(if ($cbConsole.SelectedIndex -eq 0) { 'series-x' } else { 'series-s' })
$output  = [string]$cbRes.SelectedItem
$rt      = $chRt.Enabled -and $chRt.Checked
$fg      = $chFg.Enabled -and $chFg.Checked
$panel   = $chPanel.Enabled -and $chPanel.Checked
$full    = $chFull.Checked
$share   = $chSave.Enabled -and $chSave.Checked
$dlss    = @('quality', 'balanced', 'performance')[$cbDlss.SelectedIndex]
$fps     = $(if ($cbFps.SelectedIndex -eq 0) { 30 } else { 1000 })   # builds without the choice run at the title's 30
Show-Status "Starting $($cbBuild.SelectedItem) ..."
$summary = "Starting $($cbBuild.SelectedItem): $console, $output, RT $rt, DLSS $(if ($b.Dlss) { $dlss } else { 'n/a' }), fps cap $fps, FG $fg, panel $panel, full screen $full, shared save $share"

# Clean slate: only path settings survive from the environment.
Get-ChildItem Env:VICTORY_* -ErrorAction SilentlyContinue | Where-Object { $_.Name -notin 'VICTORY_STREAMLINE_DIR' } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
$env:VICTORY_STREAMLINE_DIR = $SL
$env:VICTORY_TITLE = "GTA VI | $($cbBuild.SelectedItem)"
$env:GAMELOCK_PRIO = '0'
if ($share) { $env:VICTORY_DATA_DIR = $Save }
if ($panel) { $env:VICTORY_PANEL = '1' }

function Start-FullScreen { if ($full -and (Test-Path $FullScript)) { Start-Process powershell -WindowStyle Hidden -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File',$FullScript) } }

# ---------- my build ----------
if ($b.Key -eq 'mine') {
  $env:VICTORY_CONFIG = "$G\ext\victory_vg6.toml"
  $env:VICTORY_KEYS = ''; $env:VICTORY_CAPTURE = ''
  $env:VICTORY_DLSS = $dlss
  $env:VICTORY_FRAMEGEN = $(if ($fg) { '1' } else { '0' })
  $env:VICTORY_BVH_BUILDER = $(if ($rt) { '1' } else { '0' }); if (-not $rt) { $env:VICTORY_BVH_MISS = '1' }
  $env:PLAY_REF = 'local/play-rt12'   # both consoles since 12-01 (rt12 contains rt11x + console frame pacing)
  $env:VG6_PLAY_CONSOLE = $console
  if ($output -ne '1920x1080' -or $console -eq 'series-x') { $env:VICTORY_OUTPUT = $output }
  Start-FullScreen
  Close-Status; & $Bash "$H/play_vg6.sh"
  if ($LASTEXITCODE) { Show-Error "My build ended with code $LASTEXITCODE." }
  exit $LASTEXITCODE
}

# ---------- mandy (its own script and exe) ----------
if ($b.Key -eq 'mandy') {
  if (-not (Test-Path "$H\.slots\mandy_firewalled")) {
    [Windows.Forms.MessageBox]::Show("mandy runs its own exe outside our firewalled path.`nIt needs an outbound firewall block rule for $Mandy\d3d12\target\diag\leonida.exe first (a system change: ask the assistant to add it, with your OK).", 'mandy') | Out-Null
    exit 3
  }
  $a = @('-ExecutionPolicy','Bypass','-File',"$Mandy\scripts\play-d3d12.ps1",'-Game',(Split-Path $Game),'-Data',"$G\ext\up\mandy.data")
  if ($console -eq 'series-s') { $a += '-SeriesS' } else { $a += '-SeriesX' }
  $a += @('-Resolution', $output.Split('x')[1], '-Dlss', $dlss)
  if ($rt) { $a += '-RayTracing' }
  if ($fg) { $a += @('-FrameGen', '2') } else { $a += '-NoFrameGen' }
  if ($full) { $a += '-Fullscreen' }
  Close-Status; & powershell -WindowStyle Hidden @a
  if ($LASTEXITCODE) { Show-Error "mandy ended with code $LASTEXITCODE." }
  exit $LASTEXITCODE
}

# ---------- upstream builds: build if needed, run from the firewalled path ----------
$src = Get-Src $b.Key
$built = "$src\target\release\$(Get-Exe $b.Key)"
if (-not (Test-Path $built)) {
  Show-Status "Building $($cbBuild.SelectedItem) first (several minutes) ..."
  & $Bash "$H/up_build.sh" $b.Key
  if (-not (Test-Path $built)) { Show-Error "Build failed: see $G\ext\up\$($b.Key).build.log"; exit 2 }
}
$pre = @()   # preparation commands (same exe and switches)
$exeToRun = "$R/victory.exe"

switch ($b.Key) {
  'foxhound' {
    # Foxhound's full switch set as its own launcher applies it (launcher\Launcher.cs "Base", 1 Dec): the
    # start script alone misses the first half (relay, card copies, WC_NO_BACK...), which cost ~25 ms/f of copy-back.
    $fox = @{
      VICTORY_THIN='1'; VICTORY_JOIN_PARTS='8'; VICTORY_RELAY='2'; VICTORY_RELAY_COPY='1'; VICTORY_WIDE_BACK='1'
      VICTORY_CARD_REHASH_RUNS='1'; VICTORY_JOIN_COPIES='1'; VICTORY_CARD_STEPS='2'; VICTORY_CARD_AWAKE='1'
      VICTORY_CARD_BUFFERS_MIN_KB='64'; VICTORY_INDIRECT_WINDOW='1'; VICTORY_INDIRECT_BATCH='2'; VICTORY_UPLOAD_AHEAD='1'
      VICTORY_SHOW_AFTER='1'; VICTORY_MAP_THREADS='1'; VICTORY_WC_NO_BACK='1'; VICTORY_WC_NO_BACK_MIN_KB='1024'
      VICTORY_SOFT_VIEWS='copies'; VICTORY_TEXTURE_POOL='1'; VICTORY_RIPE_BLOCKS='0'; VICTORY_TEXTURE_NO_WAIT='1'
      VICTORY_TEXTURE_CATCHUP='0'; VICTORY_TEXTURE_STAGE_MS='16'; VICTORY_LEVELS_ON_DEMAND='0'; VICTORY_PRELUDE_UPLOADS='1'
      VICTORY_SHOW_NEW_LATER='1'; VICTORY_POOL_SMALL='0'; VICTORY_TABLED_REREAD='1'; VICTORY_QUEUE_HOST_TEXTURES='0'
      VICTORY_TEXSPK_PASS_MS='8'; VICTORY_PASSES_HOT='1'; VICTORY_SUBMIT_SPLIT='1'; VICTORY_ASK_FIRST='1'; VICTORY_OFF_LINE='1'
      VICTORY_FAULT_UNLOCKED='1'; VICTORY_STORE_BESIDE='1'; VICTORY_GUARD_HOT='50'
      VICTORY_HEAP_SYNC_FIRST='1'; VICTORY_SYNC_IN_PLACE='1'; VICTORY_SPANS_QUICK='1'; VICTORY_SYNC_FINE='1'; VICTORY_HEAP_SYNC_AT_SUBMIT='1'
      VICTORY_HELPER_PRIORITY='1'; VICTORY_AMBIENT='0.8'; VICTORY_AMBIENT_AIR='1.5'; VICTORY_AMBIENT_SPECULAR='1'
      VICTORY_EARLY_DEPTH='1'; VICTORY_LEAVE_OUT='02384a60fda6f2d0,731a39171b568298'; VICTORY_PIPELINE_BOOK='1'
    }
    foreach ($k in $fox.Keys) { Set-Item "Env:$k" $fox[$k] }
    if ($console -eq 'series-x' -and $output -eq '2560x1440') { $env:VICTORY_NATIVE_1440P = '1' }
    $env:VICTORY_DLSS = '1'; $env:VICTORY_DLSS_MODE = $dlss        # Foxhound: on/off + mode as two switches
    if ($fg) { $env:VICTORY_FRAMEGEN = '1' }
    if ($rt) { $env:VICTORY_BVH_BUILDER = '1' }
    $env:VICTORY_DISPLAY = $(if ($full) { 'fullscreen' } else { 'windowed' })   # its own display mode, as its launcher sets it
    $pre = @("VICTORY_HOST_WAVE=32 '$R/victory.exe' shaders '$(Split-Path $Game)'", "VICTORY_HOST_WAVE=32 '$R/victory.exe' warm")
    $runArgs = "run '$Game' --execute --console $console"
  }
  'trustno1' {
    # VIctory-NVIDIA's `play` applies its own defaults; settings as its flags.
    $res = switch ($output) { '2560x1440' { '1440' } '3840x2160' { '4k' } default { '1080to1440' } }
    # --fps: its default is 1000 (no cap); 30 is the console's rate and also gives the title that frame time.
    $runArgs = "play '$Game' --res $res --dlss $dlss --fps $fps"
    if ($console -eq 'series-s') { $runArgs += ' --series-s' }
    if ($fg) { $runArgs += ' --framegen 2' }
    # `play` clears every VICTORY_* variable first, so paths and choices go through --set.
    # RT: the builder switch alone; `play` moves it onto the card's RT cores where the card has DXR 1.1
    # (VICTORY_HW_RT) and sets the rays' miss handling itself (12-01 build; BVH_MISS=0 is no longer needed).
    if ($rt) { $runArgs += ' --set VICTORY_BVH_BUILDER=1' } else { $runArgs += ' --set VICTORY_BVH_BUILDER=0' }
    $runArgs += " --set 'VICTORY_STREAMLINE_DIR=$SL'"
    if ($share) { $runArgs += " --set 'VICTORY_DATA_DIR=$Save'" }
    if ($full) { $runArgs += ' --set VICTORY_FULLSCREEN=1' }
    if ($panel) { $runArgs += ' --set VICTORY_PANEL=1' }
  }
  'dexnom' {
    # DexNom's own launcher (victory-play.exe, beside victory.exe) with the flag set its README recommends.
    Copy-Item -Force "$src\target\release\victory-play.exe" "$R\victory-play.exe"
    $exeToRun = "$R/victory-play.exe"
    $runArgs = "$(if ($rt) { '--rt' } else { '--no-rt' }) --console $console --local-gpu-memory --fsr-quality --sparse-textures --no-upload-ahead '$Game'"
  }
  'kelvaroq' { $runArgs = "play '$(Split-Path $Game)' --console $console" }
  default {
    # Whiplash: `play` applies its verified defaults.
    if ($output -eq '2560x1440') { $env:VICTORY_NATIVE_1440P = '1' }
    if ($b.Dlss) { $env:VICTORY_DLSS = $dlss }
    if ($fg) { $env:VICTORY_FRAMEGEN = '1' }
    $env:VICTORY_BVH_BUILDER = $(if ($rt) { '1' } else { '0' })
    $runArgs = "play '$Game' --console $console"
  }
}

# The exe goes to the firewalled path; victory.ref tells the harness to rebuild ours when it next needs it.
while (Test-Path "$H\.slots\EXCLUSIVE") { Show-Status 'A test run is on; waiting for it to end ...'; Start-Sleep 10 }
$sha = ''; try { $sha = (git -C $src rev-parse HEAD 2>$null) } catch { }
Copy-Item -Force $built "$R\victory.exe"
Set-Content -Path "$R\victory.ref" -Value "upstream/$($b.Key) $sha release" -Encoding ascii
Set-Location $src            # forks read victory.toml from their repo folder
$logDir = "$env:LOCALAPPDATA\victory\logs"; New-Item -ItemType Directory -Force $logDir | Out-Null
$log = Join-Path $logDir ('{0}-{1:yyyyMMdd-HHmmss}.log' -f $b.Key, (Get-Date))
foreach ($p in $pre) { Show-Status 'Preparing shaders (the first start after an update can take a while) ...'; & $Bash -c $p }
if (-not $b.NativeFull) { Start-FullScreen }
Close-Status
$logU = $log -replace '\\', '/'
& $Bash -c "echo `$`$ > '$H/.slots/PLAYING'; bash '$H/gamelock.sh' --heavy '$exeToRun' $runArgs > '$logU' 2>&1"
$code = $LASTEXITCODE
if ($code) { Show-Error "The game ended with code $code.`nLog: $log" }
exit $code
