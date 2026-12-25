"""Actual default CLI+SQLite runtime review gate. All files are self-created
inert qualification samples; neither candidate nor interpreter is executed.
The explicit SYS interpreter copy is evidence of a real regular file, not a
claim that the copied environment would run independently. Faults mutate only
own temporary fixture. Windows supervisor and real positive launch pending."""
import argparse,contextlib,hashlib,importlib.util,json,os,shutil,sqlite3,sys,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location('driver',Path(__file__).with_name('check-at-lib-02.py'));m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
def fixture(exe,base,layout):
 n=m.Driver(exe,base);root=base/('scope' if layout=='en' else '中文 资料');root.mkdir();env=root/'rvc-env';(env/'conda-meta').mkdir(parents=True);(env/'conda-meta/history').write_text('synthetic conda metadata\n');interpreter=env/'python';shutil.copy2(Path(sys.executable).resolve(),interpreter)
 marker=base/'UNEXPECTED_EXECUTION';script=root/('hello.py' if layout=='en' else '脚本 示例.py');script.write_text('from pathlib import Path\nPath('+repr(str(marker))+').write_text("executed")\n')
 rid=n.call('root','add',root,'--depth','32')['root_id'];scan=n.call('discovery','scan',rid,'--confirm');sid=scan['session_id'];assert scan['staging']['baseline_advanced'],scan
 i={'root_id':rid,'session_id':sid,'location_ref':hashlib.sha256(f'scope-location\0{sid}\0rvc-env'.encode()).hexdigest(),'expected_revision':n.rev()};v=n.call('environment','preview',m.j(i));env_id=n.call('environment','apply',m.j(i|{'digest':v['digest'],'confirm':True}))['environment_id']
 p={'display_name':script.name,'kind':'cli_tool','delivery_form':'single_file','root_path':str(script),'entrypoint':str(script)};v=n.call('asset','manual-preview',m.j(p));a=n.call('asset','create-manual',m.j(p|{'expected_revision':v['expected_revision'],'digest':v['digest'],'confirm':True}));entry=n.sql('select e.id from entrypoints e join deployments d on d.id=e.deployment_id where d.asset_id=?',[a['asset_id']])[0][0]
 return n,script,interpreter,env_id,entry,marker

def reject(n,error,*args):
 r=n.invoke(*args);assert not r['ok'] and r['error']['code']==error,(args,r);return r['error']['message']
def state(n):
 return {t:n.sql(f'select * from {t} order by rowid') for t in ('assets','deployments','entrypoints','environments','entry_runtime_intent','runtime_instances','launch_logs','operation_journal','catalog_meta')}
def mutate(n,q,args=()):
 # Only self-owned Given fault injection; no production SQL config or readiness.
 with contextlib.closing(sqlite3.connect(n.catalog/'catalog.sqlite3')) as c:c.execute('pragma foreign_keys=on');c.execute(q,args);c.commit()
