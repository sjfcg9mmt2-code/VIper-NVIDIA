$ErrorActionPreference='Stop'
$deps=Join-Path $env:LOCALAPPDATA 'VIper-v23-public-deps'
$run=Join-Path $env:TEMP ('viper-dstorage-factory-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
$nuget=Join-Path $deps 'nuget-6.12.1\nuget.exe'
if (!(Test-Path -LiteralPath $nuget)) {$nuget=(Get-Command nuget.exe -CommandType Application | Select-Object -First 1).Source}
$cl=(Get-Command cl.exe -CommandType Application | Select-Object -First 1).Source
$src=(Resolve-Path (Join-Path $PSScriptRoot '..\tools\v23-dstorage-factory\main.cpp')).Path
foreach ($version in @('1.3.0','1.4.0-preview2-2606.904')) {
    $out=Join-Path $run $version
    New-Item -ItemType Directory -Path $out | Out-Null
    Push-Location $out
    try {
        & $nuget install Microsoft.Direct3D.DirectStorage -Version $version -Source https://api.nuget.org/v3/index.json -OutputDirectory (Join-Path $deps 'factory-packages') -NonInteractive
        if ($LASTEXITCODE -ne 0) {throw 'Package restore failed'}
        $pkg=Join-Path $deps ('factory-packages\Microsoft.Direct3D.DirectStorage.'+$version)
        $header=Get-ChildItem -LiteralPath $pkg -Recurse -Filter dstorage.h | Select-Object -First 1
        if (!$header) {throw 'Header missing'}
        Copy-Item -Path (Join-Path $pkg 'native\bin\x64\*.dll') -Destination $out
        Get-ChildItem -Filter *.dll | Get-FileHash | Format-List | Out-File dll-hashes.txt
        $old=$ErrorActionPreference
        try {
            $ErrorActionPreference='Continue'
            & $cl /nologo /std:c++17 /EHsc /O2 ('/I'+$header.DirectoryName) $src /Fe:factory.exe /link ole32.lib > build.txt 2>&1
            $buildRc=$LASTEXITCODE
        } finally { $ErrorActionPreference=$old }
        Get-Content -LiteralPath build.txt
        if ($buildRc -ne 0) {throw "Build failed ($buildRc); see build.txt"}
        & .\factory.exe > default.txt
        $rc=$LASTEXITCODE
        Add-Content default.txt "exit=$rc"
        & .\factory.exe configured > configured.txt
        $rc=$LASTEXITCODE
        Add-Content configured.txt "exit=$rc"
        Get-Content default.txt,configured.txt
    } catch { $_ | Out-String | Set-Content failure.txt; Write-Warning "$version failed: $_" }
    finally {Pop-Location}
}
# Package text diagnostics only.
$files=@(Get-ChildItem -LiteralPath $run -Recurse -Filter *.txt)
$report=Join-Path $run 'report.txt'
foreach ($f in $files) {Add-Content $report ("--- "+$f.FullName); Get-Content -LiteralPath $f.FullName | Add-Content $report}
Write-Host "UPLOAD: $report"
