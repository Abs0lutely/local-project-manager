"""Actual frozen V86 CLI creates schema5; only preexisting binding Given
is inserted into independent test database. Production upgrade and backup."""
import argparse,contextlib,hashlib,importlib.util,json,sqlite3,tempfile,subprocess
from pathlib import Path
sp=importlib.util.spec_from_file_location('gate',Path(__file__).with_name('check-runtime-gate.py'));at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def check(old,new,layout,base):
 n,target,interp,eid,id,marker=at.fixture(old,base,layout);at.mutate(n,'update entrypoints set env_id=? where id=?',[eid,id]);old_db=n.catalog/'catalog.sqlite3';before={t:n.sql(f'select * from {t} order by rowid') for t in ('assets','deployments','entrypoints','environments','runtime_instances','launch_logs')};assert n.call('health')['schema_version']==5
 n.exe=new.absolute();health=n.call('health');assert health['schema_version']==5 and health['target_schema_version']==6 and health['migration_pending'];h=sha(old_db);at.reject(n,'ERR_DB_INCOMPATIBLE','launch','entries');assert sha(old_db)==h
 migrated=n.call('upgrade','--confirm');assert migrated['schema_version']==6 and migrated['migrated'];backup=n.catalog/migrated['backup']['backup_relative_path'];assert sha(backup)==migrated['backup']['sha256'];assert len(list((n.catalog/'backups').iterdir()))==1
 assert all(n.sql('select * from '+t+' order by rowid')==rows for t,rows in before.items());assert n.sql('select expected_env_id,expected_env_name,review_json from entry_runtime_intent')==[(eid,'rvc-env',None)]
 with contextlib.closing(sqlite3.connect(backup)) as c:assert c.execute('pragma user_version').fetchone()==(5,) and c.execute('select env_id from entrypoints where id=?',[id]).fetchone()==(eid,)
 at.mutate(n,'delete from environments where id=?',[eid]);assert n.sql('select env_id from entrypoints where id=?',[id])==[(None,)];assert n.sql('select expected_env_id,expected_env_name,review_json from entry_runtime_intent')==[(eid,'rvc-env',None)]
 # Unreviewed old entries locked regardless of cleared FK.
 at.reject(n,'ERR_ENTRY_LOCKED_REVIEW','run',id);assert not marker.exists();n.exe=old.absolute();at.reject(n,'ERR_DB_INCOMPATIBLE','health');assert not n.sql('pragma foreign_key_check')
 return {'layout':layout,'real_v5_backup_verified':True,'existing_six_tables_exact':True,'legacy_binding_name_and_id_preserved':True,'foreign_key_delete_locked':True,'old_binary_reject_v6':True,'zero_spawn':True}
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('old',type=Path);p.add_argument('new',type=Path);a=p.parse_args();res=[]
 for layout in ('en','zh'):
  with tempfile.TemporaryDirectory(prefix='pd-v87-migration-') as t:res.append(check(a.old,a.new,layout,Path(t)))
 print(at.m.j({'passed':len(res),'cases':res}))