def check(exe,base,layout):
 n,target,interp,eid,id,marker=fixture(exe,base,layout);p={'entrypoint_id':id,'environment_id':eid,'interpreter_path':str(interp),'working_dir':str(target.parent),'args':['--demo','中文 参数'],'expected_revision':n.rev()}
 before=state(n);reject(n,'ERR_ENTRY_LOCKED_REVIEW','run',id);assert state(n)==before
 reject(n,'ERR_ENV_UNAVAILABLE','launch','review-preview',m.j(p|{'environment_id':None,'interpreter_path':None}));reject(n,'ERR_ENV_UNAVAILABLE','launch','review-preview',m.j(p|{'interpreter_path':str(Path(sys.executable).resolve())}));assert state(n)==before
 v=n.call('launch','review-preview',m.j(p));assert v['plan']['command']==str(interp) and v['plan']['argv']==[str(target),'--demo','中文 参数'] and not v['will_launch'];assert state(n)==before
 reject(n,'ERR_CONFIRM_REQUIRED','launch','review-apply',m.j(p|{'digest':v['digest'],'confirm':False}));reject(n,'ERR_STALE_REVISION','launch','review-apply',m.j(p|{'digest':'0'*64,'confirm':True}));assert state(n)==before
 res=n.call('launch','review-apply',m.j(p|{'digest':v['digest'],'confirm':True}));assert not res['launched'];assert n.sql('select env_id,requires_review from entrypoints where id=?',[id])==[(eid,0)];assert n.sql('select expected_env_id,expected_env_name from entry_runtime_intent where entrypoint_id=?',[id])==[(eid,'rvc-env')]
 assert n.sql('select interpreter_path from environments where id=?',[eid])==[(str(interp),)];assert n.call('launch','preflight',m.j({'entrypoint_id':id}))['plan']==v['plan'];valid=state(n);reject(n,'ERR_RUNTIME_POLICY_UNAVAILABLE','run',id);assert state(n)==valid
 # Exact same file ID and restored timestamps but changed bytes must block.
 original=target.read_bytes();ts=target.stat();target.write_bytes(original.replace(b'executed',b'EXECUTED'));os.utime(target,ns=(ts.st_atime_ns,ts.st_mtime_ns));assert target.stat().st_ino==ts.st_ino;reject(n,'ERR_ENTRY_LOCKED_REVIEW','run',id);target.write_bytes(original);os.utime(target,ns=(ts.st_atime_ns,ts.st_mtime_ns));assert n.call('launch','preflight',m.j({'entrypoint_id':id}))['plan']==v['plan']
 # Truly missing interpreter, original Conda name, actual no process or fallback.
 backup=base/'saved-interpreter';interp.rename(backup);msg=reject(n,'ERR_ENV_UNAVAILABLE','run',id);assert 'rvc-env' in msg and '不会回退' in msg;assert state(n)==valid and not marker.exists();backup.rename(interp)
 mutate(n,'update environments set needs_rebuild=1 where id=?',[eid]);bad=state(n);msg=reject(n,'ERR_ENV_UNAVAILABLE','run',id);assert 'rvc-env' in msg and '重建' in msg and state(n)==bad
 mutate(n,'update environments set needs_rebuild=0 where id=?',[eid]);
 # Real physical replacement with same content does not inherit approval.
 old=base/'old-interpreter';interp.rename(old);shutil.copy2(old,interp);reject(n,'ERR_ENTRY_LOCKED_REVIEW','run',id);interp.unlink();old.rename(interp)
 # Confirm actual FK ON DELETE SET NULL preserves independent binding intent.
 mutate(n,'delete from environments where id=?',[eid]);assert n.sql('select env_id from entrypoints where id=?',[id])==[(None,)];assert n.sql('select expected_env_id,expected_env_name from entry_runtime_intent where entrypoint_id=?',[id])==[(eid,'rvc-env')];s=state(n);msg=reject(n,'ERR_ENV_UNAVAILABLE','run',id);assert 'rvc-env' in msg and state(n)==s;reject(n,'ERR_ENV_UNAVAILABLE','launch','review-preview',m.j(p|{'expected_revision':n.rev(),'environment_id':None,'interpreter_path':None}));assert state(n)==s
 assert not marker.exists() and not n.sql('select * from runtime_instances') and not n.sql('select * from launch_logs') and not n.sql('pragma foreign_key_check');assert n.sql('select count(*) from operation_journal where operation_type="runtime.review"')==[(1,)]
 return {'layout':layout,'formal_env_and_asset_registration':True,'explicit_preview_confirm':True,'specified_interpreter_absolute':True,'valid_preflight_no_win_supervisor':True,'physical_same_bytes_swap_rejected':True,'same_identity_eq_len_restored_mtime_changed_bytes_rejected':True,'rvc_env_missing_named_no_fallback':True,'needs_rebuild_named_no_fallback':True,'foreign_key_set_null_intent_retained':True,'zero_spawn_markers_instances_logs':True,'no_runtime_timestamp_mutation':n.sql('select last_verified_run_at from deployments')==[(None,)]}
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('exe',type=Path);a=p.parse_args();res=[]
 for layout in ('en','zh'):
  with tempfile.TemporaryDirectory(prefix='pd-v87-gate-') as t:res.append(check(a.exe,Path(t),layout))
 print(m.j({'passed':len(res),'cases':res}))
