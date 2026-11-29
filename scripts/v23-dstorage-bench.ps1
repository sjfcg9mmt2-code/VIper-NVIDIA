[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Checkout,
    [ValidateSet(128,256,512)][int]$ChunkKiB = 256,
    [ValidateRange(0,5)][int]$SustainedSeconds = 0,
    [ValidateRange(16,256)][int]$SizeMiB = 64,
    [switch]$RestoreAndBuild
)
$ErrorActionPreference = 'Stop'
$pin = '9352da00f98764ac9f2768e424dacc2cac7cd66d'
$root = (Resolve-Path -LiteralPath $Checkout).Path
$head = & git -C $root rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $head.Trim() -ne $pin) { throw 'DirectStorage checkout pin mismatch.' }
& git -C $root diff --quiet HEAD --
if ($LASTEXITCODE -ne 0) { throw 'DirectStorage tracked files differ from pinned HEAD.' }
$sample = Join-Path $root 'Samples\GpuDecompressionBenchmark'
$sln = Join-Path $sample 'GpuDecompressionBenchmark.sln'
$license = Join-Path $root 'LICENSE'
if (!(Test-Path -LiteralPath $sln) -or !(Test-Path -LiteralPath $license)) { throw 'Incomplete checkout.' }
$run = Join-Path $env:TEMP ('viper-v23-dstorage-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
Copy-Item -LiteralPath $license -Destination (Join-Path $run 'UPSTREAM-LICENSE.txt')
Write-Host "Report directory: $run"
$exe = Join-Path $sample 'x64\Release\GpuDecompressionBenchmark.exe'
if ($RestoreAndBuild) {
    $nuget = (Get-Command nuget.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    $msbuild = (Get-Command msbuild.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    $packages = Join-Path $root 'Samples\packages'
    Write-Host "MSBuild selected: $msbuild"
    & $nuget restore $sln -PackagesDirectory $packages -Source 'https://api.nuget.org/v3/index.json' -NonInteractive
    if ($LASTEXITCODE -ne 0) { throw 'NuGet restore failed.' }
    & $msbuild $sln '/t:Rebuild' '/p:Configuration=Release' '/p:Platform=x64' '/m'
    if ($LASTEXITCODE -ne 0) { throw 'MSBuild failed.' }
}
if (!(Test-Path -LiteralPath $exe)) { throw 'Release x64 benchmark missing. Build the pinned solution or use -RestoreAndBuild.' }
# Fresh directory prevents cross-run archive cache reuse.
# Each 1 MiB block contains 512 KiB seeded noise plus zeros. The second
# corpus is fully seeded noise. Neither represents actual game assets.
function New-Corpus([string]$Path, [bool]$Mixed) {
    $rng = New-Object System.Random(2305)
    $block = New-Object byte[] (1MB)
    $stream = [IO.File]::Open($Path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write)
    try {
        for ($i=0; $i -lt $SizeMiB; $i++) {
            $rng.NextBytes($block)
            if ($Mixed) { [Array]::Clear($block,512KB,512KB) }
            $stream.Write($block,0,$block.Length)
        }
    } finally { $stream.Dispose() }
}
$meta = [ordered]@{
    schema=1; sourceCommit=$pin; builtThisRun=[bool]$RestoreAndBuild
    executableSha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    chunkKiB=$ChunkKiB; sustainedSeconds=$SustainedSeconds; sizeMiB=$SizeMiB
    gpu=@(Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion)
    sampleRuntime='1.4.0-preview2-2606.904'; corpora=@()
}
foreach ($kind in @('mixed','noise')) {
    $inputFile = Join-Path $run ($kind + '.bin')
    New-Corpus $inputFile ($kind -eq 'mixed')
    $meta.corpora += [ordered]@{kind=$kind;sha256=(Get-FileHash -LiteralPath $inputFile -Algorithm SHA256).Hash}
}
$meta | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $run 'metadata.json') -Encoding UTF8
foreach ($kind in @('mixed','noise')) {
    $inputFile = Join-Path $run ($kind + '.bin')
    $log = Join-Path $run ($kind + '.log')
    $argsForSample = @($inputFile,("-chunksize:{0}" -f $ChunkKiB),'-validate')
    if ($SustainedSeconds -gt 0) { $argsForSample += ("-sustained:{0}" -f $SustainedSeconds) }
    # Preserve upstream stdout/stderr separately; upstream also writes the clipboard.
    $stderr = Join-Path $run ($kind + '.stderr.log')
    & $exe @argsForSample > $log 2> $stderr
    $rc = $LASTEXITCODE
    Get-Content -LiteralPath $log
    if ($rc -ne 0) { throw "Benchmark failed ($kind), exit $rc. See $run." }
    $passes = @(Select-String -LiteralPath $log -Pattern 'PASSED\.').Count
    if ($passes -eq 0) { throw "No upstream validation pass reported ($kind)." }
    Write-Host "$kind validation pass lines: $passes (inspect all test cases in raw log)"
}
Write-Host "Reports: $run"
