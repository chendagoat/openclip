# Installs openclip the way a person would get it, saves a clip, updates, and uninstalls, checking
# that clips and settings outlive all of it. It writes to the real settings folder and closes
# openclip, so it only runs on a build server.
$ErrorActionPreference = 'Stop'
# GitHub shows this next to the failed step, also to people who can't open the log.
trap {
    Write-Host "::error::$("$_`n$($_.ScriptStackTrace)" -replace '%', '%25' -replace "`r" -replace "`n", '%0A')"
    exit 1
}
if (-not $env:CI) { throw 'This changes the openclip on this PC, so it only runs on a build server.' }
Set-Location (Split-Path $PSScriptRoot)

$setup = (Get-Item target\release\bundle\nsis\*-setup.exe).FullName
$app = "$env:LOCALAPPDATA\openclip"
$data = "$env:APPDATA\io.github.chendagoat.openclip"
$clips = Join-Path ([Environment]::GetFolderPath('MyVideos')) 'openclip'
$startMenu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\openclip.lnk"
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'openclip.lnk'
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\openclip'

function Check($what, $ok) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}

function RunAndWait($program, $arguments) {
    $p = Start-Process $program $arguments -Wait -PassThru
    Check "$(Split-Path -Leaf $program) $arguments" ($p.ExitCode -eq 0)
}

function WaitFor($what, [scriptblock]$test) {
    foreach ($i in 1..60) {
        if (& $test) { Write-Host "ok: $what"; return }
        Start-Sleep -Milliseconds 500
    }
    throw "FAILED: $what"
}

function Window { @(Get-Process openclip -ErrorAction SilentlyContinue | ForEach-Object MainWindowTitle) -contains 'openclip' }

function Clips { @(Get-ChildItem $clips -Filter *.mp4 -ErrorAction SilentlyContinue) }

# Path and contents of everything that must not change.
function Kept {
    Get-ChildItem -Recurse -File $clips, "$data\settings.json", "$data\library.json", "$app\my own clip.mp4" |
        Get-FileHash | ForEach-Object { "$($_.Path) $($_.Hash)" }
}

function Same($what, $before) { Check $what (-not (Compare-Object $before (Kept))) }

# Only what Windows itself puts on the path, so a file missing from the installer is noticed.
$env:PATH = "$env:SystemRoot\System32;$env:SystemRoot;$env:SystemRoot\System32\WindowsPowerShell\v1.0"

Write-Host "`n== Install"
RunAndWait $setup '/S'
foreach ($file in 'openclip.exe', 'obs.dll', 'vcruntime140.dll', 'tools\ffmpeg.exe', 'data\libobs\default.effect', 'LICENSE.txt', 'third-party.txt') {
    Check "$file is installed" (Test-Path "$app\$file")
}
$shell = New-Object -ComObject WScript.Shell
foreach ($link in $startMenu, $desktop) {
    Check "$link opens it" ($shell.CreateShortcut($link).TargetPath -eq "$app\openclip.exe")
}
$entry = Get-ItemProperty $registry
Check 'Installed apps lists it with a name, version and publisher' `
    ($entry.DisplayName -eq 'openclip' -and $entry.DisplayVersion -and $entry.Publisher -eq 'openclip')
$run = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue
Check 'nothing was set to start with Windows' (-not $run.openclip)
Check 'the installer made no settings and no clips folder' (-not (Test-Path $data) -and -not (Test-Path $clips))

Write-Host "`n== First run"
Start-Process $startMenu
WaitFor 'its window opens from the Start menu' { Window }
Start-Sleep 8
Start-Process "$app\openclip.exe" '--save-clip'
Start-Sleep 4
Check 'nothing is recorded before someone turns the recorder on' (-not (Clips))
Stop-Process -Name openclip
Start-Sleep 1

Write-Host "`n== Save a clip, on a PC with Counter-Strike 2 and Geometry Dash"
$steam = "$env:TEMP\a steam"
$cfg = "$steam\steamapps\common\CS\game\csgo\cfg"
$reports = "$cfg\gamestate_integration_openclip.cfg"
$geode = "$steam\steamapps\common\Geometry Dash\geode"
$mod = "$geode\mods\chendagoat.openclip.geode"
New-Item -ItemType Directory -Force $cfg, $geode | Out-Null
Set-Content "$cfg\autoexec.cfg" 'mine'
Set-Content "$steam\steamapps\appmanifest_730.acf" '"AppState" { "installdir" "CS" "LastPlayed" "1767200000" }'
Set-Content "$steam\steamapps\appmanifest_322170.acf" '"AppState" { "installdir" "Geometry Dash" "LastPlayed" "1767200000" }'
New-Item -Force 'HKCU:\Software\Valve\Steam' | Out-Null
Set-ItemProperty 'HKCU:\Software\Valve\Steam' SteamPath $steam
New-Item -ItemType Directory -Force $data | Out-Null
[IO.File]::WriteAllText("$data\settings.json", '{"capture":"screen","started":true,"toured":true,"buffer_seconds":45,"cs2_told":true,"cs2_shown":true,"geometry_dash_highlights":true}')
Start-Process $desktop
WaitFor 'its window opens from the desktop' { Window }
# OBS takes a while to load, and until then saving says so and does nothing.
function SaveClip {
    foreach ($i in 1..8) {
        Start-Sleep 5
        if ((Clips) -and (Test-Path "$data\library.json")) { return $true }
        Start-Process "$app\openclip.exe" '--save-clip'
    }
    return $false
}
if (-not (SaveClip)) {
    Write-Host 'No clip. Trying again with a log:'
    Stop-Process -Name openclip
    Start-Sleep 1
    Start-Process "$app\openclip.exe" -RedirectStandardError "$env:TEMP\openclip.log"
    $second = SaveClip
    Get-Content "$env:TEMP\openclip.log"
    Get-ChildItem -Recurse $data, $clips -ErrorAction SilentlyContinue | Select-Object -ExpandProperty FullName
    throw "FAILED: a clip is saved in Videos (with a log: $second)"
}
Write-Host 'ok: a clip is saved in Videos'
Check 'the game was asked to report kills' (Test-Path $reports)
Check 'Geometry Dash got openclip''s part of it' ((Get-Item $mod).Length -gt 0)
Start-Sleep 3
$clip = (Clips)[0].FullName
# Every frame, because the recorder may have run for less than a second.
$stats = & "$app\tools\ffmpeg.exe" -loglevel error -i $clip -an -vf 'signalstats,metadata=print:file=-' -f null -
$brightest = ($stats | Select-String 'YMAX=(\d+)' | ForEach-Object { [int]$_.Matches[0].Groups[1].Value } | Measure-Object -Maximum).Maximum
Check "the clip shows a picture (brightest pixel $brightest)" ($brightest -gt 100)

Write-Host "`n== Highlights"
$port, $token = (Get-Content "$geode\config\chendagoat.openclip\address.txt") -split ' '
function Say($path, $report) {
    $body = $report | ConvertTo-Json -Compress -Depth 5
    Invoke-WebRequest -UseBasicParsing -Method Post -Body $body "http://127.0.0.1:$port$path" | Out-Null
}
function Kills($kills) {
    Say '/' @{
        auth = @{ token = $token }; provider = @{ steamid = '1' }
        map = @{ name = 'de_mirage'; phase = 'live'; mode = 'casual' }
        player = @{ steamid = '1'; match_stats = @{ kills = $kills } }
    }
}
Kills 0
Say '/geometry-dash' @{ token = $token; event = 'complete'; level = 'Stereo Madness' }
Kills 1
# With clips of 45 seconds, a kill is saved after 36.
Start-Sleep 15
WaitFor 'a kill and a level became highlights' {
    $library = Get-Content "$data\library.json" -Raw
    $library -match '1 kill on Mirage' -and $library -match 'Completed Stereo Madness'
}

Write-Host "`n== What it uses while recording"
# openclip and the processes that draw its window.
function Family {
    $all = Get-CimInstance Win32_Process
    $ids = @($all | Where-Object Name -eq 'openclip.exe' | ForEach-Object ProcessId)
    do {
        $count = $ids.Count
        $ids += @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId)
    } while ($ids.Count -gt $count)
    Get-Process -Id $ids -ErrorAction SilentlyContinue
}
function Report($state) {
    $cpu = { (Family | Measure-Object CPU -Sum).Sum }
    $start = & $cpu
    Start-Sleep 15
    $percent = [math]::Round(((& $cpu) - $start) / 15 * 100)
    $family = @(Family)
    $memory = [math]::Round(($family | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)
    Write-Host "${state}: $($family.Count) processes, $memory MB of memory, $percent% of one processor core"
}
$disk = [math]::Round((Get-ChildItem -Recurse -File $app | Measure-Object Length -Sum).Sum / 1MB)
Write-Host "Installed size: $disk MB"
Report 'Window open'
Get-Process openclip | ForEach-Object { $_.CloseMainWindow() | Out-Null }
WaitFor 'closing the window ends everything that drew it' { -not (Family | Where-Object Name -eq 'msedgewebview2') }
Check 'openclip keeps recording' (Get-Process openclip -ErrorAction SilentlyContinue)
Report 'Window closed'

Write-Host "`n== Update while it runs"
# The worst place to keep a clip, and the test of a careful uninstaller.
Copy-Item $clip "$app\my own clip.mp4"
$before = Kept
$dropped = "$app\lua51.dll", "$app\data\obs-plugins\win-capture\graphics-hook64.pdb"
Set-Content $dropped 'from a version that still had this file'
Set-Content "$app\third-party.txt" 'an old version of this file'
Set-ItemProperty $registry DisplayVersion '0.0.1'
RunAndWait $setup '/S'
Check 'the old openclip was closed' (-not (Get-Process openclip -ErrorAction SilentlyContinue))
Check 'its files are the new ones' ((Get-Item "$app\third-party.txt").Length -gt 100)
Check 'the version is the new one' ((Get-ItemProperty $registry).DisplayVersion -eq $entry.DisplayVersion)
Check 'files that openclip no longer has are gone' (-not (Test-Path $dropped | Where-Object { $_ }))
Same 'clips, settings and library are the same after the update' $before
Check 'the game still reports kills' (Test-Path $reports)
Write-Host "`n== Update the way openclip does it by itself"
Set-Content "$app\third-party.txt" 'an old version of this file'
# Not with -Wait, which would also wait for the openclip that this opens.
$p = Start-Process $setup '/P', '/UPDATE', '/R', '/ARGS', '--recording' -PassThru
WaitFor 'the updated openclip opens' { Window }
WaitFor 'the installer is done' { $p.HasExited }
Check 'its files are the new ones' ((Get-Item "$app\third-party.txt").Length -gt 100)
$line = (Get-CimInstance Win32_Process -Filter "name='openclip.exe'").CommandLine
Check "it was told to record ($line)" ($line -match '--recording')
Same 'clips, settings and library are the same after that too' $before
Stop-Process -Name openclip
Start-Sleep 1

Write-Host "`n== Uninstall"
$before = Kept
New-Item -ItemType Directory -Force "$data\sounds", "$data\copies" | Out-Null
Set-Content "$data\sounds\1-1.m4a", "$data\copies\a.mp4" 'left over'
RunAndWait "$app\uninstall.exe" '/S'
WaitFor 'openclip is gone' { -not (Test-Path "$app\openclip.exe") -and -not (Test-Path "$app\uninstall.exe") }
WaitFor 'Installed apps no longer lists it' { -not (Test-Path $registry) }
Check 'both shortcuts are gone' (-not (Test-Path $startMenu) -and -not (Test-Path $desktop))
Same 'clips, settings and library are the same after uninstalling' $before
Check 'the files for the games are gone, and only those' (-not (Test-Path $reports) -and -not (Test-Path $mod) -and (Test-Path "$cfg\autoexec.cfg"))
Check 'sounds and copies are gone' (-not (Test-Path "$data\sounds") -and -not (Test-Path "$data\copies"))
Remove-Item "$app\my own clip.mp4"
$left = @(Get-ChildItem -Recurse -File $app -ErrorAction SilentlyContinue)
Check "no files are left behind $left" (-not $left)

Write-Host "`n== Uninstall with the box for settings ticked"
RunAndWait $setup '/S'
Check 'installing again finds the old settings' (Test-Path "$data\settings.json")
RunAndWait "$app\uninstall.exe" '/S /DELETEAPPDATA'
WaitFor 'settings are gone' { -not (Test-Path $data) }
Check 'the clip is still there' (Test-Path $clip)
