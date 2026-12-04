# Read-only correlation of runtime evidence. No title data read or modified.
param([Parameter(Mandatory)][string]$Log,[datetime]$From,[datetime]$To)
$ErrorActionPreference='Stop'
$ansi=[regex]'\x1b\[[0-9;]*m'
$match='objective completion: storage interval|V22 storage metrics|objective timing census|objective timing: presentation request|objective lighting: projection or history transition|objective pipeline: failure attempts|host memory pressure:|first coprocessor command of this kind'
foreach($raw in [IO.File]::ReadLines((Resolve-Path -LiteralPath $Log).Path)){
    $line=$ansi.Replace($raw,'')
    if($line.StartsWith('# console=')){Write-Output $line;continue}
    if($line -notmatch $match){continue}
    if($line -notmatch '^(?<time>\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d+Z)'){continue}
    $t=[DateTimeOffset]::Parse($Matches.time,[Globalization.CultureInfo]::InvariantCulture).LocalDateTime
    if($PSBoundParameters.ContainsKey('From') -and $t -lt $From){continue}
    if($PSBoundParameters.ContainsKey('To') -and $t -gt $To){continue}
    Write-Output ("{0:HH:mm:ss.fff} local | {1}" -f $t,$line)
}
Write-Output 'Presentation requests and audio command types are not cinematic state. Missing completion markers are not proof of success. Screenshot timestamps must be local to this machine.'
