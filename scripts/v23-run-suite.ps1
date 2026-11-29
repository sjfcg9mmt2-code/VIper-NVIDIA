[CmdletBinding()]
param(
    [string]$D3D12MAPath,
    [string]$DirectStoragePath,
    [string]$WorkGraphsPath,
    [string]$NvcompPython,
    [string]$DxcPath,
    [string]$VulkanInfoPath,
    [switch]$RestoreAndBuild,
    [string]$SetupLog,
    [switch]$OutstandingOnly,
    [switch]$DirectStorageDiagnostic,
    [ValidateRange(60,7200)][int]$TimeoutSeconds=900
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$run=Join-Path $env:TEMP ('viper-v23-suite-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
Write-Host "SUITE REPORT: $run"
if ($SetupLog -and (Test-Path -LiteralPath $SetupLog)) { Copy-Item -LiteralPath $SetupLog -Destination (Join-Path $run "setup.log") }
$results=New-Object 'System.Collections.Generic.List[object]'
$psExe=Join-Path $PSHOME 'powershell.exe'
if (!(Test-Path -LiteralPath $psExe)) { throw 'Use Windows PowerShell 5.1.' }
function Save-Results {
    [ordered]@{schema=1;commit=$script:commit;runDirectory=$run;results=@($results.ToArray());note='Completed means process exited successfully, not a measured improvement. Read raw logs; capability skips may occur within a completed step.'} | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $run 'suite.json') -Encoding UTF8
}
function Quote-PS([string]$s) { return "'"+$s.Replace("'","''")+"'" }
function Step([string]$Name,[string]$Command,[string]$SkipReason='') {
    if ($SkipReason) {
        $results.Add([ordered]@{name=$Name;status='skipped';reason=$SkipReason})
        Write-Host "[SKIP] $Name : $SkipReason"; Save-Results; return
    }
    $stdout=Join-Path $run ($Name+'.log')
    $stderr=Join-Path $run ($Name+'.stderr.log')
    $wrapped='$ErrorActionPreference = "Stop"; try { '+$Command+'; if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; exit 0 } catch { Write-Error $_ -ErrorAction Continue; exit 1 }'
    $encoded=[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($wrapped))
    $sw=[Diagnostics.Stopwatch]::StartNew()
    try {
        $p=Start-Process -FilePath $psExe -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand',$encoded) -WorkingDirectory $root -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
        $null=$p.Handle # retain process handle before exit for Windows PowerShell
        if (!$p.WaitForExit($TimeoutSeconds*1000)) {
            & taskkill.exe /PID $p.Id /T /F | Out-Null
            $status='timeout';$rc=$null
        } else { $p.WaitForExit();$rc=$p.ExitCode;$status=if($null -eq $rc){'unknown_exit'}elseif($rc -eq 0){'completed'}else{'failed'} }
        $sw.Stop()
        $results.Add([ordered]@{name=$Name;status=$status;exitCode=$rc;seconds=$sw.Elapsed.TotalSeconds;stdout=$stdout;stderr=$stderr})
        Write-Host "[$status] $Name"
    } catch {
        $results.Add([ordered]@{name=$Name;status='failed';reason=$_.Exception.Message})
        Write-Host "[failed] $Name : $_"
    }
    Save-Results
}
$script:commit='unknown'
try {
    $gitOutput=@(& git.exe -C $root rev-parse --verify HEAD)
    $gitRc=$LASTEXITCODE
    $hash=($gitOutput -join '').Trim()
    if ($gitRc -eq 0 -and $hash.Length -eq 40 -and $hash -notmatch '[^0-9a-fA-F]') {
        $script:commit=$hash
    }
} catch {
    Write-Warning 'Git provenance unavailable; continuing.'
}
Write-Host "Source commit: $script:commit"
$hasCl=[bool](Get-Command cl.exe -CommandType Application -ErrorAction SilentlyContinue)
$hasDxc=[bool]($DxcPath -or (Get-Command dxc.exe -CommandType Application -ErrorAction SilentlyContinue))
$hasVk=[bool]($VulkanInfoPath -or (Get-Command vulkaninfo.exe -CommandType Application -ErrorAction SilentlyContinue))
$noCl=if($hasCl){''}else{'x64 VS compiler not on PATH'}
$buildSwitch=if($RestoreAndBuild){' -RestoreAndBuild'}else{''}
Step 'inventory' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-host-inventory.ps1'))+" -OutputPath "+(Quote-PS (Join-Path $run 'inventory.json')))
if (!$OutstandingOnly) {
Step 'native-allocation' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-native-bench.cmd'))+" --allocation") $noCl
Step 'native-transfer' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-native-bench.cmd'))+" --transfer") $noCl
Step 'resident-compute' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-compute-bench.cmd'))) $noCl
$shaderSkip=if(!$hasCl){$noCl}elseif(!$hasDxc){'DXC not available'}else{''}
$dxcArg=if($DxcPath){' -DxcPath '+(Quote-PS $DxcPath)}else{''}
Step 'shader-pipeline' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-shader-bench.ps1'))+$dxcArg) $shaderSkip
$maSkip=if(!$hasCl){$noCl}elseif(!$D3D12MAPath){'No approved D3D12MA checkout supplied'}else{''}
Step 'd3d12ma' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-d3d12ma-bench.cmd'))+" "+(Quote-PS $D3D12MAPath)) $maSkip
}
$dsDiagnosticArg=if($DirectStorageDiagnostic){' -Diagnostic'}else{''}
Step 'directstorage' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-dstorage-bench.ps1'))+" -Checkout "+(Quote-PS $DirectStoragePath)+$buildSwitch+$dsDiagnosticArg) $(if(!$DirectStoragePath){'No approved DirectStorage checkout supplied'}else{''})
Step 'nvcomp' ("& "+(Quote-PS $NvcompPython)+" "+(Quote-PS (Join-Path $root 'tools\v23-nvcomp-bench\bench.py'))) $(if(!$NvcompPython){'No approved nvCOMP Python environment supplied'}else{''})
Step 'workgraphs' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-workgraphs-smoke.ps1'))+" -Checkout "+(Quote-PS $WorkGraphsPath)+$buildSwitch) $(if(!$WorkGraphsPath){'No approved Work Graphs checkout supplied'}else{''})
if (!$OutstandingOnly) {
$vkArg=if($VulkanInfoPath){' -VulkanInfoPath '+(Quote-PS $VulkanInfoPath)}else{''}
Step 'vulkan-inventory' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-vulkan-inventory.ps1'))+" -OutputDirectory "+(Quote-PS (Join-Path $run 'vulkan'))+$vkArg) $(if(!$hasVk){'vulkaninfo unavailable'}else{''})
}
# Collect small nested reports without copying generated binaries or corpora.
foreach ($name in @('shader-pipeline','directstorage','workgraphs')) {
    $outer=Join-Path $run ($name+'.log')
    if (!(Test-Path -LiteralPath $outer)) { continue }
    $line=Get-Content -LiteralPath $outer | Where-Object { $_ -match '^Report directory: ' } | Select-Object -First 1
    if (!$line) { continue }
    $nested=$line.Substring(18).Trim()
    if (!(Test-Path -LiteralPath $nested -PathType Container)) { continue }
    $dest=Join-Path $run ($name+'-details')
    New-Item -ItemType Directory -Path $dest -Force | Out-Null
    Get-ChildItem -LiteralPath $nested -File | Where-Object { $_.Extension -in @('.json','.log','.txt') -and $_.Length -lt 20MB } | Copy-Item -Destination $dest
}
Save-Results
$zip=$run+'.zip'
Compress-Archive -Path (Join-Path $run '*') -DestinationPath $zip
Write-Host "UPLOAD THIS REPORT: $zip"
$results | ForEach-Object { Write-Host ($_.name+' : '+$_.status) }
if (@($results | Where-Object {$_.status -in @('failed','timeout','unknown_exit')}).Count -gt 0) { exit 1 }
