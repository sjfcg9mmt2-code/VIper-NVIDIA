param()
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$repoRoot = (Get-Location).Path
$reportRoot = Join-Path (Split-Path -Parent $repoRoot) 'V20-Reports'
New-Item -ItemType Directory -Path $reportRoot -Force | Out-Null
$dir = Join-Path $reportRoot ('V20-validation-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff') + '-' + $PID)
Write-Host "Validation reports: $dir"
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
    Write-Host ('Running ' + $step.name + ' ...')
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
Write-Host ('Results archive: ' + $dir + '.zip')
if ($failed -gt 0) { exit 1 }
