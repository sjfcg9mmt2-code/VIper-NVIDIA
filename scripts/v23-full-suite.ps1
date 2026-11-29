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
function Invoke-GitChecked([string[]]$GitArgs) {
    $output=@(& git.exe @GitArgs 2>&1)
    $rc=$LASTEXITCODE
    foreach ($line in $output) { Add-Content -LiteralPath $log -Value ([string]$line) }
    if ($rc -ne 0) { throw "git exit $rc : $($GitArgs -join ' ')" }
    return $output
}
function Get-Pinned([string]$name,[string]$url,[string]$pin) {
    $path=Join-Path $deps ($name+'-'+$pin.Substring(0,12))
    try {
        if (Test-Path -LiteralPath $path) {
            $head=(@(Invoke-GitChecked @('-C',$path,'rev-parse','--verify','HEAD')) -join '').Trim()
            if ($head -ne $pin) {
                Note "$name existing HEAD=$head expected=$pin; preserving directory"
                $path=Join-Path $deps ($name+'-retry-'+[Guid]::NewGuid().ToString('N'))
            }
        }
        if (!(Test-Path -LiteralPath $path)) {
            $null=Invoke-GitChecked @('init',$path)
            $null=Invoke-GitChecked @('-C',$path,'remote','add','origin',$url)
            $null=Invoke-GitChecked @('-C',$path,'fetch','--depth=1','origin',$pin)
            $null=Invoke-GitChecked @('-C',$path,'checkout','--detach','FETCH_HEAD')
        }
        $head=(@(Invoke-GitChecked @('-C',$path,'rev-parse','--verify','HEAD')) -join '').Trim()
        if ($head -ne $pin) { throw "pin mismatch actual=$head expected=$pin" }
        $null=Invoke-GitChecked @('-C',$path,'diff','--quiet','HEAD','--')
        Note "$name ready: $path"
        return $path
    } catch { Note "$name setup failed: $_"; return '' }
}
$ds=Get-Pinned 'DirectStorage' 'https://github.com/microsoft/DirectStorage.git' '9352da00f98764ac9f2768e424dacc2cac7cd66d'
$wg=Get-Pinned 'WorkGraphs' 'https://github.com/microsoft/DirectX-Graphics-Samples.git' '68a2b1e97f71642924e74c7757ca21756ad221b5'
# Local, signed Microsoft NuGet CLI; never change machine PATH.
try {
    $nuget=Get-Command nuget.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (!$nuget) {
        $bin=Join-Path $deps 'nuget-6.12.1'
        New-Item -ItemType Directory -Path $bin -Force | Out-Null
        $exe=Join-Path $bin 'nuget.exe'
        if (!(Test-Path -LiteralPath $exe)) {
            [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
            $tmp=Join-Path $bin ('download-'+[Guid]::NewGuid().ToString('N')+'.exe')
            Invoke-WebRequest -UseBasicParsing -Uri 'https://dist.nuget.org/win-x86-commandline/v6.12.1/nuget.exe' -OutFile $tmp
            $sig=Get-AuthenticodeSignature -LiteralPath $tmp
            if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'CN=Microsoft Corporation(?:,|$)') { throw 'NuGet signature verification failed' }
            Move-Item -LiteralPath $tmp -Destination $exe
        }
        $sig=Get-AuthenticodeSignature -LiteralPath $exe
        if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'CN=Microsoft Corporation(?:,|$)') { throw 'Cached NuGet signature invalid' }
        $env:PATH=$bin+';'+$env:PATH
        Note "NuGet SHA256: $((Get-FileHash -LiteralPath $exe).Hash)"
    }
    Note 'NuGet ready'
} catch { Note "NuGet setup failed: $_" }
$python=''
try {
    function Find-Python312 {
        $launcher=Get-Command py.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($launcher) {
            $old=$ErrorActionPreference
            try {
                $ErrorActionPreference='Continue'
                $out=@(& $launcher.Source -3.12 -c "import sys,struct; assert sys.version_info[:2]==(3,12) and struct.calcsize('P')==8; print(sys.executable)" 2>$null)
                if ($LASTEXITCODE -eq 0 -and $out.Count -eq 1 -and (Test-Path -LiteralPath $out[0])) { return $out[0] }
            } finally { $ErrorActionPreference=$old }
        }
        $default=Join-Path $env:LOCALAPPDATA 'Programs\Python\Python312\python.exe'
        if (Test-Path -LiteralPath $default) { return $default }
        return ''
    }
    $py312=Find-Python312
    if (!$py312) {
        $winget=Get-Command winget.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1
        Note 'Installing Python 3.12 alongside existing Python using Windows Package Manager'
        & $winget.Source install --id Python.Python.3.12 --exact --source winget --scope user --accept-package-agreements --accept-source-agreements --disable-interactivity | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "Python install failed: $LASTEXITCODE" }
        $py312=Find-Python312
        if (!$py312) { throw 'Python 3.12 not discoverable; reopen CMD and retry' }
    }
    & $py312 -c "import sys,struct; assert sys.version_info[:2]==(3,12) and struct.calcsize('P')==8"
    if ($LASTEXITCODE -ne 0) { throw 'Expected 64-bit Python 3.12' }
    $venv=Join-Path $deps 'nvcomp-6.0.0.12-py312'
    $candidate=Join-Path $venv 'Scripts\python.exe'
    if (!(Test-Path -LiteralPath $candidate)) {
        & $py312 -m venv $venv
        if ($LASTEXITCODE -ne 0) { throw 'venv creation failed' }
    }
    & $candidate -c "import sys,struct; assert sys.version_info[:2]==(3,12) and struct.calcsize('P')==8"
    if ($LASTEXITCODE -ne 0) { throw 'Wrong venv Python version' }
    $pipLog=Join-Path $deps 'nvcomp-py312-install.log'
    $old=$ErrorActionPreference
    try {
        $ErrorActionPreference='Continue'
        & $candidate -m pip install --disable-pip-version-check --only-binary=:all: --index-url https://pypi.org/simple --extra-index-url https://pypi.nvidia.com 'nvidia-nvcomp-cu13==6.0.0.12' 'numpy==2.2.6' > $pipLog 2>&1
        $pipRc=$LASTEXITCODE
    } finally { $ErrorActionPreference=$old }
    Get-Content -LiteralPath $pipLog | Add-Content -LiteralPath $log
    if ($pipRc -ne 0) { throw "nvCOMP installation failed (exit $pipRc)" }
    $python=$candidate
    Note 'nvCOMP Python 3.12 environment ready'
} catch { Note "nvCOMP setup failed: $_" }
Note "Setup log: $log"
$arguments=@{RestoreAndBuild=$true;TimeoutSeconds=3600;SetupLog=$log;OutstandingOnly=$true}
if ($ds) {$arguments.DirectStoragePath=$ds}
if ($wg) {$arguments.WorkGraphsPath=$wg}
if ($python) {$arguments.NvcompPython=$python}
& (Join-Path $PSScriptRoot 'v23-run-suite.ps1') @arguments
