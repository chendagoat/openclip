# Plays a pretend Counter-Strike 2 match to an openclip that is open, for computers without the game.
#
#   powershell -ExecutionPolicy Bypass -File scripts\send-cs2-reports.ps1 -Play Match
#
# openclip's settings.json needs "cs2_highlights" and "cs2_told" set to true when openclip starts.
# openclip then listens even if CS2 isn't found, and has made the secret that this script reads.
# Without a secret in there yet, set "cs2_secret" to any text too.
param(
    # Match: spectating, warmup and three kills that count. Deathmatch: two kills.
    # Quiet: reports without a kill. Leaving this script is like closing the game.
    [ValidateSet("Match", "Deathmatch", "Quiet")] [string] $Play = "Match",
    [string] $Settings = "$env:APPDATA\io.github.chendagoat.openclip\settings.json",
    # How long to go on after the last kill, as if nothing else happened.
    [int] $Seconds = 30
)
$ErrorActionPreference = "Stop"
$secret = (Get-Content -LiteralPath $Settings -Raw | ConvertFrom-Json).cs2_secret
if (-not $secret) { throw "There is no cs2_secret in $Settings" }
$mode = if ($Play -eq "Deathmatch") { "deathmatch" } else { "competitive" }

function Send-Report([int] $kills, [string] $phase = "live", [string] $who = "1") {
    $body = @{
        auth = @{ token = $secret }
        provider = @{ steamid = "1" }
        map = @{ name = "de_mirage"; phase = $phase; mode = $mode }
        player = @{ steamid = $who; match_stats = @{ kills = $kills } }
    } | ConvertTo-Json -Compress
    $reply = Invoke-WebRequest -Uri "http://127.0.0.1:31730/" -Method Post -Body $body -UseBasicParsing
    Write-Host "$(Get-Date -Format HH:mm:ss) $phase, player $who, kills $kills -> $($reply.StatusCode)"
}

if ($Play -eq "Match") {
    Send-Report 0 "warmup"
    Send-Report 1 "warmup" # doesn't count
}
Send-Report 0
if ($Play -ne "Quiet") {
    # Long enough for the recorder to have something from before the kill.
    Start-Sleep -Seconds 8
    Send-Report 1
    Start-Sleep -Seconds 2
    Send-Report 2
}
$kills = if ($Play -eq "Quiet") { 0 } else { 2 }
if ($Play -eq "Match") {
    Start-Sleep -Seconds 1
    Send-Report 15 "live" "2" # a teammate's
    Send-Report 2
    Start-Sleep -Seconds 12
    Send-Report 3
    $kills = 3
}
$end = (Get-Date).AddSeconds($Seconds)
while ((Get-Date) -lt $end) {
    Start-Sleep -Seconds 5
    Send-Report $kills
}
