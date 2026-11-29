param()
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$dir = Join-Path (Get-Location) ('V20-validation-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Path $dir | Out-Null
$steps = @(
    @{name='check'; args=@('check','--locked','--workspace')},
    @{name='targeted'; args=@('test','--locked','-p','victory-gpu','v20_')},
    @{name='workspace'; args=@('test','--locked','--workspace')},
    @{name='clippy'; args=@('clippy','--locked','--workspace','--all-targets')},
    @{name='build'; args=@('build','--release','--locked','-p','victory')}
)
$results = @()
foreach ($step in $steps) {
    $log = Join-Path $dir ($step.name + '.log')
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $arguments = $step.args
    $p = Start-Process -FilePath 'cargo' -ArgumentList $arguments -NoNewWindow -Wait -PassThru -RedirectStandardOutput $log -RedirectStandardError ($log + '.stderr')
    $sw.Stop()
    $results += [pscustomobject]@{name=$step.name; exit_code=$p.ExitCode; seconds=$sw.Elapsed.TotalSeconds; status=$(if($p.ExitCode -eq 0){'PASS'}else{'FAIL'})}
    $results | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $dir 'results.json')
    Write-Host ($step.name + ': ' + $p.ExitCode)
}
$failed = @($results | Where-Object {$_.exit_code -ne 0}).Count
Compress-Archive -Path (Join-Path $dir '*') -DestinationPath ($dir + '.zip')
if ($failed -gt 0) { exit 1 }
