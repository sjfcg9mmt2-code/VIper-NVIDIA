[CmdletBinding()]
param(
    [string]$D3D12MAPath,
    [string]$DirectStoragePath,
    [string]$WorkGraphsPath,
    [string]$NvcompPython,
    [string]$DxcPath,
    [string]$VulkanInfoPath,
    [switch]$RestoreAndBuild,
    [ValidateRange(60,7200)][int]$TimeoutSeconds=900
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$run=Join-Path $env:TEMP ('viper-v23-suite-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
Write-Host "SUITE REPORT: $run"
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
        if (!$p.WaitForExit($TimeoutSeconds*1000)) {
            & taskkill.exe /PID $p.Id /T /F | Out-Null
            $status='timeout';$rc=$null
        } else { $p.WaitForExit();$rc=$p.ExitCode;$status=if($rc -eq 0){'completed'}else{'failed'} }
        $sw.Stop()
        $results.Add([ordered]@{name=$Name;status=$status;exitCode=$rc;seconds=$sw.Elapsed.TotalSeconds;stdout=$stdout;stderr=$stderr})
        Write-Host "[$status] $Name"
    } catch {
        $results.Add([ordered]@{name=$Name;status='failed';reason=$_.Exception.Message})
        Write-Host "[failed] $Name : $_"
    }
    Save-Results
}
$gitExe=Get-Command git.exe -CommandType Application -ErrorAction SilentlyContinue
$script:commit='unknown'
if ($gitExe) {
    $gitOutput=@(& $gitExe.Source -C $root rev-parse --verify HEAD 2> (Join-Path $run 'git.stderr.log'))
    $gitRc=$LASTEXITCODE
    $hash=($gitOutput -join '').Trim()
    if ($gitRc -eq 0 -and $hash -match '^[0-9a-fA-F]{40,64}
$hasCl=[bool](Get-Command cl.exe -CommandType Application -ErrorAction SilentlyContinue)
$hasDxc=[bool]($DxcPath -or (Get-Command dxc.exe -CommandType Application -ErrorAction SilentlyContinue))
$hasVk=[bool]($VulkanInfoPath -or (Get-Command vulkaninfo.exe -CommandType Application -ErrorAction SilentlyContinue))
$noCl=if($hasCl){''}else{'x64 VS compiler not on PATH'}
$buildSwitch=if($RestoreAndBuild){' -RestoreAndBuild'}else{''}
Step 'inventory' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-host-inventory.ps1'))+" -OutputPath "+(Quote-PS (Join-Path $run 'inventory.json')))
Step 'native-allocation' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-native-bench.cmd'))+" --allocation") $noCl
Step 'native-transfer' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-native-bench.cmd'))+" --transfer") $noCl
Step 'resident-compute' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-compute-bench.cmd'))) $noCl
$shaderSkip=if(!$hasCl){$noCl}elseif(!$hasDxc){'DXC not available'}else{''}
$dxcArg=if($DxcPath){' -DxcPath '+(Quote-PS $DxcPath)}else{''}
Step 'shader-pipeline' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-shader-bench.ps1'))+$dxcArg) $shaderSkip
$maSkip=if(!$hasCl){$noCl}elseif(!$D3D12MAPath){'No approved D3D12MA checkout supplied'}else{''}
Step 'd3d12ma' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-d3d12ma-bench.cmd'))+" "+(Quote-PS $D3D12MAPath)) $maSkip
Step 'directstorage' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-dstorage-bench.ps1'))+" -Checkout "+(Quote-PS $DirectStoragePath)+$buildSwitch) $(if(!$DirectStoragePath){'No approved DirectStorage checkout supplied'}else{''})
Step 'nvcomp' ("& "+(Quote-PS $NvcompPython)+" "+(Quote-PS (Join-Path $root 'tools\v23-nvcomp-bench\bench.py'))) $(if(!$NvcompPython){'No approved nvCOMP Python environment supplied'}else{''})
Step 'workgraphs' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-workgraphs-smoke.ps1'))+" -Checkout "+(Quote-PS $WorkGraphsPath)+$buildSwitch) $(if(!$WorkGraphsPath){'No approved Work Graphs checkout supplied'}else{''})
$vkArg=if($VulkanInfoPath){' -VulkanInfoPath '+(Quote-PS $VulkanInfoPath)}else{''}
Step 'vulkan-inventory' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-vulkan-inventory.ps1'))+" -OutputDirectory "+(Quote-PS (Join-Path $run 'vulkan'))+$vkArg) $(if(!$hasVk){'vulkaninfo unavailable'}else{''})
Save-Results
$zip=$run+'.zip'
Compress-Archive -Path (Join-Path $run '*') -DestinationPath $zip
Write-Host "UPLOAD THIS REPORT: $zip"
$results | ForEach-Object { Write-Host ($_.name+' : '+$_.status) }
if (@($results | Where-Object {$_.status -in @('failed','timeout')}).Count -gt 0) { exit 1 }
) {
        $script:commit=$hash
    } else {
        Write-Warning "Git commit identification failed (exit $gitRc). Continuing synthetic tests; see git.stderr.log."
    }
} else {
    Write-Warning 'git.exe not on PATH. Continuing synthetic tests with unknown commit.'
}
Write-Host "Source commit: $script:commit"
$hasCl=[bool](Get-Command cl.exe -CommandType Application -ErrorAction SilentlyContinue)
$hasDxc=[bool]($DxcPath -or (Get-Command dxc.exe -CommandType Application -ErrorAction SilentlyContinue))
$hasVk=[bool]($VulkanInfoPath -or (Get-Command vulkaninfo.exe -CommandType Application -ErrorAction SilentlyContinue))
$noCl=if($hasCl){''}else{'x64 VS compiler not on PATH'}
$buildSwitch=if($RestoreAndBuild){' -RestoreAndBuild'}else{''}
Step 'inventory' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-host-inventory.ps1'))+" -OutputPath "+(Quote-PS (Join-Path $run 'inventory.json')))
Step 'native-allocation' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-native-bench.cmd'))+" --allocation") $noCl
Step 'native-transfer' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-native-bench.cmd'))+" --transfer") $noCl
Step 'resident-compute' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-compute-bench.cmd'))) $noCl
$shaderSkip=if(!$hasCl){$noCl}elseif(!$hasDxc){'DXC not available'}else{''}
$dxcArg=if($DxcPath){' -DxcPath '+(Quote-PS $DxcPath)}else{''}
Step 'shader-pipeline' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-shader-bench.ps1'))+$dxcArg) $shaderSkip
$maSkip=if(!$hasCl){$noCl}elseif(!$D3D12MAPath){'No approved D3D12MA checkout supplied'}else{''}
Step 'd3d12ma' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-d3d12ma-bench.cmd'))+" "+(Quote-PS $D3D12MAPath)) $maSkip
Step 'directstorage' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-dstorage-bench.ps1'))+" -Checkout "+(Quote-PS $DirectStoragePath)+$buildSwitch) $(if(!$DirectStoragePath){'No approved DirectStorage checkout supplied'}else{''})
Step 'nvcomp' ("& "+(Quote-PS $NvcompPython)+" "+(Quote-PS (Join-Path $root 'tools\v23-nvcomp-bench\bench.py'))) $(if(!$NvcompPython){'No approved nvCOMP Python environment supplied'}else{''})
Step 'workgraphs' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-workgraphs-smoke.ps1'))+" -Checkout "+(Quote-PS $WorkGraphsPath)+$buildSwitch) $(if(!$WorkGraphsPath){'No approved Work Graphs checkout supplied'}else{''})
$vkArg=if($VulkanInfoPath){' -VulkanInfoPath '+(Quote-PS $VulkanInfoPath)}else{''}
Step 'vulkan-inventory' ("& "+(Quote-PS (Join-Path $PSScriptRoot 'v23-vulkan-inventory.ps1'))+" -OutputDirectory "+(Quote-PS (Join-Path $run 'vulkan'))+$vkArg) $(if(!$hasVk){'vulkaninfo unavailable'}else{''})
Save-Results
$zip=$run+'.zip'
Compress-Archive -Path (Join-Path $run '*') -DestinationPath $zip
Write-Host "UPLOAD THIS REPORT: $zip"
$results | ForEach-Object { Write-Host ($_.name+' : '+$_.status) }
if (@($results | Where-Object {$_.status -in @('failed','timeout')}).Count -gt 0) { exit 1 }
