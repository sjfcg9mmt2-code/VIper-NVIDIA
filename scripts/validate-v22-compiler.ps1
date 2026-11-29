# Standalone V22 compiler smoke test. No game, SDK installation or renderer changes.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Dxc,
    [string]$OutputDirectory = (Join-Path $env:LOCALAPPDATA 'victory\v22-validation'),
    [switch]$InventoryOnly
)
$ErrorActionPreference = 'Stop'
$compiler = (Resolve-Path -LiteralPath $Dxc).Path
if ([IO.Path]::GetFileName($compiler) -ine 'dxc.exe') { throw 'Specify a dxc.exe path.' }
$signature = Get-AuthenticodeSignature -LiteralPath $compiler
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?:^|,\s*)O=Microsoft Corporation(?:,|$)') {
    throw "Compiler signature not verified as Microsoft: $($signature.Status)"
}
$run = Join-Path $OutputDirectory ([DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss-fff') + '-' + [Guid]::NewGuid().ToString('N').Substring(0,8))
New-Item -ItemType Directory -Path $run -Force | Out-Null
$info = [ordered]@{
    compiler = $compiler
    version = (Get-Item -LiteralPath $compiler).VersionInfo.FileVersion
    sha256 = (Get-FileHash -LiteralPath $compiler -Algorithm SHA256).Hash
    signer = $signature.SignerCertificate.Subject
    inventoryOnly = [bool]$InventoryOnly
    cases = @()
}
$info | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $run 'report.json') -Encoding UTF8
if ($InventoryOnly) { Write-Host "Inventory: $run"; return }
# Only use an official public compiler or a compiler you are authorised to use.
$cases = @(
    @{ Name='arithmetic'; Source='RWStructuredBuffer<uint> output : register(u0); [numthreads(32,1,1)] void main(uint3 id : SV_DispatchThreadID) { uint n=id.x; output[n]=(n*17u+3u)^0x1234u; }' },
    @{ Name='wave'; Source='RWStructuredBuffer<uint> output : register(u0); [numthreads(64,1,1)] void main(uint3 id : SV_DispatchThreadID) { output[id.x]=WaveActiveSum(1u); }' },
    @{ Name='texture'; Source='Texture2D<float4> inputTex : register(t0); RWTexture2D<float4> outputTex : register(u0); [numthreads(8,8,1)] void main(uint3 id : SV_DispatchThreadID) { outputTex[id.xy]=inputTex.Load(int3(id.xy,0)); }' },
    @{ Name='groupsync'; Source='groupshared uint scratch[32]; RWStructuredBuffer<uint> output : register(u0); [numthreads(32,1,1)] void main(uint3 id : SV_GroupThreadID) { scratch[id.x]=id.x; GroupMemoryBarrierWithGroupSync(); output[id.x]=scratch[31u-id.x]; }' }
)
foreach ($case in $cases) {
    $src = Join-Path $run ($case.Name + '.hlsl')
    Set-Content -LiteralPath $src -Value $case.Source -Encoding ASCII
    $attempts = @()
    foreach ($i in 1,2) {
        $obj = Join-Path $run ($case.Name + '-' + $i + '.dxil')
        $log = Join-Path $run ($case.Name + '-' + $i + '.log')
        $old = $ErrorActionPreference
        try {
            $ErrorActionPreference = 'Continue'
            & $compiler '-T' 'cs_6_0' '-E' 'main' '-O3' '-Fo' $obj $src 2>&1 | Out-File -LiteralPath $log -Encoding UTF8
            $exit = $LASTEXITCODE
        } finally { $ErrorActionPreference = $old }
        $exists = Test-Path -LiteralPath $obj -PathType Leaf
        $hash = if ($exists) { (Get-FileHash -LiteralPath $obj -Algorithm SHA256).Hash } else { $null }
        $attempts += [ordered]@{exitCode=$exit; outputExists=$exists; sha256=$hash}
    }
    $ok = ($attempts[0].exitCode -eq 0 -and $attempts[1].exitCode -eq 0 -and $attempts[0].outputExists -and $attempts[1].outputExists)
    $same = $ok -and ($attempts[0].sha256 -eq $attempts[1].sha256)
    $info.cases += [ordered]@{name=$case.Name; compiled=$ok; byteReproducible=$same; attempts=$attempts}
    Write-Host "$($case.Name): compiled=$ok reproducible=$same"
    $info | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $run 'report.json') -Encoding UTF8
}
Write-Host "Report: $run\report.json"
if (@($info.cases | Where-Object { -not $_.compiled }).Count -gt 0) { exit 1 }
