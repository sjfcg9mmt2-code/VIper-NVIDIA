[CmdletBinding()]
param([switch]$AcceptDependencyTerms)
$ErrorActionPreference='Stop'
if (!$AcceptDependencyTerms) {
    Write-Host 'Review docs\v23-full-suite.md and upstream package licences before proceeding.'
    Write-Host 'Run scripts\v23-full-suite.cmd -AcceptDependencyTerms to opt in.'
    exit 2
}
$deps=Join-Path $env:LOCALAPPDATA 'VIper-v23-public-deps'
New-Item -ItemType Directory -Path $deps -Force | Out-Null
$log=Join-Path $deps ('setup-'+[Guid]::NewGuid().ToString('N')+'.txt')
function Note([string]$message) { Write-Host $message; Add-Content -LiteralPath $log -Value $message }
function Get-Pinned([string]$name,[string]$url,[string]$pin) {
    $path=Join-Path $deps ($name+'-'+$pin.Substring(0,12))
    try {
        if (!(Test-Path -LiteralPath $path)) {
            & git.exe clone --no-checkout --filter=blob:none $url $path | Out-Host
            if ($LASTEXITCODE -ne 0) { throw 'clone failed' }
            & git.exe -C $path checkout --detach $pin | Out-Host
            if ($LASTEXITCODE -ne 0) { throw 'checkout failed' }
        }
        $head=(& git.exe -C $path rev-parse HEAD | Select-Object -First 1)
        if ($LASTEXITCODE -ne 0 -or $head -ne $pin) { throw 'pin mismatch; existing checkout left untouched' }
        & git.exe -C $path diff --quiet HEAD --
        if ($LASTEXITCODE -ne 0) { throw 'tracked changes; checkout left untouched' }
        Note "$name ready"
        return $path
    } catch { Note "$name setup failed: $_"; return '' }
}
$ma=Get-Pinned 'D3D12MA' 'https://github.com/GPUOpen-LibrariesAndSDKs/D3D12MemoryAllocator.git' '600949266be004553f74c9ef809384380a9d44cf'
$ds=Get-Pinned 'DirectStorage' 'https://github.com/microsoft/DirectStorage.git' '9352da00f98764ac9f2768e424dacc2cac7cd66d'
$wg=Get-Pinned 'WorkGraphs' 'https://github.com/microsoft/DirectX-Graphics-Samples.git' '68a2b1e97f71642924e74c7757ca21756ad221b5'
$python=''
try {
    $venv=Join-Path $deps 'nvcomp-6.0.0.12'
    $candidate=Join-Path $venv 'Scripts\python.exe'
    if (!(Test-Path -LiteralPath $candidate)) {
        $py=Get-Command py.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($py) { & $py.Source -3 -m venv $venv }
        else { & python.exe -m venv $venv }
        if ($LASTEXITCODE -ne 0) { throw 'venv creation failed' }
    }
    & $candidate -m pip install --disable-pip-version-check --only-binary=:all: --index-url https://pypi.org/simple --extra-index-url https://pypi.nvidia.com 'nvidia-nvcomp-cu13==6.0.0.12' | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'nvCOMP installation failed' }
    $python=$candidate
    Note 'nvCOMP environment ready'
} catch { Note "nvCOMP setup failed: $_" }
$nuget=Get-Command nuget.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
if (!$nuget) { Note 'nuget.exe missing on PATH: DirectStorage and Work Graphs build steps may fail. No unverified executable downloaded.' }
Note "Setup log: $log"
$arguments=@{RestoreAndBuild=$true;TimeoutSeconds=3600;SetupLog=$log}
if ($ma) {$arguments.D3D12MAPath=$ma}
if ($ds) {$arguments.DirectStoragePath=$ds}
if ($wg) {$arguments.WorkGraphsPath=$wg}
if ($python) {$arguments.NvcompPython=$python}
& (Join-Path $PSScriptRoot 'v23-run-suite.ps1') @arguments
