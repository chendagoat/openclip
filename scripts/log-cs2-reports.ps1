# Logs what Counter-Strike 2 reports about a match, to check openclip's rules against a real game.
# Start this, then start CS2, play, and press Ctrl+C when done. Needs nothing but Windows.
#
#   powershell -ExecutionPolicy Bypass -File scripts\log-cs2-reports.ps1 `
#       -Cfg "C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\csgo\cfg"
#
# Steam IDs and player names are replaced before anything is written down.
param(
    [Parameter(Mandatory)] [string] $Cfg,
    [string] $Log = "cs2-reports.jsonl",
    # How long to listen. 0 goes on until Ctrl+C.
    [int] $Seconds = 0
)
$ErrorActionPreference = "Stop"
if (-not (Test-Path -LiteralPath $Cfg -PathType Container)) { throw "There is no folder $Cfg" }
$Log = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Log)
$config = Join-Path $Cfg "gamestate_integration_openclip_log.cfg"
# "localhost", because Windows lets only administrators listen on the address itself.
$address = "http://localhost:31731/"

$ids = @{}
function Hide-Id([string] $id, [string] $own) {
    if (-not $id) { return $id }
    if ($id -eq $own) { return "me" }
    if (-not $ids.ContainsKey($id)) { $ids[$id] = "player $($ids.Count + 1)" }
    $ids[$id]
}

$listener = New-Object System.Net.HttpListener
$listener.Prefixes.Add($address)
$listener.Start()
try {
    @"
"openclip log"
{
    "uri" "$address"
    "timeout" "5.0"
    "buffer" "0.1"
    "throttle" "0.1"
    "heartbeat" "10.0"
    "data"
    {
        "provider" "1"
        "map" "1"
        "player_id" "1"
        "player_match_stats" "1"
    }
}
"@ | Set-Content -LiteralPath $config -Encoding ascii
    Write-Host "Listening. Start CS2 now, or restart it if it is open. Ctrl+C ends this."
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $last = $null
    $longest = 0.0
    $count = 0
    $waiting = $listener.BeginGetContext($null, $null)
    while ($Seconds -eq 0 -or $clock.Elapsed.TotalSeconds -lt $Seconds) {
        # In short steps, or Ctrl+C would have to wait for the next report.
        if (-not $waiting.AsyncWaitHandle.WaitOne(250)) { continue }
        $context = $listener.EndGetContext($waiting)
        $at = [Math]::Round($clock.Elapsed.TotalSeconds, 2)
        $reader = New-Object IO.StreamReader($context.Request.InputStream, [Text.Encoding]::UTF8)
        $body = $reader.ReadToEnd()
        $context.Response.Close()
        $waiting = $listener.BeginGetContext($null, $null)
        try { $report = $body | ConvertFrom-Json } catch { $report = $null }
        if ($null -eq $report) { Write-Host "$at s: a report that can't be read"; continue }

        # Only the parts that openclip reads, so nothing else can slip through.
        $own = [string] $report.provider.steamid
        $entry = [ordered] @{ at = $at; provider = @{ steamid = (Hide-Id $own $own) } }
        if ($report.map) {
            $entry.map = [ordered] @{
                name = $report.map.name; phase = $report.map.phase; mode = $report.map.mode
            }
        }
        if ($report.player) {
            $entry.player = [ordered] @{ steamid = (Hide-Id ([string] $report.player.steamid) $own) }
            if ($report.player.match_stats) { $entry.player.match_stats = $report.player.match_stats }
        }
        $line = $entry | ConvertTo-Json -Compress -Depth 5
        [IO.File]::AppendAllText($Log, $line + "`n")
        if ($null -ne $last) { $longest = [Math]::Max($longest, $at - $last) }
        $last = $at
        $count++
        Write-Host "$at s: $($report.map.mode) $($report.map.name) $($report.map.phase), $($entry.player.steamid), kills $($report.player.match_stats.kills)"
    }
} finally {
    $listener.Close()
    if (Test-Path -LiteralPath $config) { Remove-Item -LiteralPath $config }
    Write-Host "$count reports in $Log. The longest pause was $([Math]::Round($longest, 1)) s."
}
