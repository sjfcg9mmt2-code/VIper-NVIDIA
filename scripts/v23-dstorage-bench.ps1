[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Checkout,
    [ValidateSet(128,256,512)][int]$ChunkKiB = 256,
    [ValidateRange(0,5)][int]$SustainedSeconds = 0,
    [ValidateRange(16,256)][int]$SizeMiB = 64,
    [switch]$RestoreAndBuild,
    [switch]$Diagnostic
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
if ($Diagnostic) {
    if (!$RestoreAndBuild) { throw 'Diagnostic mode requires rebuilding.' }
    $copy=Join-Path (Split-Path -Parent $sample) ('GpuDecompressionDiagnostic-'+[Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $copy | Out-Null
    Get-ChildItem -LiteralPath $sample -File | Copy-Item -Destination $copy
    $sample=$copy
    $sln=Join-Path $sample 'GpuDecompressionBenchmark.sln'
    $source=Join-Path $sample 'GpuDecompressionBenchmark.cpp'
    $code=[IO.File]::ReadAllText($source)
    function Replace-Exact([string]$old,[string]$new) {
        if (!$script:code.Contains($old)) { throw "Diagnostic source anchor missing: $old" }
        $script:code=$script:code.Replace($old,$new)
    }
    Replace-Exact 'int wmain(int argc, wchar_t* argv[])' 'int wmain(int argc, wchar_t* argv[]) try'
    Replace-Exact 'check_hresult(DStorageSetConfiguration(&config));' 'std::cerr << "DIAG configuration" << std::endl; check_hresult(DStorageSetConfiguration(&config));'
    Replace-Exact 'check_hresult(DStorageGetFactory(IID_PPV_ARGS(factory.put())));' 'std::cerr << "DIAG factory" << std::endl; check_hresult(DStorageGetFactory(IID_PPV_ARGS(factory.put())));'
    Replace-Exact 'factory->SetDebugFlags(DSTORAGE_DEBUG_SHOW_ERRORS | DSTORAGE_DEBUG_BREAK_ON_ERROR);' 'std::cerr << "DIAG debug flags" << std::endl; factory->SetDebugFlags(DSTORAGE_DEBUG_SHOW_ERRORS);'
    Replace-Exact 'CustomDecompression customDecompression(factory.get(), std::thread::hardware_concurrency());' 'std::cerr << "DIAG custom decompression init" << std::endl; CustomDecompression customDecompression(factory.get(), std::thread::hardware_concurrency()); std::cerr << "DIAG custom init complete" << std::endl;'
    Replace-Exact 'bool passed = ValidateDecompression(' 'std::cerr << "DIAG validation begin" << std::endl; bool passed = ValidateDecompression('
    Replace-Exact 'void SetClipboardText(std::wstring const& str)' 'void SetClipboardText(std::wstring const& str)'
    $anchor='void SetClipboardText(std::wstring const& str)'
    $pos=$code.LastIndexOf($anchor)
    if ($pos -lt 0) { throw 'Missing clipboard function anchor' }
    $handler=@'
catch (const winrt::hresult_error& e)
{
    std::wcerr << L"DIAG HRESULT=0x" << std::hex << static_cast<unsigned long>(e.code().value) << L" " << e.message().c_str() << std::endl;
    return 2;
}
catch (const std::exception& e)
{
    std::cerr << "DIAG exception: " << e.what() << std::endl;
    return 3;
}

'@
    $code=$code.Insert($pos,$handler)
    [IO.File]::WriteAllText($source,$code,[Text.UTF8Encoding]::new($false))
    $context=Join-Path $sample 'DStorageTestContext.h'
    $ctx=[IO.File]::ReadAllText($context)
    foreach ($pair in @(
        @('check_hresult(factory->SetStagingBufferSize(StagingBufferSizeBytes));','std::cerr << "DIAG staging size" << std::endl; check_hresult(factory->SetStagingBufferSize(StagingBufferSizeBytes));'),
        @('check_hresult(D3D12CreateDevice(nullptr, D3D_FEATURE_LEVEL_12_1, IID_PPV_ARGS(&Device)));','std::cerr << "DIAG default D3D12 device" << std::endl; check_hresult(D3D12CreateDevice(nullptr, D3D_FEATURE_LEVEL_12_1, IID_PPV_ARGS(&Device)));'),
        @('check_hresult(factory->CreateQueue(&queueDesc, IID_PPV_ARGS(Queue.put())));','std::cerr << "DIAG queue creation" << std::endl; check_hresult(factory->CreateQueue(&queueDesc, IID_PPV_ARGS(Queue.put())));')
    )) {
        if (!$ctx.Contains($pair[0])) { throw 'Context diagnostic anchor missing' }
        $ctx=$ctx.Replace($pair[0],$pair[1])
    }
    [IO.File]::WriteAllText($context,$ctx,[Text.UTF8Encoding]::new($false))
    Write-Host "Diagnostic source copy: $sample"
}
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
    $oldPreference=$ErrorActionPreference
    try {
        $ErrorActionPreference='Continue'
        & $exe @argsForSample > $log 2> $stderr
        $rc=$LASTEXITCODE
    } finally { $ErrorActionPreference=$oldPreference }
    Get-Content -LiteralPath $log
    if (Test-Path -LiteralPath $stderr) { Get-Content -LiteralPath $stderr }
    if ($rc -ne 0) { throw "Benchmark failed ($kind), exit $rc. See $run." }
    $passes = @(Select-String -LiteralPath $log -Pattern 'PASSED\.').Count
    if ($passes -eq 0) { throw "No upstream validation pass reported ($kind)." }
    Write-Host "$kind validation pass lines: $passes (inspect all test cases in raw log)"
}
Write-Host "Reports: $run"
