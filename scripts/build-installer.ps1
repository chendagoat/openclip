# Builds the Windows installer from nothing but this repository:
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1
#
# Downloads are kept in target\, so later runs are quicker. They're always the same versions, so
# the same source gives the same installer.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'  # The progress bar makes downloads crawl.
Set-Location (Split-Path $PSScriptRoot)

function Step($text) { Write-Host "`n== $text" -ForegroundColor Yellow }

function Run {
    $program, $rest = $args
    & $program @rest
    if ($LASTEXITCODE -ne 0) { throw "'$args' failed with code $LASTEXITCODE" }
}

Step 'Checking what is installed'
$missing = @()
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $missing += 'Rust: https://rustup.rs' }
if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue)) { $missing += 'Node 22 or later: https://nodejs.org' }
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vcRuntime = $null
if (Test-Path $vswhere) {
    $vcRuntime = & $vswhere -latest -products * -find 'VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT' |
        Sort-Object | Select-Object -Last 1
}
if (-not $vcRuntime) {
    $missing += 'Visual Studio Build Tools with "Desktop development with C++": https://visualstudio.microsoft.com/visual-cpp-build-tools/'
}
if ($missing) { throw "Install these first, then run this again:`n  $($missing -join "`n  ")" }

Step 'Getting OBS'
Run cargo install cargo-obs-build --version 3.0.0 --locked
Run cargo obs-build build --out-dir target/release

Step 'Getting ffmpeg'
New-Item -ItemType Directory -Force target\downloads | Out-Null
$ffmpegZip = 'target\downloads\ffmpeg-7.1.1.zip'
$ffmpegHash = '04861D3339C5EBE38B56C19A15CF2C0CC97F5DE4FA8910E4D47E5E6404E4A2D4'
if (-not (Test-Path $ffmpegZip)) {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -UseBasicParsing -OutFile "$ffmpegZip.part" `
        'https://github.com/GyanD/codexffmpeg/releases/download/7.1.1/ffmpeg-7.1.1-essentials_build.zip'
    if ((Get-FileHash "$ffmpegZip.part").Hash -ne $ffmpegHash) { throw 'The ffmpeg download is not the expected file.' }
    Move-Item "$ffmpegZip.part" $ffmpegZip
}

Step 'Collecting the files that go in next to openclip.exe'
$from = 'target\release'
$to = 'target\installer'
if (Test-Path $to) { Remove-Item -Recurse $to }
New-Item -ItemType Directory -Force "$to\obs-plugins\64bit", "$to\data\obs-plugins", "$to\tools" | Out-Null

# Left out: what only OBS's scripts, WebRTC streaming and OpenGL drawing use.
Get-ChildItem "$from\*" -File -Include '*.dll', 'obs-*.exe' -Exclude 'lua51.dll', 'datachannel.dll', 'libobs-opengl.dll' |
    Copy-Item -Destination $to
Copy-Item -Recurse "$from\data\libobs" "$to\data"
# The rest of OBS's plugins are left out: they add hundreds of megabytes, and one of them contacts
# obsproject.com.
foreach ($plugin in 'win-capture', 'win-wasapi', 'obs-ffmpeg', 'obs-x264', 'obs-nvenc', 'obs-qsv11') {
    Copy-Item "$from\obs-plugins\64bit\$plugin.dll" "$to\obs-plugins\64bit"
    if (Test-Path "$from\data\obs-plugins\$plugin") {
        Copy-Item -Recurse "$from\data\obs-plugins\$plugin" "$to\data\obs-plugins"
    }
}

# Notes for debugging OBS itself.
Get-ChildItem -Recurse $to -Filter *.pdb | Remove-Item

# Away from openclip.exe, so nobody opens it by mistake and gets a command window.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead("$PWD\$ffmpegZip")
try {
    $entry = $zip.Entries | Where-Object { $_.Name -eq 'ffmpeg.exe' } | Select-Object -First 1
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, "$PWD\$to\tools\ffmpeg.exe")
} finally { $zip.Dispose() }

# Shipped as plain files, so the installer has no second installer to run.
Copy-Item "$vcRuntime\*.dll" $to
Copy-Item LICENSE "$to\LICENSE.txt"
Copy-Item src-tauri\installer\third-party.txt $to

Step 'Building openclip and its installer'
Remove-Item target\release\bundle\nsis\*-setup.exe -ErrorAction SilentlyContinue
Run npm.cmd --prefix ui ci
Run node ui/node_modules/@tauri-apps/cli/tauri.js build --config src-tauri/installer/tauri.conf.json --bundles nsis '--' --locked

$setup = Get-Item target\release\bundle\nsis\*-setup.exe
Step 'Done'
Write-Host $setup.FullName
Write-Host ('{0:N0} MB, SHA-256 {1}' -f ($setup.Length / 1MB), (Get-FileHash $setup).Hash)
