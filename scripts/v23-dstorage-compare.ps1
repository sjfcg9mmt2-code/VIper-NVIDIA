$ErrorActionPreference='Stop'
$deps=Join-Path $env:LOCALAPPDATA 'VIper-v23-public-deps'
$pkg=Join-Path $deps 'factory-packages\Microsoft.Direct3D.DirectStorage.1.3.0'
$run=Join-Path $env:TEMP ('viper-dstorage-compare-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
$report=Join-Path $run 'report.txt'
Push-Location $run
try {
 $header=Get-ChildItem -LiteralPath $pkg -Recurse -Filter dstorage.h | Select-Object -First 1
 if(!$header){throw 'Stable package header missing'}
 Copy-Item -Path (Join-Path $pkg 'native\bin\x64\*.dll') -Destination $run
 Get-ChildItem -Filter *.dll | Get-FileHash | Format-List | Out-File $report
 $src=(Resolve-Path (Join-Path $PSScriptRoot '..\tools\v23-dstorage-compare\main.cpp')).Path
 $cl=(Get-Command cl.exe -CommandType Application | Select-Object -First 1).Source
 $ErrorActionPreference='Continue'
 & $cl /nologo /std:c++17 /EHsc /O2 ('/I'+$header.DirectoryName) $src /Fe:compare.exe /link d3d12.lib dxgi.lib ole32.lib > build.txt 2>&1
 $rc=$LASTEXITCODE
 Get-Content build.txt | Add-Content $report
 if($rc -ne 0){throw "build failed $rc"}
 foreach($case in @('256 32 win32','256 32 storage','128 32 storage','512 32 storage','1024 32 storage','256 8 storage','256 64 storage','256 32 gdeflate-cpu','256 32 gdeflate-auto')){
  $name=$case.Replace(' ','-')
  Write-Host "Testing $case"
  Add-Content $report "--- $case"
  try {
   $p=Start-Process -FilePath (Join-Path $run 'compare.exe') -ArgumentList $case -WorkingDirectory $run -RedirectStandardOutput "$name.out.txt" -RedirectStandardError "$name.err.txt" -PassThru
   $null=$p.Handle
   if(!$p.WaitForExit(180000)){Stop-Process -Id $p.Id -Force;throw 'process timeout'}
   $p.WaitForExit()
   Get-Content "$name.out.txt","$name.err.txt" | Add-Content $report
   Add-Content $report "exit=$($p.ExitCode)"
  }catch{$_ | Out-String | Add-Content $report}
 }
} catch { $_ | Out-String | Add-Content $report }
finally {Pop-Location;Get-Content $report;Write-Host "UPLOAD: $report"}
