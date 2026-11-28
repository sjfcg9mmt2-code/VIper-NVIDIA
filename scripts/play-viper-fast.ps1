# VIper V10.3: optional aggressive profile, not a validated performance claim.
param(
    [Parameter(Mandatory)][string]$Exe
)
$ErrorActionPreference = 'Continue'
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw "Title executable not found." }
$repo = Split-Path $PSScriptRoot -Parent
$sl = if ($env:VICTORY_STREAMLINE_DIR) { $env:VICTORY_STREAMLINE_DIR } else { Join-Path $repo 'nvidia-sdk\Streamline\bin\x64' }
if (-not (Test-Path -LiteralPath (Join-Path $sl 'sl.interposer.dll'))) { throw "NVIDIA Streamline missing; run Get-NVIDIA-DLSS.cmd first." }
# Leave shader-written title buffers coherent. Only try directly mapped
# GPU upload memory for allocator windows using upstream's budget checks.
$more = @{
    VICTORY_WC_NO_BACK = '0'
    VICTORY_WC_BAR = '0'
    VICTORY_BVH_BUILDER = '0'
    VICTORY_REFRESH_CHUNK = '1'
    VICTORY_WINDOWS_BAR_MB = '1024'
}
# Measure only rendered frames; do not initialise either frame-generation backend.
Write-Host 'VIper V10.3: Series S, DLSS Quality, frame generation OFF, readback ON, RT OFF, experimental mapped windows (up to 1024 MiB).'
& "$PSScriptRoot\play-foxhound.ps1" -Exe $Exe -Build release -SeriesS -Dlss quality -NoFrameGenReady -Fps 1000 -IgnoreSavedSettings -More $more
