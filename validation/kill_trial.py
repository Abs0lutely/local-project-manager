"""Linux SIGKILL during a real isolated trial copy. Requires ./target/debug/lpm.
Creates its own TemporaryDirectory; does not accept an existing data directory.
"""
import json, os, sqlite3, subprocess, tempfile, time, pathlib, sys
BIN=pathlib.Path(sys.argv[1] if len(sys.argv)==2 else 'target/debug/lpm').resolve(strict=True)
if sys.platform!='linux':raise SystemExit('This SIGKILL test is Linux only')
with tempfile.TemporaryDirectory(prefix='m0-trial-fault-') as tmp:
 root=pathlib.Path(tmp);cmd=[str(BIN),'--data-dir',str(root),'--json']
 def run(*args):
  out=subprocess.run([*cmd,*args],capture_output=True,timeout=90)
  data=json.loads(out.stdout);return out.returncode,data.get('data'),data.get('error')
 def good(*args):
  code,data,e=run(*args);assert code==0,e;return data
 good('init')
 with sqlite3.connect(root/'catalog.sqlite3') as c:
  c.execute("INSERT INTO assets(id,slug,display_name,kind,description,created_at,updated_at) VALUES('a','a','Before','project',zeroblob(33554432),'time','time')")
 snap=good('backup','create','--catalog')['backup_id']
 good('asset','edit','a','1','{"display_name":"After"}')
 pre=good('restore','preview',snap,'--isolated-trial')
 job=pre['preview']['job_id'];token=pre['confirm_token'];cp=root/'restore-trials'/job/'catalog.sqlite3'
 proc=subprocess.Popen([*cmd,'restore','apply',token],stdout=subprocess.PIPE,stderr=subprocess.PIPE)
 try:
  until=time.monotonic()+60
  while not cp.exists():
   if proc.poll() is not None or time.monotonic()>until:raise RuntimeError('Did not observe in-progress destination')
   time.sleep(.001)
  proc.kill();proc.wait(timeout=15)
 finally:
  if proc.poll() is None:proc.kill();proc.wait()
 assert proc.returncode==-9,proc.returncode
 status=good('journal','inspect',job);assert status['recorded_status']=='in_progress',status
 assert status['disk_evidence'] in ('partial_or_changed','verified_copy'),status
 assert good('asset','show','a')['display_name']=='After'
 assert run('restore','apply',token)[0]==5
 if status['disk_evidence']=='partial_or_changed':assert run('journal','finalize',job,'--confirm-log-only')[0]==4
 new=good('restore','preview',snap,'--isolated-trial');assert new['preview']['job_id']!=job;assert good('restore','apply',new['confirm_token'])['verified']
 print(json.dumps(dict(signal=9,observed=status['disk_evidence'],logged=status['recorded_status'],live='After',same_token_rejected=True,new_trial='verified')))
