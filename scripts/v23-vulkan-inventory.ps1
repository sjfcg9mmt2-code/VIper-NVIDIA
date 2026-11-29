[CmdletBinding()]
param([string]$VulkanInfoPath,[Parameter(Mandatory=$true)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if (!$VulkanInfoPath) { $VulkanInfoPath=(Get-Command vulkaninfo.exe -CommandType Application -ErrorAction Stop).Source }
$exe=(Resolve-Path -LiteralPath $VulkanInfoPath).Path
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
$summary=Join-Path $OutputDirectory 'vulkan-summary.txt'
$full=Join-Path $OutputDirectory 'vulkan-full.txt'
& $exe --summary > $summary
if ($LASTEXITCODE -ne 0) { throw 'vulkaninfo summary failed.' }
& $exe > $full
if ($LASTEXITCODE -ne 0) { throw 'vulkaninfo full query failed.' }
Get-Content -LiteralPath $summary
$lines=Get-Content -LiteralPath $full
$names=@('VK_EXT_device_generated_commands','VK_NV_device_generated_commands','VK_KHR_synchronization2','VK_KHR_timeline_semaphore','VK_EXT_descriptor_indexing','VK_EXT_memory_budget','VK_KHR_buffer_device_address','VK_EXT_mesh_shader','VK_KHR_acceleration_structure','VK_KHR_ray_tracing_pipeline')
$matchesFound=@(foreach ($name in $names) {
    $pattern='^\s*'+[regex]::Escape($name)+'\s*:'
    [ordered]@{extension=$name;listedAnywhere=[bool]($lines -match $pattern)}
})
[ordered]@{status='inventory_only';toolSha256=(Get-FileHash -LiteralPath $exe).Hash;extensionInventory=$matchesFound;note='Listing anywhere is not per-device feature enablement. Inspect GPU sections, feature bits, API version and queue support in raw report. No Vulkan workload executed.'} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $OutputDirectory 'vulkan-inventory.json') -Encoding UTF8
