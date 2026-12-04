# Read-only acceptance evidence. Never infer PASS from absent log markers.
param([Parameter(Mandatory)][string]$Log,[string]$TestLog,[string]$VisualEvidence)
$ErrorActionPreference='Stop'
$path=(Resolve-Path -LiteralPath $Log).Path
$ansi=[regex]'\x1b\[[0-9;]*m'
$pattern=[regex]'(?<fps>\d+(?:\.\d+)?) fps, (?<ms>\d+(?:\.\d+)?) ms/frame .*?, (?<draws>\d+) draws/frame, dropped (?<dropped>\d+).*?(?<indirect>\d+) indirect \((?<rtomit>\d+) of all these left out on purpose: ray-tracing passes without the structure builder\).*?\b(?<waiting>\d+) waiting'
$ci=[Globalization.CultureInfo]::InvariantCulture
$rows=New-Object 'System.Collections.Generic.List[object]'
$reasons=@{}
$counts=[ordered]@{Ownership=0;Submission=0;Assets=0;Pipelines=0;Timing=0;Lighting=0;MemoryPressure=0}
$source='UNKNOWN';$rt='UNKNOWN'
foreach($raw in [IO.File]::ReadLines($path)){
    $line=$ansi.Replace($raw,'')
    if($line.StartsWith('# console=')){
        if($line -match '\bVICTORY_V11_SOURCE=([a-f0-9]+)'){$source=$Matches[1]}
        if($line -match '\bVICTORY_BVH_BUILDER=([01])\b'){$rt=if($Matches[1] -eq '0'){'OFF'}else{'REQUESTED, NOT VERIFIED'}}
    }
    if($line -match 'objective ownership: retirement queue'){$counts.Ownership++}
    if($line -match 'native stable submission buckets'){$counts.Submission++}
    if($line -match 'objective assets:'){$counts.Assets++}
    if($line -match 'objective pipeline: failure attempts'){
        $counts.Pipelines++
        if($line -match 'reason="(?<reason>[^"]+)" total=(?<n>\d+)'){
            $key=$Matches.reason;$n=[long]$Matches.n
            if(-not $reasons.ContainsKey($key) -or $n -gt $reasons[$key]){$reasons[$key]=$n}
        }
    }
    if($line -match 'objective timing:|objective timing census'){$counts.Timing++}
    if($line -match 'objective lighting: projection'){$counts.Lighting++}
    if($line -match 'host memory pressure:'){$counts.MemoryPressure++}
    $m=$pattern.Match($line)
    if($m.Success -and [int]$m.Groups['draws'].Value -ge 1000){
        $rows.Add([pscustomobject]@{
            FPS=[double]::Parse($m.Groups['fps'].Value,$ci)
            Ms=[double]::Parse($m.Groups['ms'].Value,$ci)
            Missing=[int]$m.Groups['dropped'].Value
            OmittedRT=[int]$m.Groups['rtomit'].Value
            Waiting=[int]$m.Groups['waiting'].Value
        })
    }
}
Write-Host "Source: $source; RT: $rt"
$counts.GetEnumerator()|Format-Table Key,Value
if($reasons.Count){Write-Host 'Pipeline failure attempts (logged lower bounds)';$reasons.GetEnumerator()|Format-Table Key,Value}
if($rows.Count){
    $good=@($rows|Where-Object {$_.Ms -le (1000.0/30)}).Count
    [pscustomobject]@{
        Samples=$rows.Count
        MeanFPS=[math]::Round(($rows|Measure-Object FPS -Average).Average,2)
        MeanFrameMs=[math]::Round(($rows|Measure-Object Ms -Average).Average,2)
        WithinBudget=$good
        PeakWaiting=($rows|Measure-Object Waiting -Maximum).Maximum
        LastWaiting=$rows[$rows.Count-1].Waiting
        LastMissing=$rows[$rows.Count-1].Missing
        LastOmittedRT=$rows[$rows.Count-1].OmittedRT
        Sustained30FPS='UNVERIFIED (periodic samples, not display/individual-frame capture)'
    }|Format-List
}else{Write-Host 'No qualifying gameplay samples.'}
if($TestLog){
    $tests=Get-Content -LiteralPath $TestLog | Select-String 'test result:'
    if($tests){$tests|ForEach-Object {Write-Host $_.Line}}else{Write-Host 'No test summary found.'}
}else{Write-Host 'Regression evidence not supplied.'}
if($VisualEvidence){Write-Host "User-supplied visual evidence: $VisualEvidence"}else{Write-Host 'Visual correctness: UNVERIFIED'}
Write-Host 'Native RT integration: UNVERIFIED; a builder request or zero omissions is not proof.'
Write-Host 'Ownership: sampled retirement evidence is not complete consumer retirement proof.'
Write-Host 'Marker counts are log lines, not operation totals. No milestone is automatically accepted.'
