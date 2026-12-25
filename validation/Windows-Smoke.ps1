# Optional manual smoke test. Runs only the native lpm.exe path you explicitly pass.
# Creates an isolated catalog. Never opens an existing catalog, starts a scanned program,
# or transmits data. Leaves the generated scratch folder and a local summary for inspection.
param([Parameter(Mandatory=$true)][ValidateScript({Test-Path -LiteralPath $_ -PathType Leaf})][string]$Lpm)
$ErrorActionPreference='Stop'
$binary=(Get-Item -LiteralPath $Lpm).FullName
$report=[ordered]@{format=1;platform='Windows';cli_sha256=(Get-FileHash -Algorithm SHA256 -LiteralPath $binary).Hash;steps=@();passed=$false}
$base=Join-Path ([IO.Path]::GetTempPath()) ('Pandian-M0-Smoke-'+[Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($base)
$data=Join-Path $base 'test-catalog'
[void][IO.Directory]::CreateDirectory($data)
function Invoke-Step([string]$label,[string[]]$argv,[int]$expected=0){
 $stdout=& $binary --data-dir $data --json @argv
 $exit=$LASTEXITCODE
 $obj=($stdout -join "`n")|ConvertFrom-Json
 $ok=($exit -eq $expected)
 $script:report.steps+=@([ordered]@{step=$label;exit_code=$exit;expected=$expected;passed=$ok})
 if(!$ok){throw ('Unexpected result at '+$label)}
 return $obj.data
}
try{
 [void](Invoke-Step -label 'explicit_init' -argv @('init'))
 [void](Invoke-Step -label 'health' -argv @('health'))
 $found=Invoke-Step -label 'empty_search' -argv @('search')
 if($found.total_assets -ne 0){throw 'New catalog was not empty'}
 $backup=Invoke-Step -label 'catalog_snapshot' -argv @('backup','create','--catalog')
 $pv=Invoke-Step -label 'preview_isolated' -argv @('restore','preview',$backup.backup_id,'--isolated-trial')
 $result=Invoke-Step -label 'apply_isolated' -argv @('restore','apply',$pv.confirm_token)
 if(!$result.verified -or $result.replaces_active_catalog){throw 'Isolated trial result did not match contract'}
 [void](Invoke-Step -label 'reject_replay' -argv @('restore','apply',$pv.confirm_token) -expected 5)
 [void](Invoke-Step -label 'journal' -argv @('journal','list'))
 $report.passed=$true
}finally{
 # Report deliberately excludes paths, user/hostnames, effective tokens and full command output.
 $path=Join-Path $base 'smoke-result.json'
 $report|ConvertTo-Json -Depth 4|Out-File -LiteralPath $path -Encoding utf8
 Write-Host ('Local report: '+$path)
}
