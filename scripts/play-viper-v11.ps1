# V11 controlled experiments. Compare the same scene, same camera and same duration.
param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateSet('baseline','retire')][string]$Stage = 'baseline'
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw 'Title executable not found.' }
$repo = Split-Path $PSScriptRoot -Parent
$more = @{
    VICTORY_WC_NO_BACK = '0'
    VICTORY_WC_BAR = '0'
    VICTORY_WINDOWS_BAR_MB = '0'
    VICTORY_REFRESH_CHUNK = '1'
    VICTORY_BVH_BUILDER = '0'
    VICTORY_V11_ASYNC_RETIRE = $(if ($Stage -eq 'retire') { '1' } else { '0' })
}
Write-Host "V11 experiment: $Stage; DLSS Quality; no frame generation; CPU readback enabled"
# Keep all other settings identical, including the mapped-memory budget.
& "$PSScriptRoot\play-foxhound.ps1" -Exe $Exe -Build release -SeriesS -Dlss quality -NoFrameGenReady -Fps 1000 -IgnoreSavedSettings -More $more
