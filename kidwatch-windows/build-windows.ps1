# Builds the Windows program, on Windows, and packs it as KidWatch-windows.zip next to this script:
# KidWatch.exe and, beside it, the DLLs of Agora's call library that it needs.
#
# Needs: Rust with the MSVC toolchain (rustup toolchain install stable-x86_64-pc-windows-msvc), the
# Visual Studio C++ build tools, and Agora's Video SDK for Windows 4.x unpacked somewhere (it is not in
# this repository). Give its `sdk` folder (the one holding `x86_64` and `high_level_api`):
#   .\build-windows.ps1 -AgoraSdk C:\somewhere\Agora_Native_SDK_for_Windows_FULL\sdk
# or set AGORA_SDK_DIR to it.
param([string]$AgoraSdk = $env:AGORA_SDK_DIR)
$ErrorActionPreference = 'Stop'

if (-not $AgoraSdk -or -not (Test-Path (Join-Path $AgoraSdk 'x86_64\agora_rtc_sdk.dll'))) {
    throw "Give the 'sdk' folder of Agora's Video SDK for Windows with -AgoraSdk, or in AGORA_SDK_DIR."
}
$env:AGORA_SDK_DIR = (Resolve-Path $AgoraSdk).Path
$here = $PSScriptRoot
$root = Split-Path $here -Parent

Push-Location $root
try {
    # cargo writes its progress to the error stream: not a failure, only its exit code tells.
    $ErrorActionPreference = 'Continue'
    rustup run stable-x86_64-pc-windows-msvc cargo build --release -p kidwatch-windows --features tauri/custom-protocol
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
} finally {
    Pop-Location
}

# Of the library's DLLs, only what a call uses: the engine and what it loads at start, and the H.264 encoder.
$dlls = 'agora_rtc_sdk.dll', 'libaosl.dll', 'libagora-ffmpeg.dll', 'libagora-fdkaac.dll', 'libagora-soundtouch.dll',
        'video_dec.dll', 'video_enc.dll', 'libagora_video_encoder_extension.dll'

$out = Join-Path $here 'dist\KidWatch'
if (Test-Path (Join-Path $here 'dist')) { Remove-Item -Recurse -Force (Join-Path $here 'dist') }
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item (Join-Path $root 'target\release\KidWatch.exe') $out
foreach ($d in $dlls) { Copy-Item (Join-Path $env:AGORA_SDK_DIR "x86_64\$d") $out }

$zip = Join-Path $here 'KidWatch-windows.zip'
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $out -DestinationPath $zip
Get-ChildItem $out | Select-Object Name, Length
Get-Item $zip | Select-Object Name, Length
