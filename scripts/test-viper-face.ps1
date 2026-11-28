# V10.1 facial correctness experiment: one switch per run.
param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateSet('baseline','readback','depth')][string]$Mode = 'readback'
)
$ErrorActionPreference = 'Continue'
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw "Executable not found." }
$repo = Split-Path $PSScriptRoot -Parent
$menu = Join-Path $repo 'victory-settings.txt'
if (Test-Path -LiteralPath $menu) { throw 'Saved F1 settings override launcher arguments. Rename victory-settings.txt temporarily before a controlled test.' }
$more = @{ VICTORY_WC_NO_BACK = '1' } # Original V10.0 reference; readback mode overrides it.
if ($Mode -eq 'readback') { $more['VICTORY_WC_NO_BACK'] = '0' }
if ($Mode -eq 'depth') { $more['VICTORY_EARLY_DEPTH'] = '0' }
Write-Host "VIper V10.1 experiment: $Mode. Compare the same face and scene with original V10.0 baseline. No frame generation or DLSS."
& "$PSScriptRoot\play-foxhound.ps1" -Exe $Exe -Build release -SeriesS -Dlss off -NoFrameGenReady -Fps 30 -More $more
