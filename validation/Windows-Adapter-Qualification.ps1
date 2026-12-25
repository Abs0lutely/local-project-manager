#Requires -Version 5.1
[CmdletBinding()]
param([Parameter(Mandatory=$true)][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$ExpectedManifestSha256,
      [switch]$ConfirmDisposableVm)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if(-not $ConfirmDisposableVm){throw 'Use only a disposable Windows 11 x64 VM and pass -ConfirmDisposableVm.'}
function Plain([string]$s){
  $p=Get-Item -LiteralPath $s
  if($p.FullName -notmatch '^[A-Za-z]:\\'){throw 'Local fixed NTFS required.'}
  $di=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($p.FullName))
  if($di.DriveType -ne [IO.DriveType]::Fixed -or $di.DriveFormat -ine 'NTFS'){throw 'Fixed NTFS required.'}
  if($p -is [IO.FileInfo]){
    if($p.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Linked file refused.'};$p=$p.Directory
  }
  while($null -ne $p){if($p.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Linked path refused.'};$p=$p.Parent}
}
if([Environment]::OSVersion.Version.Build -lt 22621 -or -not [Environment]::Is64BitOperatingSystem){throw 'Needs Windows 11 build 22621+ x64.'}
$homeDir=$PSScriptRoot
$manifest=Join-Path $homeDir 'qualification.json'
Plain $manifest
if((Get-FileHash -Algorithm SHA256 -LiteralPath $manifest).Hash -ine $ExpectedManifestSha256){throw 'Manifest does not match the separately supplied digest.'}
$m=Get-Content -Raw -LiteralPath $manifest -Encoding UTF8 | ConvertFrom-Json
$allow=@('os-unit.exe','os-sandbox.exe','credential-policy.exe','schema-upgrade.exe','core-faults.exe','lpm-v1.exe','lpm-next.exe')
$names=@($m.tools.psobject.Properties.Name)
if($names.Count -ne $allow.Count){throw 'Unexpected runner manifest.'}
foreach($n in $allow){
 if($n -notin $names){throw 'Missing runner.'};$path=Join-Path $homeDir $n;Plain $path
 if((Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash -ine $m.tools.$n){throw 'Runner hash mismatch.'}
}
$tmp=[IO.Path]::GetTempPath();Plain $tmp
$root=Join-Path $tmp ('pandian-m0-adapter-fixture-'+[guid]::NewGuid().ToString('N'))
if(Test-Path -LiteralPath $root){throw 'Unexpected pre-existing test root.'}
[void][IO.Directory]::CreateDirectory($root)
[IO.File]::WriteAllText((Join-Path $root 'fixture.txt'),'Synthetic disposable data only.')
$t=Join-Path $root 'tmp';$db=Join-Path $root 'catalog'
[void][IO.Directory]::CreateDirectory($t);[void][IO.Directory]::CreateDirectory($db)
$results=New-Object 'System.Collections.Generic.List[object]';$seq=0
function Run([string]$tool,[string[]]$argv,[string]$label,[bool]$isTest){
 if($tool -notin $allow){throw 'Unexpected runner.'};$script:seq++
 $st=[Diagnostics.ProcessStartInfo]::new()
 $st.FileName=Join-Path $homeDir $tool;$st.UseShellExecute=$false;$st.CreateNoWindow=$true
 $st.WorkingDirectory=$root
 # Arguments below are fixed identifiers/options; only the freshly created data dir can contain spaces.
 $st.Arguments=(($argv|ForEach-Object{if($_.Contains('"')){throw 'Invalid argument.'};'"'+$_+'"'}) -join ' ')
 $st.EnvironmentVariables['TEMP']=$t;$st.EnvironmentVariables['TMP']=$t;$st.EnvironmentVariables['LPM_DATA_DIR']=$db
 $st.RedirectStandardOutput=$true;$st.RedirectStandardError=$true
 $p=[Diagnostics.Process]::Start($st)
 try{
  $o=$p.StandardOutput.ReadToEndAsync();$e=$p.StandardError.ReadToEndAsync()
  if(-not $p.WaitForExit(45000)){if(-not $p.HasExited){$p.Kill();$p.WaitForExit()};throw 'Fixture timed out.'}
  $output=$o.Result;[void]$e.Result
  if($p.ExitCode -ne 0){throw ('Synthetic runner returned '+$p.ExitCode)}
  if($isTest){
    if($output -notmatch 'test result: ok\. 1 passed; 0 failed;'){throw 'Exact test was missing or did not run exactly once.'}
  }else{
    $j=$output|ConvertFrom-Json;if($j.ok -ne $true -or $j.api_version -ne '1.0'){throw 'Missing success envelope.'}
    return $j.data
  }
 }finally{$p.Dispose()}
}
function Case([string]$label,[scriptblock]$body){
 try{& $body;$results.Add([pscustomobject]@{case=$label;status='pass'})}
 catch{$results.Add([pscustomobject]@{case=$label;status='fail';detail='Check in disposable VM; raw output not exported.'})}
}
$cases=@(
 @('os-unit.exe','shortcut::parse_system_created_local_fixture_without_starting_it'),
 @('os-unit.exe','fingerprint::tests::owned_fixture_os_observes_commandline_distinct_arguments'),
 @('os-unit.exe','registry::tests::missing_inaccessible_and_partial_views_keep_other_evidence'),
 @('os-unit.exe','registry::tests::equal_names_across_views_are_distinct_evidence_not_merged'),
 @('credential-policy.exe','per_slot_write_read_overwrite_remove_and_missing_are_independent'),
 @('credential-policy.exe','malformed_backend_buffers_are_never_given_to_consumer_or_reported'),
 @('os-sandbox.exe','actual_win32_identity_long_path_and_hard_link'),
 @('os-sandbox.exe','actual_win32_junction_leaf_and_ancestor_contract'),
 @('os-sandbox.exe','actual_win32_reads_only_own_inert_shell_link'),
 @('os-sandbox.exe','actual_win32_owns_job_child_only'),
 @('schema-upgrade.exe','v1_catalog_upgrades_and_preserves_wal_assets'),
 @('schema-upgrade.exe','future_or_invalid_is_never_migrated'),
 @('schema-upgrade.exe','blocked_backup_aborts_without_schema_changes'),
 @('core-faults.exe','migration::tests::fault_after_ddl_rolls_back'),
 @('core-faults.exe','migration::tests::backup_changed_after_ddl_aborts_before_commit'),
 @('schema-upgrade.exe','concurrent_upgrade_is_idempotent')
)
foreach($pair in $cases){
 $bin=$pair[0];$id=$pair[1];Case $id {$null=Run $bin @('--exact',$id) $id $true}
}
Case 'two-real-cli-builds-create-old-then-upgrade' {
 $null=Run 'lpm-v1.exe' @('--json','--data-dir',$db,'init') 'old-init' $false
 $null=Run 'lpm-next.exe' @('--json','--data-dir',$db,'upgrade','--confirm') 'upgrade' $false
 $null=Run 'lpm-next.exe' @('--json','--data-dir',$db,'upgrade','--confirm') 'repeat' $false
 $h=Run 'lpm-next.exe' @('--json','--data-dir',$db,'health') 'health' $false
 if($h.quick_check -ne 'ok' -or $h.schema_version -ne 2){throw 'Schema v2 health not verified.'}
}
foreach($n in @('real-registry-four-views','real-CredMan-persistence','interactive-focus-WebView2-DPI')){
 $results.Add([pscustomobject]@{case=$n;status='not_run';detail='A controlled OS account or interactive desktop operator is required.'})
}
$file=Join-Path $root 'qualification-report.json'
[pscustomobject]@{schema=1;os_build=[Environment]::OSVersion.Version.Build;manifest=$ExpectedManifestSha256;results=$results.ToArray()}|ConvertTo-Json -Depth 5|Set-Content -LiteralPath $file -Encoding UTF8
Write-Output ('Report: '+$file)
if(@($results|Where-Object {$_.status -eq 'fail'}).Count -gt 0){exit 1}
