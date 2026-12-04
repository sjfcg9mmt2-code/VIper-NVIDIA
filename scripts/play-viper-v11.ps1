# V11 controlled experiments. Compare the same scene, same camera and same duration.
param(
    [Parameter(Mandatory)][string]$Exe,
    [string]$NativeBridgeDll,
    [switch]$NativeRefreshBatch,
    [switch]$NativeFrameCore,
    [switch]$NativeWorldCore,
    [switch]$NativeProductionCore,
    [switch]$MilestoneObjectives,
    [ValidateSet('Timing','Assets','Submission','Telemetry','Ownership','Pipelines','Lighting','Completion')][string[]]$DisableObjective = @(),
    [ValidateSet('Levels','Uploads','Retry','Failstop','Recovery','Geometry','Submission')][string[]]$DisableNativeProduction = @(),
    [ValidateSet('Streaming','Lighting','Planner')][string[]]$DisableNativeWorld = @(),
    [ValidateSet('Ranges','Dependencies','Workers','FrontRefresh')][string[]]$DisableNativeFrame = @(),
    [ValidateSet('baseline','retire','geometry','repair','all','v113','v114','v115','v116','v117','v118','v119')][string]$Stage = 'geometry',
    [ValidateSet('0','1')][string]$Umcl = '0',
    [switch]$V24,
    [switch]$V25,
    [switch]$V26,
    [switch]$V27Observe,
    [switch]$V27Shadow,
    [switch]$V27Sparse,
    [switch]$V27AliasUpload,
    [switch]$V27GpuPool,
    [switch]$V27Versions,
    [switch]$V27Reuse,
    [switch]$V27Writes,
    [switch]$V27Snapshots,
    [switch]$V27RetirePool,
    [ValidateSet('Ownership','SelectiveWait','Snapshot','Resolution','Pipeline','Readback','Streaming')][string[]]$DisableV26 = @(),
    [switch]$V26QueuePlan,
    [ValidateSet('Baseline','Air','Diffuse','Reflection')][string]$V26LightingProbe = 'Baseline',
    [switch]$GpuPassProfile,
    [ValidateSet('Memory','Migration','Ownership','Refresh','Readback','Upload','Barriers','Submission','Descriptors','Indirect','Profile','Lighting')][string[]]$DisableV25 = @(),
    [switch]$CanonicalArena,
    [switch]$PieceLedger,
    [ValidateSet('Lighting','PipelineRetry','PipelineDiagnostics','UmclTelemetry','Streaming','MemoryPressure','Temporal','AsyncMigration','CanonicalSnapshot','CanonicalOwnership','DirtyPlan','ReadbackPlan')][string[]]$DisableV24 = @(),
    [switch]$InputCandidate,
    [switch]$WorldStreaming,
    [switch]$StorageMetrics,
    [ValidateSet('handles','one','overlapped','direct')][string]$StorageIo = 'handles',
    [ValidateSet('None','Air','Diffuse','Specular')][string]$ArtifactIsolation = 'None',
    [switch]$MemoryMetrics,
    [switch]$UploadMetrics,
    [switch]$UploadBudget,
    [switch]$LegacyInput,
    [switch]$PcControls,
    [switch]$RemoteDesktop,
    [switch]$Fullscreen,
    [ValidateSet('Keys','Camera','Buttons','Wheel')][string[]]$DisablePc = @(),
    [ValidateRange(0.1,10.0)][double]$MouseSensitivity = 1.0,
    [switch]$InvertMouseY,
    [ValidateSet('left','right','up','down','lb','rb','none')][string]$WheelUp = 'right',
    [ValidateSet('left','right','up','down','lb','rb','none')][string]$WheelDown = 'left',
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
    [ValidateSet('StableLighting','ReflectionGate','HairComposite','OwnershipNarrow','RefreshCull','CardStepExtend','BatchBoost')][string[]]$DisableV119 = @()
)
$ErrorActionPreference = 'Continue'
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw 'Title executable not found.' }
$repo = Split-Path $PSScriptRoot -Parent
$build = if ($GpuPassProfile) { 'diag' } else { 'release' }
$victory = Join-Path $repo "target\$build\victory.exe"
if (-not (Test-Path -LiteralPath $victory -PathType Leaf)) { throw "Build the $build executable before starting the experiment." }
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
    VICTORY_BVH_BUILDER = '0'
    VICTORY_V11_ASYNC_RETIRE = $(if ($Stage -eq 'retire') { '1' } else { '0' })
    VICTORY_V11_STRICT_GEOMETRY = $(if ($Stage -in @('geometry','all','v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V11_FINE_OWNERSHIP = $(if ($FineOwnership -or $Stage -in @('all','v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V11_LIGHTING = $(if ($Lighting -or $Stage -in @('all','v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V11_SHADOW_FILTER = $(if ($ShadowFilter -or $Stage -in @('all','v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V113_DEPTH = $(if ($DepthFix -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V113_REFLECTION = $(if ($ReflectionFix -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V113_DLSS = $(if ($DlssFix -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V113_STATIC_SHADOW = $(if ($StaticShadow -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V113_HEAP_CLIP = $(if ($HeapClip -or $Stage -in @('v113','v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V114_DEPTH = $(if ($EarlyDepthPlane -or $Stage -in @('v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V114_REFLECT = $(if ($HalfReflection -or $Stage -in @('v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V114_LIGHT = $(if ($CameraLight -or $Stage -in @('v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V114_TEMPORAL = $(if ($TemporalInputs -or $Stage -in @('v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V114_LAND = $(if ($IndexedLanding -or $Stage -in @('v114','v115','v116','v117','v118','v119')) { '1' } else { '0' })
    VICTORY_V115_OWNERSHIP = $(if (($OwnershipRetry -or $Stage -in @('v115','v116','v117','v118','v119')) -and 'Ownership' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_REFRESH = $(if (($RefreshSchedule -or $Stage -in @('v115','v116','v117','v118','v119')) -and 'Refresh' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_SHADOW = $(if (($ShadowCensus -or $Stage -in @('v115','v116','v117','v118','v119')) -and 'Shadow' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_REFLECT = $(if (($ReflectionProvenance -or $Stage -in @('v115','v116','v117','v118','v119')) -and 'Reflection' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_LIGHT = $(if (($LocalEnergy -or $Stage -in @('v115','v116','v117','v118','v119')) -and 'Lighting' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V115_TEMPORAL = $(if (($TemporalCensus -or $Stage -in @('v115','v116','v117','v118','v119')) -and 'Temporal' -notin $DisableV115) { '1' } else { '0' })
    VICTORY_V116_OWNERSHIP = $(if (($GroupedOwnership -or $Stage -in @('v116','v117','v118','v119')) -and 'Ownership' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_PRESENT = $(if (($PresentLifecycle -or $Stage -in @('v116','v117','v118','v119')) -and 'Present' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_STREAMLINE_PRESENT = $(if (($PresentLifecycle -or $Stage -in @('v116','v117','v118','v119')) -and 'Present' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_SHADOW = $(if (($RawShadow -or $Stage -in @('v116','v117','v118','v119')) -and 'Shadow' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_REFLECT = $(if (($ReflectionWriters -or $Stage -in @('v116','v117','v118','v119')) -and 'Reflection' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_LIGHT = $(if (($FeedbackLight -or $Stage -in @('v116','v117','v118','v119')) -and 'Lighting' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_TEXTURE = $(if (($AliasCoherency -or $Stage -in @('v116','v117','v118','v119')) -and 'Texture' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V116_DESCRIPTOR = $(if (($DescriptorJobs -or $Stage -in @('v116','v117','v118','v119')) -and 'Descriptor' -notin $DisableV116) { '1' } else { '0' })
    VICTORY_V117_SHARP = $(if (($SceneSharpen -or $Stage -in @('v117','v118','v119')) -and 'Sharpness' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V117_SHADOW = $(if (($StableShade -or $Stage -in @('v117','v118','v119')) -and 'Shadows' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V117_REFLECT = $(if (($ReflectionEnergy -or $Stage -in @('v117','v118','v119')) -and 'Reflections' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V117_LIGHT = $(if (($IndoorEnergy -or $Stage -in @('v117','v118','v119')) -and 'Lighting' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V117_GATHER = $(if (($ReducedGather -or $Stage -in @('v117','v118','v119')) -and 'Gather' -notin $DisableV117) { '1' } else { '0' })
    VICTORY_V118_AGGREGATE = $(if ($Stage -in @('v118','v119') -and 'Aggregate' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V118_SPATIAL = $(if ($Stage -in @('v118','v119') -and 'Spatial' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V118_DEPTH = $(if ($Stage -in @('v118','v119') -and 'Depth' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V118_RELAY = $(if ($Stage -in @('v118','v119') -and 'Relay' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V118_REFRESH = $(if ($Stage -in @('v118','v119') -and 'Refresh' -notin $DisableV118) { '1' } else { '0' })
    VICTORY_V119_STABLE = $(if ($Stage -eq 'v119' -and 'StableLighting' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_REFLECT = $(if ($Stage -eq 'v119' -and 'ReflectionGate' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_HAIR = $(if ($Stage -eq 'v119' -and 'HairComposite' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_OWNERSHIP = $(if ($Stage -eq 'v119' -and 'OwnershipNarrow' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_REFRESH = $(if ($Stage -eq 'v119' -and 'RefreshCull' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_CARD = $(if ($Stage -eq 'v119' -and 'CardStepExtend' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_V119_BATCH = $(if ($Stage -eq 'v119' -and 'BatchBoost' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_PLACED_ORDER = $(if ($Stage -eq 'v119' -and 'CardStepExtend' -notin $DisableV119) { '1' } else { '0' })
    VICTORY_JOIN_PARTS = $(if ($Stage -eq 'v119' -and 'BatchBoost' -notin $DisableV119 -and 'Submission' -notin $DisableV118) { '24' } elseif ($Stage -in @('v118','v119') -and 'Submission' -notin $DisableV118) { '16' } else { '8' })
    VICTORY_JOIN_LISTS = $(if ($Stage -eq 'v119' -and 'BatchBoost' -notin $DisableV119 -and 'Submission' -notin $DisableV118) { '80' } elseif ($Stage -in @('v118','v119') -and 'Submission' -notin $DisableV118) { '64' } else { '48' })
    VICTORY_V11_REPAIR_UNREADABLE = $(if ($Stage -eq 'repair') { '1' } else { '0' })
}
# Explicit options are carried through the inner launcher's override snapshot.
if ($PSBoundParameters.ContainsKey('NativeBridgeDll')) {
    $more.VICTORY_IC175_DLL = $NativeBridgeDll
}
$more.VICTORY_NATIVE_REFRESH_BATCH = if ($NativeRefreshBatch -or $NativeFrameCore) { '1' } else { '0' }
foreach ($feature in @('Ranges','Dependencies','Workers','FrontRefresh')) {
    $key = if ($feature -eq 'FrontRefresh') { 'FRONT_REFRESH' } else { $feature.ToUpperInvariant() }
    $more[('VICTORY_NATIVE_FRAME_' + $key)] = if ($NativeFrameCore -and $feature -notin $DisableNativeFrame) { '1' } else { '0' }
}
foreach ($feature in @('Streaming','Lighting','Planner')) {
    $more[('VICTORY_NATIVE_WORLD_' + $feature.ToUpperInvariant())] = if ($NativeWorldCore -and $feature -notin $DisableNativeWorld) { '1' } else { '0' }
}
if ($more.VICTORY_NATIVE_WORLD_STREAMING -eq '1') {
    $more.VICTORY_V20_TEXTURE_FAIR = '1'
    $more.VICTORY_V20_TEXTURE_EVENTS = '1'
    # Retain bounded frame budgets and existing residency gates.
    $more.VICTORY_TEXTURE_CATCHUP = '0'
}
foreach ($feature in @('Levels','Uploads','Retry','Failstop','Recovery','Geometry','Submission')) {
    $more[('VICTORY_NATIVE_PRODUCTION_' + $feature.ToUpperInvariant())] = if ($NativeProductionCore -and $feature -notin $DisableNativeProduction) { '1' } else { '0' }
}
if ($more.VICTORY_NATIVE_PRODUCTION_FAILSTOP -ne '1') { $more.VICTORY_NATIVE_PRODUCTION_RECOVERY = '0' }
$more.VICTORY_UMCL = $Umcl
if ($CanonicalArena -and (-not $V24 -or $Umcl -ne '1' -or 'CanonicalOwnership' -in $DisableV24)) { throw '-CanonicalArena requires -V24 -Umcl 1 with CanonicalOwnership enabled.' }
$more.VICTORY_V24_CANONICAL_ARENA = $(if ($CanonicalArena) { '1' } else { '0' })
$more.VICTORY_V24_PIECE_LEDGER = $(if ($PieceLedger) { '1' } else { '0' })
if ($V27Observe -and -not $CanonicalArena) {
    throw '-V27Observe requires -CanonicalArena -V24 -Umcl 1.'
}
$more.VICTORY_V27_OBSERVE = if ($V27Observe) { '1' } else { '0' }
$more.VICTORY_V27_SHADOW = if ($V27Shadow) { '1' } else { '0' }
if ($V27Sparse -and -not $V27Shadow) { throw '-V27Sparse requires -V27Shadow for its independent counters.' }
$more.VICTORY_V27_SPARSE = if ($V27Sparse) { '1' } else { '0' }
if ($V27Versions -and -not $V27Shadow) { throw '-V27Versions requires -V27Shadow for its counters.' }
$more.VICTORY_V27_ALIAS_UPLOAD = if ($V27AliasUpload) { '1' } else { '0' }
$more.VICTORY_V27_GPU_POOL = if ($V27GpuPool) { '1' } else { '0' }
$more.VICTORY_V27_VERSIONS = if ($V27Versions) { '1' } else { '0' }

if ($V27Reuse -and -not $V27Shadow) { throw '-V27Reuse requires -V27Shadow.' }
$more.VICTORY_V27_REUSE = if ($V27Reuse) { '1' } else { '0' }
$more.VICTORY_V27_WRITES = if ($V27Writes) { '1' } else { '0' }
$more.VICTORY_V27_SNAPSHOTS = if ($V27Snapshots) { '1' } else { '0' }
$more.VICTORY_V27_RETIRE_POOL = if ($V27RetirePool) { '1' } else { '0' }

if ($V27Shadow) { Write-Host 'V27 shadow interval planner and mirror census enabled.' }
if ($V27Observe) { Write-Host 'V27 retirement and mapping audit enabled; recycling disabled; not an FPS benchmark.' }
if ($V25 -and (-not $V24 -or $Umcl -ne '1')) { throw '-V25 requires -V24 -Umcl 1.' }
foreach ($feature in @('Memory','Migration','Ownership','Refresh','Readback','Upload','Barriers','Submission','Descriptors','Indirect','Profile','Lighting')) {
    $more[('VICTORY_V25_' + $feature.ToUpperInvariant())] = if ($V25 -and $feature -notin $DisableV25) { '1' } else { '0' }
}
if ($V26 -and (-not $V25 -or 'CanonicalOwnership' -in $DisableV24 -or 'Ownership' -in $DisableV25)) {
    throw '-V26 requires -V25 with V24 CanonicalOwnership and V25 Ownership enabled.'
}
foreach ($feature in @('Ownership','SelectiveWait','Snapshot','Resolution','Pipeline','Readback','Streaming')) {
    $more[('VICTORY_V26_' + $feature.ToUpperInvariant())] = if ($V26 -and $feature -notin $DisableV26) { '1' } else { '0' }
}
if ('CanonicalSnapshot' -in $DisableV24) { $more.VICTORY_V26_SNAPSHOT = '0' }
if (($V26QueuePlan -or $V26LightingProbe -ne 'Baseline') -and -not $V26) {
    throw 'V26 diagnostic experiments require -V26.'
}
# The planning pass has CPU overhead; keep it separate from the FPS benchmark.
$more.VICTORY_V26_QUEUEPLAN = if ($V26QueuePlan) { '1' } else { '0' }
if ($V26QueuePlan) {
    $more.VICTORY_ASYNC_QUEUE = 'plan'
    Write-Host 'V26 queue planning diagnostic: all work still executes on the direct queue.'
}
# One lighting contribution per A/B run; do not alter baseline strengths
# or infer an indoor/outdoor classification from brightness alone.
switch ($V26LightingProbe) {
    'Air'        { $more.VICTORY_AMBIENT_AIR = '0.75' }
    'Diffuse'    { $more.VICTORY_AMBIENT = '0.55' }
    'Reflection' { $more.VICTORY_AMBIENT_SPECULAR = '0.75' }
}
if ($V26LightingProbe -ne 'Baseline') {
    Write-Host "V26 lighting probe: $V26LightingProbe (experimental, compare identical scene against Baseline)"
}
if ($GpuPassProfile) {
    # Existing per-command GPU timestamp profiler. It serialises lists and
    # enables DRED markers: not a comparable FPS run.
    $more.VICTORY_GPU_TIMING = '1'
    $more.VICTORY_D3D12_DRED = '1'
    $more.VICTORY_V25_PROFILE = '0'
    Write-Host 'GPU pass profiling: diagnostic build; synchronised lists; not for FPS comparison.'
}
if ($V24) {
    $more.VICTORY_AMBIENT_ONCE = $(if ('Lighting' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V20_PSO_RETRY = $(if ('PipelineRetry' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_PSO_DIAGNOSTICS = $(if ('PipelineDiagnostics' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_UMCL_TELEMETRY = $(if ('UmclTelemetry' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_STREAMING = $(if ('Streaming' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_MEMORY_PRESSURE = $(if ('MemoryPressure' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_TEMPORAL = $(if ('Temporal' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_ASYNC_MIGRATION = $(if ('AsyncMigration' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_CANONICAL_SNAPSHOT = $(if ('CanonicalSnapshot' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_CANONICAL_OWNERSHIP = $(if ('CanonicalOwnership' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_DIRTY_PLAN = $(if ('DirtyPlan' -notin $DisableV24) { '1' } else { '0' })
    $more.VICTORY_V24_READBACK_PLAN = $(if ('ReadbackPlan' -notin $DisableV24) { '1' } else { '0' })
}

foreach ($objective in @('Timing','Assets','Submission','Telemetry','Ownership','Pipelines','Lighting','Completion')) {
    $more[('VICTORY_OBJECTIVE_' + $objective.ToUpperInvariant())] = if ($MilestoneObjectives -and $objective -notin $DisableObjective) { '1' } else { '0' }
}
if ($more.VICTORY_OBJECTIVE_OWNERSHIP -eq '1') {
    # Existing bounded worker only receives D3D12 resources already past
    # the retirement gate. Pressure forces inline release.
    $more.VICTORY_V11_ASYNC_RETIRE = '1'
}
if ($more.VICTORY_OBJECTIVE_TIMING -eq '1') {
    $more.VICTORY_TIMER_LOG = '1'
}
$more.VICTORY_LOG = 'info'
$more.VICTORY_V22_STORAGE_FIT = if ($WorldStreaming) { '1' } else { '0' }
$more.VICTORY_DSTORAGE_IO = $StorageIo
$more.VICTORY_V22_STORAGE_METRICS = if ($StorageMetrics -or $more.VICTORY_OBJECTIVE_TELEMETRY -eq '1' -or $more.VICTORY_OBJECTIVE_COMPLETION -eq '1') { '1' } else { '0' }
# Change just one approximate-light contribution per isolation run.
# These are diagnostic visual differences, never the production default.
switch ($ArtifactIsolation) {
    'Air' { $more.VICTORY_AMBIENT_AIR = '0' }
    'Diffuse' { $more.VICTORY_AMBIENT = '0' }
    'Specular' { $more.VICTORY_AMBIENT_SPECULAR = '0' }
}
if ($ArtifactIsolation -ne 'None') { Write-Host "Artifact isolation: $ArtifactIsolation (compare identical view; not a fix)" }
$more.VICTORY_V22_MEMORY_METRICS = if ($MemoryMetrics -or $more.VICTORY_OBJECTIVE_TELEMETRY -eq '1') { '1' } else { '0' }
$more.VICTORY_V22_UPLOAD_METRICS = if ($UploadMetrics -or $NativeProductionCore) { '1' } else { '0' }
$more.VICTORY_V22_UPLOAD_BUDGET = if ($UploadBudget -or $more.VICTORY_NATIVE_WORLD_STREAMING -eq '1') { '1' } else { '0' }
if ($PcControls -and (-not $InputCandidate -or $LegacyInput)) { throw '-PcControls requires native -InputCandidate.' }
if ($RemoteDesktop -and (-not $PcControls -or -not $InputCandidate -or $LegacyInput)) { throw '-RemoteDesktop requires -InputCandidate -PcControls.' }
$more.VICTORY_REMOTE_MOUSE = $(if ($RemoteDesktop) { '1' } else { '0' })
if ($Fullscreen) { $more.VICTORY_FULLSCREEN = '1' }
if ($LegacyInput -and -not $InputCandidate) { throw '-LegacyInput requires -InputCandidate.' }
if ($InputCandidate) {
    # Carry the previously requested V21 switches explicitly through the inner launcher.
    foreach ($k in @('PARTIAL_LANDING','VIEW_CACHE','BARRIER_BATCH','UPLOAD_OVERLAP','INDEXED_PENDING','INDEXED_SNAPSHOTS','BACK_SCRATCH','DIRECT_JOURNAL','TRANSFER_WORD_SCAN','TRANSFER_GAPS')) {
        $more["VICTORY_V21_$k"] = '1'
    }
    $raw = if ($LegacyInput) { '0' } else { '1' }
    $more.VICTORY_RAW_INPUT = $raw
    $more.VICTORY_RAW_PAD = $raw
    $more.VICTORY_RAW_INPUT_DIAGNOSTICS = $raw
    $more.VICTORY_MOUSE_CAPTURE = '1'
    $more.VICTORY_MOUSE_WARP = $(if ($RemoteDesktop) { '1' } else { '0' })
    foreach ($feature in @('Keys','Camera','Buttons','Wheel')) {
        $more[('VICTORY_PC_' + $feature.ToUpperInvariant())] = if ($PcControls -and $feature -notin $DisablePc) { '1' } else { '0' }
    }
    $more.VICTORY_PC_SENSITIVITY = $MouseSensitivity.ToString([Globalization.CultureInfo]::InvariantCulture)
    $more.VICTORY_PC_INVERT_Y = if ($InvertMouseY) { '1' } else { '0' }
    $more.VICTORY_PC_WHEEL_UP = $WheelUp
    $more.VICTORY_PC_WHEEL_DOWN = $WheelDown
    if ($env:VICTORY_RAW_BINDINGS) { $more.VICTORY_RAW_BINDINGS = $env:VICTORY_RAW_BINDINGS }
}
if ($more.VICTORY_V11_FINE_OWNERSHIP -eq '1' -and $more.VICTORY_V11_STRICT_GEOMETRY -ne '1') { throw 'Fine ownership requires strict geometry.' }
Write-Host "Runtime profile: $Stage; fine ownership=$($more.VICTORY_V11_FINE_OWNERSHIP); lighting=$($more.VICTORY_V11_LIGHTING); shadow=$($more.VICTORY_V11_SHADOW_FILTER); DLSS Quality; no frame generation; CPU readback enabled"
# Keep all other settings identical, including the mapped-memory budget.
& "$PSScriptRoot\play-foxhound.ps1" -Exe $Exe -Build $build -SeriesS -Dlss quality -NoFrameGenReady -Fps $(if ($more.VICTORY_OBJECTIVE_TIMING -eq '1') {30} else {1000}) -IgnoreSavedSettings -More $more
