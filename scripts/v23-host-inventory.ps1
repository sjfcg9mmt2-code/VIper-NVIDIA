[CmdletBinding()]
param([string]$OutputPath = (Join-Path $PSScriptRoot '..\v23-host-inventory.json'))
$ErrorActionPreference = 'Stop'
$tools = @('git','cargo','rustc','cl','msbuild','dxc','vulkaninfo','nvidia-smi','nsys','ncu','WinPixGpuCapturer')
$found = foreach ($name in $tools) {
    $cmd = Get-Command $name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    [ordered]@{ name = $name; onPath = [bool]$cmd }
}
$os = Get-CimInstance Win32_OperatingSystem
$cpu = @(Get-CimInstance Win32_Processor | Select-Object Name,NumberOfCores,NumberOfLogicalProcessors)
$gpu = @(Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion)
$report = [ordered]@{
    schema = 1
    utc = [DateTime]::UtcNow.ToString('o')
    os = $os.Caption
    osVersion = $os.Version
    physicalMemoryKiB = [uint64]$os.TotalVisibleMemorySize
    cpu = $cpu
    gpu = $gpu
    tools = @($found)
    publicGdkEnvironmentPresent = [bool]$env:GameDK
    note = 'PATH visibility is not installation or capability proof. No SDK files examined or executed.'
}
$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $OutputPath -Encoding UTF8
Write-Host "Inventory saved: $OutputPath"
