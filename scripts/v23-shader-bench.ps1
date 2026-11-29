[CmdletBinding()]
param([string]$DxcPath)
$ErrorActionPreference = 'Stop'
if (!$DxcPath) { $DxcPath = (Get-Command dxc.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source }
$dxc = (Resolve-Path -LiteralPath $DxcPath).Path
$cl = (Get-Command cl.exe -CommandType Application -ErrorAction Stop).Source
$src = Join-Path $PSScriptRoot '..\tools\v23-shader-bench'
$hlsl = (Resolve-Path -LiteralPath (Join-Path $src 'synthetic.hlsl')).Path
$cpp = (Resolve-Path -LiteralPath (Join-Path $src 'main.cpp')).Path
$run = Join-Path $env:TEMP ('viper-v23-shader-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
Write-Host "Report directory: $run"
$meta = [ordered]@{
    dxcSha256 = (Get-FileHash -LiteralPath $dxc -Algorithm SHA256).Hash
    dxcFileVersion = (Get-Item -LiteralPath $dxc).VersionInfo.FileVersion
    hlslSha256 = (Get-FileHash -LiteralPath $hlsl -Algorithm SHA256).Hash
    gpu = @(Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion)
    compilerArguments = '-T cs_6_0 -E main -O3 -WX'
}
$meta | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $run 'metadata.json') -Encoding UTF8
Push-Location $run
try {
    $samples = @()
    for ($i=0; $i -lt 7; $i++) {
        $out = Join-Path $run ("synthetic-{0}.dxil" -f $i)
        $sw = [Diagnostics.Stopwatch]::StartNew()
        & $dxc -T cs_6_0 -E main -O3 -WX -Fo $out $hlsl
        $rc = $LASTEXITCODE
        $sw.Stop()
        if ($rc -ne 0 -or !(Test-Path -LiteralPath $out)) { throw "DXC failed: $rc" }
        $samples += [ordered]@{iteration=$i;warmup=($i -lt 2);elapsedMs=$sw.Elapsed.TotalMilliseconds;sha256=(Get-FileHash -LiteralPath $out -Algorithm SHA256).Hash}
    }
    $samples | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $run 'compile.json') -Encoding UTF8
    $hashes = @($samples | ForEach-Object { $_.sha256 } | Select-Object -Unique)
    if ($hashes.Count -ne 1) { throw 'Repeated standard DXIL output differs; investigate compiler determinism.' }
    & $cl /nologo /std:c++17 /EHsc /O2 $cpp /Fe:shader-bench.exe /link d3d12.lib dxgi.lib
    if ($LASTEXITCODE -ne 0) { throw 'C++ build failed.' }
    & (Join-Path $run 'shader-bench.exe') (Join-Path $run 'synthetic-6.dxil') > (Join-Path $run 'pipeline.log')
    $rc = $LASTEXITCODE
    Get-Content -LiteralPath (Join-Path $run 'pipeline.log')
    if ($rc -ne 0) { throw "Pipeline benchmark failed: $rc" }
} finally { Pop-Location }
Write-Host "Reports: $run"
