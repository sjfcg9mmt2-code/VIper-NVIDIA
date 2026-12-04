# Read-only report for an already completed, authorized runtime run.
param([string]$Log,[ValidateRange(0,1000000)][int]$MinimumDraws=1000)
$ErrorActionPreference='Stop'
if (-not $Log) {
    $latest=Get-ChildItem (Join-Path $env:LOCALAPPDATA 'victory\logs') -Filter 'victory-nvidia-*.log' -File |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $latest) {throw 'No runtime log found.'}
    $Log=$latest.FullName
}
$rows=New-Object 'System.Collections.Generic.List[object]'
$markers=[ordered]@{
    'IC175 load'='IC175 native bridge loaded'
    'Native frame requested'='native frame core flags:.*flags=15\b'
    'Native world requested'='native world core flags:.*flags=7\b'
    'Native production requested'='native production core flags:.*flags=(15|63|127)\b'
    'Stable submission buckets'='native stable submission buckets'
    'Geometry command census'='native geometry command census'
    'Upload pre-submit retry'='native upload pre-submit retry'
    'Upload pre-submit recovered'='native upload pre-submit recovered'
    'Unproven upload fence'='native upload fence unproven'
    'Indexed levels exercised'='native dependency levels indexed'
    'Bounded upload batch exercised'='native upload bounded batch'
    'Short texture retry exercised'='native incomplete texture retry'
    'Upload fail-stop encountered'='native upload fail-stop'
    'Title pacing preserved'='objective timing: title frame interval preserved'
    'Frame wait census'='objective timing census'
    'Presentation requests'='objective timing: presentation request'
    'Ownership queue evidence'='objective ownership: retirement queue'
    'Pipeline failure evidence'='objective pipeline: failure attempts'
    'Projection transitions'='objective lighting: projection or history transition'
    'Storage completion intervals'='objective completion: storage interval'
    'Eligible early heap pass'='objective assets: first eligible heap pass'
    'Superseded request skipped'='objective assets: superseded request skipped'
    'Incomplete retry decision'='objective assets: incomplete retry decision'
    'Memory pressure events'='host memory pressure:'
    'Memory metrics'='V22 memory metrics'
    'Unsupported pipeline requests'='a pipeline creation method that is not implemented'
}
$counts=@{}; foreach($k in $markers.Keys){$counts[$k]=0}
$rt='UNKNOWN'
$source='UNKNOWN'
$ansi=[regex]('\x1b\[[0-9;]*m')
$pattern=[regex]'(?<fps>\d+(?:\.\d+)?) fps, (?<ms>\d+(?:\.\d+)?) ms/frame .*?, (?<draws>\d+) draws/frame, dropped (?<dropped>\d+).*?(?<indirect>\d+) indirect \((?<rtomit>\d+) of all these left out on purpose: ray-tracing passes without the structure builder\).*?\b(?<waiting>\d+) waiting'
$culture=[Globalization.CultureInfo]::InvariantCulture
foreach($raw in [IO.File]::ReadLines((Resolve-Path -LiteralPath $Log).Path)){
    $line=$ansi.Replace($raw,'')
    foreach($k in $markers.Keys){if($line -match $markers[$k]){$counts[$k]++}}
    if($line.StartsWith('# console=')){
        if($line -match '\bVICTORY_BVH_BUILDER=([01])\b'){$rt=if($Matches[1] -eq '0'){'OFF'}else{'REQUESTED - output unverified'}}
        if($line -match '\bVICTORY_V11_SOURCE=([0-9a-f]+)'){$source=$Matches[1]}
    }
    $m=$pattern.Match($line)
    if($m.Success -and [int]$m.Groups['draws'].Value -ge $MinimumDraws){
        $rows.Add([pscustomobject]@{
            FPS=[double]::Parse($m.Groups['fps'].Value,$culture)
            FrameMs=[double]::Parse($m.Groups['ms'].Value,$culture)
            Draws=[int]$m.Groups['draws'].Value
            MissingPipeline=[int]$m.Groups['dropped'].Value
            OmittedRT=[int]$m.Groups['rtomit'].Value
            Waiting=[int]$m.Groups['waiting'].Value
        })
    }
}
Write-Host "Log: $Log"
Write-Host "Source: $source"
Write-Host "RT: $rt"
foreach($k in $markers.Keys){Write-Host ("{0}: {1}" -f $k,$counts[$k])}
if($rows.Count -gt 0){
    $fps=$rows|Measure-Object FPS -Average -Minimum -Maximum
    $ms=$rows|Measure-Object FrameMs -Average -Maximum
    $passed=@($rows|Where-Object {$_.FrameMs -le 33.33}).Count
    [pscustomobject]@{
        PeriodicSamples=$rows.Count
        MinimumDraws=$MinimumDraws
        MeanSampleFPS=[math]::Round($fps.Average,2)
        MinSampleFPS=$fps.Minimum
        MaxSampleFPS=$fps.Maximum
        MeanSampleFrameMs=[math]::Round($ms.Average,2)
        MaxSampleFrameMs=$ms.Maximum
        SamplesWithinBudget=$passed
        PeakWaiting=($rows|Measure-Object Waiting -Maximum).Maximum
        LastWaiting=$rows[$rows.Count-1].Waiting
        LastMissingPipeline=$rows[$rows.Count-1].MissingPipeline
        LastOmittedRT=$rows[$rows.Count-1].OmittedRT
    }|Format-List
}else{Write-Host 'No matching periodic gameplay samples; inspect log or lower MinimumDraws.'}
Write-Host 'Markers count log lines, not unique operations; some counters are emitted only at powers of two.'
Write-Host 'Periodic samples are not individual-frame percentiles or display FPS. RT request/zero omissions do not prove native RT. Visual readiness requires capture.'
