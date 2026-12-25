"""Real old binary schema7 -> explicit schema8, every old token operation preserved."""
import sys,sqlite3,tempfile,hashlib,json
from pathlib import Path
old,new,replay,fixture=map(lambda s:Path(s).resolve(),sys.argv[1:5])
sys.path[:0]=[str(replay/'pandian-m1-v53-qa/fixture-tests/helpers')]
from audit import Native
def reject(f):
 try:f()
 except ValueError:return True
 return False
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def snapshot(n):
 return {table:n.query('select * from "'+table+'" order by rowid') for table in ['assets','deployments','entrypoints','review_batches','discovery_candidates','confirm_tokens','app_settings','scan_roots','scan_sessions']}
def run(layout):
 base=Path(tempfile.mkdtemp(prefix=layout+'-',dir=fixture));n=Native(old,base/'db');root=base/'root';root.mkdir()
 assert n.call('health')['schema_version']==7
 name='旧工具.bat' if layout=='zh' else 'old-tool.bat';f=root/name;f.write_text('REM inert fixture only')
 rid=n.call('root','add',str(root),'--depth','5')['root_id'];n.cycle(rid)
 a=dict(display_name=name,kind='cli_tool',delivery_form='single_file',root_path=str(f),entrypoint=str(f))
 p=n.call('asset','manual-preview',json.dumps(a));n.call('asset','create-manual',json.dumps(a|dict(expected_revision=p['expected_revision'],digest=p['digest'],confirm=True)))
 backup=n.call('backup','create','--catalog')['backup_id'];token=n.call('restore','preview',backup,'--isolated-trial')['confirm_token']
 db=n.d/'catalog.sqlite3'
 with sqlite3.connect(db) as c:
  for i,op in enumerate(('cleanup','registry_cleanup','relocate','relink_offline','restore','git_fast_forward','quarantine_purge','user_output_backup')):
   c.execute('insert into confirm_tokens values(?,?,?,?,?,?,?,?,?,?)',(f'synthetic-old-{i}',op,'cli' if i%2==0 else 'gui',i+1,'different-proof',1,'{}','2000-01-01','2000-01-02' if i%2==0 else None,'1999-12-20'))
 oldsnap=snapshot(n);oldrev=n.call('health')['global_revision'];h=sha(db);n.exe=new
 hh=n.call('health');assert hh['schema_version']==7 and hh['target_schema_version']==8 and hh['migration_pending'] and sha(db)==h
 assert reject(lambda:n.call('upgrade')) and sha(db)==h
 assert reject(lambda:n.call('asset','relation-preview',json.dumps(dict(action='merge_assets')))) and sha(db)==h
 up=n.call('upgrade','--confirm');assert up['schema_version']==8 and up['global_revision']==oldrev+1 and up['migrated']
 back=n.d/up['backup']['backup_relative_path'];assert sha(back)==up['backup']['sha256']
 with sqlite3.connect(back) as c:
  assert c.execute('pragma user_version').fetchone()==(7,)
  assert c.execute('select * from confirm_tokens order by rowid').fetchall()==oldsnap['confirm_tokens']
 assert snapshot(n)==oldsnap
 assert n.query('pragma foreign_key_check')==[] and n.query('pragma quick_check')==[('ok',)]
 assert n.query('select version,name from schema_migrations order by version')[-1]==(8,'asset_merge_token')
 assert reject(lambda:n.call('restore','apply',token))
 h=sha(db);n.exe=old
 for args in [('health',),('upgrade','--confirm'),('search',),('init',)]:
  assert reject(lambda:n.call(*args)) and sha(db)==h
 n.exe=new;assert n.call('upgrade','--confirm')['migrated'] is False
 assert n.call('search')['total_assets']==1 and f.read_text()=='REM inert fixture only'
 print(json.dumps(dict(layout=layout,real_old_v7=True,old_tokens_preserved=len(oldsnap['confirm_tokens']),all_business_rows_preserved=True,backup_sha_verified=True,explicit_upgrade_schema8=True,old_v7_binary_refused_v8_read_write=True,stale_real_old_restore_token_rejected=True,integrity_ok=True)),flush=True)
for layout in ('en','zh'):run(layout)
