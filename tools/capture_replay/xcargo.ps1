# Runs cargo with the MSVC linker and Windows SDK libraries on PATH/LIB.
# Needed when rustc cannot auto-detect Visual Studio (e.g. inside a sandbox
# where the VS setup COM API is unavailable). Usage: .\xcargo.ps1 test --release
$pf86 = ${env:ProgramFiles(x86)}
$vsRoot = if ($env:LAYER_VS_ROOT) { $env:LAYER_VS_ROOT } else { "$pf86\Microsoft Visual Studio\2022\BuildTools" }
$msvc = Get-ChildItem "$vsRoot\VC\Tools\MSVC" | Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty FullName
$kits = "$pf86\Windows Kits\10"
$sdkVer = Get-ChildItem "$kits\Lib" | Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty Name
$env:LIB = "$msvc\lib\x64;$kits\Lib\$sdkVer\ucrt\x64;$kits\Lib\$sdkVer\um\x64"
$env:INCLUDE = "$msvc\include;$kits\Include\$sdkVer\ucrt;$kits\Include\$sdkVer\um;$kits\Include\$sdkVer\shared"
$env:PATH = "$msvc\bin\Hostx64\x64;$kits\bin\$sdkVer\x64;$env:PATH"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = "$msvc\bin\Hostx64\x64\link.exe"
if (-not $env:LAYER_DXC) {
    $sdkDxc = "$kits\bin\$sdkVer\x64\dxc.exe"
    if (Test-Path $sdkDxc) { $env:LAYER_DXC = $sdkDxc }
}
& cargo @args
exit $LASTEXITCODE
