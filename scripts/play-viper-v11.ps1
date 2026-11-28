# V11 controlled experiments. Compare the same scene, same camera and same duration.
param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateSet('baseline','retire','geometry','repair','all','v113','v114','v115','v116','v117','v118','v119','v120','v121')][string]$Stage = 'geometry',
    [switch]$FineOwnership,
    [switch]$Lighting,
    [switch]$ShadowFilter,
    [switch]$DepthFix,
    [switch]$ReflectionFix,
    [switch]$DlssFix,
    [switch]$StaticShadow,
    [switch]$HeapClip,
    [switch]$EarlyDepthPlane,
    [switch]$HalfReflection,
    [switch]$CameraLight,
    [switch]$TemporalInputs,
    [switch]$IndexedLanding,
    [switch]$OwnershipRetry,
    [switch]$RefreshSchedule,
    [switch]$ShadowCensus,
    [switch]$ReflectionProvenance,
    [switch]$LocalEnergy,
    [switch]$TemporalCensus,
    [ValidateSet('Ownership','Refresh','Shadow','Reflection','Lighting','Temporal')][string[]]$DisableV115 = @(),
    [switch]$GroupedOwnership,
    [switch]$PresentLifecycle,
    [switch]$RawShadow,
    [switch]$ReflectionWriters,
    [switch]$FeedbackLight,
    [switch]$AliasCoherency,
    [switch]$DescriptorJobs,
    [ValidateSet('Ownership','Present','Shadow','Reflection','Lighting','Texture','Descriptor')][string[]]$DisableV116 = @(),
    [switch]$SceneSharpen,
    [switch]$StableShade,
    [switch]$ReflectionEnergy,
    [switch]$IndoorEnergy,
    [switch]$ReducedGather,
    [ValidateSet('Sharpness','Shadows','Reflections','Lighting','Gather')][string[]]$DisableV117 = @(),
    [ValidateSet('Aggregate','Spatial','Depth','Relay','Refresh','Submission')][string[]]$DisableV118 = @(),
    [ValidateSet('StableLighting','ReflectionGate','HairComposite','OwnershipNarrow','RefreshCull','CardStepExtend','BatchBoost')][string[]]$DisableV119 = @(),
    [ValidateSet('OwnershipProof','DepthLifetime','Hierarchy','SurfaceConfidence','GpuTiming')][string[]]$DisableV120 = @(),
    [ValidateSet('Gradients','Quads','NativeRT','InvalidValues','Compiler','Texture','Writes','Temporal')][string[]]$DisableV121 = @(),
    [switch]$NativeRT,
    [switch]$NativeTemporal
)
$ErrorActionPreference = 'Continue'
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw 'Title executable not found.' }
$repo = Split-Path $PSScriptRoot -Parent
$victory = Join-Path $repo 'target\release\victory.exe'
if (-not (Test-Path -LiteralPath $victory -PathType Leaf)) { throw 'Build the release executable before starting the experiment.' }
$revision = (& git -C $repo rev-parse HEAD)
if ($LASTEXITCODE -ne 0 -or -not $revision) { throw 'Cannot identify source revision.' }
$binary = (Get-FileHash -LiteralPath $victory -Algorithm SHA256 -ErrorAction Stop).Hash
# The recovered V11 benchmark uses these persistent cache and data roots.
# Keep an explicit user override, but don't fall back to a cold cache after reboot.
if (-not $env:VICTORY_CACHE_DIR) { $env:VICTORY_CACHE_DIR = Join-Path $env:LOCALAPPDATA 'VIper-V10\cache' }
if (-not $env:VICTORY_DATA_DIR) { $env:VICTORY_DATA_DIR = Join-Path $env:LOCALAPPDATA 'VIper-V10\data' }
$more = @{
    VICTORY_V11_STAGE = $Stage
    VICTORY_V11_SOURCE = $revision.Trim()
    VICTORY_V11_BINARY_SHA256 = $binary
    VICTORY_WC_NO_BACK = '0'
    VICTORY_WC_BAR = '0'
    VICTORY_WINDOWS_BAR_MB = '1024'
    VICTORY_REFRESH_CHUNK = '1'
    VICTORY_BVH_BUILDER = $(if ($Stage -eq 'v121' -and $NativeRT -and 'NativeRT' -notin $DisableV121) { '1' } else { '0' })
    VICTORY_V11_ASYNC_RETIRE = $(if ($Stage -eq 'retire') { '1' } else { '0' })
    VICTORY_V11_STRICT_GEOMETRY = $(if ($Stage -in @('geometry','all','v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V11_FINE_OWNERSHIP = $(if ($FineOwnership -or $Stage -in @('all','v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V11_LIGHTING = $(if ($Lighting -or $Stage -in @('all','v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V11_SHADOW_FILTER = $(if ($ShadowFilter -or $Stage -in @('all','v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V113_DEPTH = $(if ($DepthFix -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V113_REFLECTION = $(if ($ReflectionFix -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V113_DLSS = $(if ($DlssFix -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V113_STATIC_SHADOW = $(if ($StaticShadow -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V113_HEAP_CLIP = $(if ($HeapClip -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V114_DEPTH = $(if ($EarlyDepthPlane -or $Stage -in @('v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V114_REFLECT = $(if ($HalfReflection -or $Stage -in @('v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V114_LIGHT = $(if ($CameraLight -or $Stage -in @('v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V114_TEMPORAL = $(if ($TemporalInputs -or $Stage -in @('v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V114_LAND = $(if ($IndexedLanding -or $Stage -in @('v114','v115','v116','v117','v118','v119','v120','v121')) { '1' } else { '0' })
    VICTORY_V115_OWNERSHIP = $(if (($OwnershipRetry -or $Stage -in @('v115','v116','v117','v118','v119','v120','v121')) -and 'Ownership' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_REFRESH = $(if (($RefreshSchedule -or $Stage -in @('v115','v116','v117','v118','v119','v120','v121')) -and 'Refresh' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_SHADOW = $(if (($ShadowCensus -or $Stage -in @('v115','v116','v117','v118','v119','v120','v121')) -and 'Shadow' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_REFLECT = $(if (($ReflectionProvenance -or $Stage -in @('v115','v116','v117','v118','v119','v120','v121')) -and 'Reflection' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_LIGHT = $(if (($LocalEnergy -or $Stage -in @('v115','v116','v117','v118','v119','v120','v121')) -and 'Lighting' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_TEMPORAL = $(if (($TemporalCensus -or $Stage -in @('v115','v116','v117','v118','v119','v120','v121')) -and 'Temporal' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V116_OWNERSHIP = $(if (($GroupedOwnership -or $Stage -in @('v116','v117','v118','v119','v120','v121')) -and 'Ownership' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_PRESENT = $(if (($PresentLifecycle -or $Stage -in @('v116','v117','v118','v119','v120','v121')) -and 'Present' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_STREAMLINE_PRESENT = $(if (($PresentLifecycle -or $Stage -in @('v116','v117','v118','v119','v120','v121')) -and 'Present' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_SHADOW = $(if (($RawShadow -or $Stage -in @('v116','v117','v118','v119','v120','v121')) -and 'Shadow' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_REFLECT = $(if (($ReflectionWriters -or $Stage -in @('v116','v117','v118','v119','v120','v121')) -and 'Reflection' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_LIGHT = $(if (($FeedbackLight -or $Stage -in @('v116','v117','v118','v119','v120','v121')) -and 'Lighting' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_TEXTURE = $(if (($AliasCoherency -or $Stage -in @('v116','v117','v118','v119','v120','v121')) -and 'Texture' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_DESCRIPTOR = $(if (($DescriptorJobs -or $Stage -in @('v116','v117','v118','v119','v120','v121')) -and 'Descriptor' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V117_SHARP = $(if (($SceneSharpen -or $Stage -in @('v117','v118','v119','v120','v121')) -and 'Sharpness' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V117_SHADOW = $(if (($StableShade -or $Stage -in @('v117','v118','v119','v120','v121')) -and 'Shadows' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V117_REFLECT = $(if (($ReflectionEnergy -or $Stage -in @('v117','v118','v119','v120','v121')) -and 'Reflections' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V117_LIGHT = $(if (($IndoorEnergy -or $Stage -in @('v117','v118','v119','v120','v121')) -and 'Lighting' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V117_GATHER = $(if (($ReducedGather -or $Stage -in @('v117','v118','v119','v120','v121')) -and 'Gather' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V118_AGGREGATE = $(if ($Stage -in @('v118','v119','v120','v121') -and 'Aggregate' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V118_SPATIAL = $(if ($Stage -in @('v118','v119','v120','v121') -and 'Spatial' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V118_DEPTH = $(if ($Stage -in @('v118','v119','v120','v121') -and 'Depth' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V118_RELAY = $(if ($Stage -in @('v118','v119','v120','v121') -and 'Relay' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V118_REFRESH = $(if ($Stage -in @('v118','v119','v120','v121') -and 'Refresh' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V119_STABLE = $(if ($Stage -in @('v119','v120','v121') -and 'StableLighting' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_REFLECT = $(if ($Stage -in @('v119','v120','v121') -and 'ReflectionGate' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_HAIR = $(if ($Stage -in @('v119','v120','v121') -and 'HairComposite' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_OWNERSHIP = $(if ($Stage -in @('v119','v120','v121') -and 'OwnershipNarrow' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_REFRESH = $(if ($Stage -in @('v119','v120','v121') -and 'RefreshCull' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_CARD = $(if ($Stage -eq 'v119' -and 'CardStepExtend' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_BATCH = $(if ($Stage -eq 'v119' -and 'BatchBoost' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_PLACED_ORDER = $(if ($Stage -eq 'v119' -and 'CardStepExtend' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_JOIN_PARTS = $(if ($Stage -eq 'v119' -and 'BatchBoost' -notin $DisableV119 -and 'Submission' -notin $DisableV118) { '24' } elseif ($Stage -in @('v118','v119','v120','v121') -and 'Submission' -notin $DisableV118) { '16' } else { '8' })
    VICTORY_JOIN_LISTS = $(if ($Stage -eq 'v119' -and 'BatchBoost' -notin $DisableV119 -and 'Submission' -notin $DisableV118) { '80' } elseif ($Stage -in @('v118','v119','v120','v121') -and 'Submission' -notin $DisableV118) { '64' } else { '48' })
    VICTORY_V120_OWNERSHIP = $(if ($Stage -in @('v120','v121') -and 'OwnershipProof' -notin $DisableV120) { '1' } else { '0' })
    VICTORY_V120_PLANES = $(if ($Stage -in @('v120','v121') -and 'DepthLifetime' -notin $DisableV120) { '1' } else { '0' })
    VICTORY_V120_HIERARCHY = $(if ($Stage -in @('v120','v121') -and 'Hierarchy' -notin $DisableV120) { '1' } else { '0' })
    VICTORY_V120_SURFACE = $(if ($Stage -in @('v120','v121') -and 'SurfaceConfidence' -notin $DisableV120) { '1' } else { '0' })
    VICTORY_V120_TIMING = $(if ($Stage -in @('v120','v121') -and 'GpuTiming' -notin $DisableV120) { '1' } else { '0' })
    VICTORY_V121_GRADIENTS = $(if ($Stage -eq 'v121' -and 'Gradients' -notin $DisableV121) { '1' } else { '0' })
    VICTORY_V121_QUADS = $(if ($Stage -eq 'v121' -and 'Quads' -notin $DisableV121) { '1' } else { '0' })
    VICTORY_V121_RT = $(if ($Stage -eq 'v121' -and 'NativeRT' -notin $DisableV121) { '1' } else { '0' })
    VICTORY_V121_FINITE = $(if ($Stage -eq 'v121' -and 'InvalidValues' -notin $DisableV121) { '1' } else { '0' })
    VICTORY_V121_TEXTURE = $(if ($Stage -eq 'v121' -and 'Texture' -notin $DisableV121) { '1' } else { '0' })
    VICTORY_V121_WRITES = $(if ($Stage -eq 'v121' -and 'Writes' -notin $DisableV121) { '1' } else { '0' })
    VICTORY_V121_TEMPORAL = $(if ($Stage -eq 'v121' -and 'Temporal' -notin $DisableV121) { '1' } else { '0' })
    VICTORY_V11_REPAIR_UNREADABLE = $(if ($Stage -eq 'repair') { '1' } else { '0' })
}
if ($more.VICTORY_V11_FINE_OWNERSHIP -eq '1' -and $more.VICTORY_V11_STRICT_GEOMETRY -ne '1') { throw 'Fine ownership requires strict geometry.' }
if ($Stage -eq 'v121') {
    # Existing wide-load compiler pass, independently reversible.
    $more.VICTORY_SHADER_OPT = if ('Compiler' -notin $DisableV121) { '127' } else { '63' }
    if ($more.VICTORY_BVH_BUILDER -eq '1') {
        $more.VICTORY_BVH_BOUNDS = '1'
        Write-Warning 'Experimental native RT: builder execution and traversal correctness are NOT certified. Use a disposable save/checkpoint. Remove -NativeRT to recover. The existing lighting stand-in yields to a ready builder.'
    }
    Write-Host ("V12.1 controls: " + (($more.Keys | Where-Object { $_ -like 'VICTORY_V121_*' } | Sort-Object | ForEach-Object { "$_=$($more[$_])" }) -join ', ') + "; shader-opt=$($more.VICTORY_SHADER_OPT); native-RT=$($more.VICTORY_BVH_BUILDER)")
    Write-Host 'Translator changes use a new cache fingerprint. First run may compile shaders; keep the existing cache directory.'
}
if ($NativeRT -and $Stage -ne 'v121') { throw '-NativeRT requires -Stage v121.' }
if ($NativeTemporal -and $Stage -ne 'v121') { throw '-NativeTemporal requires -Stage v121.' }
$upscaler=if($NativeTemporal){'off'}else{'quality'}
Write-Host "V11 experiment: $Stage; fine ownership=$($more.VICTORY_V11_FINE_OWNERSHIP); lighting=$($more.VICTORY_V11_LIGHTING); shadow=$($more.VICTORY_V11_SHADOW_FILTER); upscaler=$upscaler; no frame generation; CPU readback enabled"
# Keep all other settings identical, including the mapped-memory budget.
& "$PSScriptRoot\play-foxhound.ps1" -Exe $Exe -Build release -SeriesS -Dlss $upscaler -NoFrameGenReady -Fps 1000 -IgnoreSavedSettings -More $more
