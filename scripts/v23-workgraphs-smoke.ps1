[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Checkout,[switch]$RestoreAndBuild)
$ErrorActionPreference='Stop'
$pin='68a2b1e97f71642924e74c7757ca21756ad221b5'
$root=(Resolve-Path -LiteralPath $Checkout).Path
$head=& git -C $root rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $head.Trim() -ne $pin) { throw 'Source pin mismatch.' }
& git -C $root diff --quiet HEAD --
if ($LASTEXITCODE -ne 0) { throw 'Tracked source differs from pin.' }
$sample=Join-Path $root 'Samples\Desktop\D3D12HelloWorld\src\HelloWorkGraphs'
$project=Join-Path $sample 'D3D12HelloWorkGraphs.vcxproj'
if (!(Test-Path -LiteralPath $project)) { throw 'Missing project.' }
$run=Join-Path $env:TEMP ('viper-v23-workgraphs-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
Write-Host "Report directory: $run"
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $run 'UPSTREAM-LICENSE.txt')
if ($RestoreAndBuild) {
    $nuget=(Get-Command nuget.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    $msbuild=(Get-Command msbuild.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    Write-Host "MSBuild selected: $msbuild"
    & $nuget restore (Join-Path $sample 'packages.config') -PackagesDirectory (Join-Path $sample '..\packages') -Source 'https://api.nuget.org/v3/index.json' -NonInteractive
    if ($LASTEXITCODE -ne 0) { throw 'Restore failed.' }
    & $msbuild $project '/t:Rebuild' '/p:Platform=x64' '/p:Configuration=Release' '/m'
    if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }
}
$exe=Join-Path $sample 'bin\x64\Release\D3D12HelloWorkGraphs.exe'
if (!(Test-Path -LiteralPath $exe)) { throw 'Build the pinned Release x64 sample or use -RestoreAndBuild.' }
$dir=Split-Path -Parent $exe
# Upstream opens this shader by relative filename; the project did not deploy it.
$shader=Join-Path $sample 'D3D12HelloWorkGraphs.hlsl'
if (!(Test-Path -LiteralPath $shader -PathType Leaf)) { throw 'Pinned sample shader missing.' }
Copy-Item -LiteralPath $shader -Destination (Join-Path $dir 'D3D12HelloWorkGraphs.hlsl') -Force
Write-Host "Staged sample HLSL SHA256: $((Get-FileHash -LiteralPath $shader).Hash)"
$meta=[ordered]@{sourceCommit=$pin;builtThisRun=[bool]$RestoreAndBuild;exeSha256=(Get-FileHash -LiteralPath $exe).Hash;gpu=@(Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion);agility='1.618.3';dxc='1.8.2505.32'}
$meta | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $run 'metadata.json') -Encoding UTF8
$expected=@(5,18,39,68,2,4,6,8)
$results=@()
for ($i=0;$i -lt 3;$i++) {
    $stdout=Join-Path $run ("run-{0}.log" -f $i)
    $stderr=Join-Path $run ("run-{0}.stderr.log" -f $i)
    $sw=[Diagnostics.Stopwatch]::StartNew()
    $p=Start-Process -FilePath $exe -WorkingDirectory $dir -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    $null=$p.Handle
    if (!$p.WaitForExit(120000)) {
        Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
        throw "Sample timed out; possible upstream synchronization issue. Inspect $run."
    }
    $p.WaitForExit()
    $sw.Stop()
    $output=Get-Content -LiteralPath $stdout -Raw
    if ($output -match 'Device does not report support for work graphs') {
        [ordered]@{status='unsupported';exitCode=$p.ExitCode} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $run 'results.json')
        Write-Host 'Work Graphs unsupported on selected device; skipped.'
        return
    }
    if ($p.ExitCode -ne 0 -or $output -notmatch 'Execution complete') { throw "Sample failed; inspect $run." }
    $matchesFound=[regex]::Matches($output,'UAV\[(\d+)\]\s*=\s*0x([0-9a-fA-F]+)')
    if ($matchesFound.Count -ne 8) { throw 'Expected eight output records.' }
    $seen=@{}
    foreach ($m in $matchesFound) {
        $index=[int]$m.Groups[1].Value
        $value=[Convert]::ToUInt32($m.Groups[2].Value,16)
        if ($index -ge 8 -or $seen.ContainsKey($index) -or $value -ne $expected[$index]) { throw "Output mismatch at $index; inspect $run." }
        $seen[$index]=$value
    }
    $results += [ordered]@{iteration=$i;validated=$true;processElapsedMs=$sw.Elapsed.TotalMilliseconds}
}
[ordered]@{status='passed';runs=$results} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $run 'results.json') -Encoding UTF8
Write-Host "Three smoke runs validated. Reports: $run"
