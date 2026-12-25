"""Independent real Win test plan for the dedicated physical DB supervisor
lease. Execute only after the approved Windows test window; exact V95 self-
authored fixture hash required. No user program/PID control. Preserves all
new G fixtures and never alters real catalog or old installation."""
import argparse,importlib.util,json,os,shutil,struct,subprocess,tempfile,time
from pathlib import Path
sp=importlib.util.spec_from_file_location('fixture',Path(__file__).with_name('check-v95-windows.py'));f=importlib.util.module_from_spec(sp);sp.loader.exec_module(f)
FIXTURE_SHA='b5a9df0f4156ba421652b51e75980c16e6188ea97254dfc72e762690311942f3'
def register(n,folder,binary):
 (folder/'README.md').write_text('Own V96 qualification, no script execution during scan.',encoding='utf-8')
 (folder/'pyproject.toml').write_text('[project]\nname="v96-inert"\n',encoding='utf-8')
 rid=n.call('root','add',str(folder),'--depth','32')['root_id'];sid=n.call('discovery','scan',rid,'--confirm')['session_id']
 item=next(v for v in n.call('review','pin-targets',f.m.j({'scan_id':sid,'query':'fixture.exe','page':0,'include_local_labels':True}))['items'] if v['relative_path']=='fixture.exe')
 p={'scan_id':sid,'candidate_id':item['candidate_id'],'kind':'cli_tool','independent':True,'expected_revision':n.rev()}
 v=n.call('review','pin-preview',f.m.j(p));n.call('review','pin-apply',f.m.j(p|{'digest':v['digest'],'confirm':True}))
 sid=n.call('discovery','scan',rid,'--confirm')['session_id'];p={'selection':{'session_id':sid,'root_id':rid,'filter':{'kind':'cli_tool','include_local_labels':True},'expected_revision':n.rev()},'action':'accept'}
 v=n.call('review','preview',f.m.j(p));assert v['new_pinned_executable_entries']==1
 n.call('review','apply',f.m.j(p|{'digest':v['digest'],'confirm':True}));entry,kind,locked=n.sql('select id,kind,requires_review from entrypoints')[0];assert kind=='executable' and locked==1
 p={'entrypoint_id':entry,'expected_revision':n.rev(),'environment_id':None,'exit_policy':'stop_on_exit','working_dir':str(folder),'args':['fixture literal "quoted" \\','timeout']}
 v=n.call('launch','review-preview',f.m.j(p));n.call('launch','review-apply',f.m.j(p|{'digest':v['digest'],'confirm':True}))
 return entry
def state(n):return {t:n.sql('select * from '+t+' order by rowid') for t in ('runtime_instances','launch_logs','operation_journal','catalog_meta')}
def check(exe,fixture,base,layout):
 n=f.WinDriver(exe,base);folder=base/('own app' if layout=='en' else '单入口 自有测试');folder.mkdir();binary=folder/'fixture.exe';shutil.copy2(fixture,binary);assert f.sha(binary)==FIXTURE_SHA
 entry=register(n,folder,binary);mark=folder/'V95-OWN-MARKER.txt'
 v=n.call('launch','start-preview',f.m.j({'entrypoint_id':entry,'expected_revision':n.rev()}));assert not mark.exists()
 line=[str(exe),'--json','--data-dir',str(n.catalog),'run',entry,'--wait','--confirm','--revision',str(n.rev()),'--digest',v['digest']]
 # This is the product's own exact CLI and authorized *self-created* fixture.
 supervisor=subprocess.Popen(line,stdout=subprocess.PIPE,stderr=subprocess.PIPE,encoding='utf-8')
 try:
  deadline=time.monotonic()+10
  while not mark.exists() and supervisor.poll() is None and time.monotonic()<deadline:time.sleep(.05)
  assert mark.exists() and supervisor.poll() is None,"own supervisor/marker unavailable"
  deadline=time.monotonic()+5
  while n.sql("select status from runtime_instances")!=[("running_task",)] and supervisor.poll() is None and time.monotonic()<deadline:time.sleep(.05)
  assert n.sql("select status from runtime_instances")==[("running_task",)]
  before=state(n);r=n.call('ps');assert r['recovery']['state']=='supervisor_or_reconciliation_busy' and r['recovery']['changed']==0
  assert state(n)==before and supervisor.poll() is None
  item=r['items'][0];assert item['recorded_status']=='running_task' and not item['can_control']
  # Let own bounded supervisor finish naturally, no external kill.
  text,err=supervisor.communicate(timeout=60);out=json.loads(text);assert supervisor.returncode==1 and out['data']['timed_out'] and out['data']['cleanup_verified'],out
 finally:
  if supervisor.poll() is None:
   # Bounded cleanup of this exact test-owned Popen handle only, never a PID.
   try:supervisor.communicate(timeout=45)
   except subprocess.TimeoutExpired:supervisor.terminate();supervisor.communicate(timeout=5)
 pid,=struct.unpack('<I',mark.read_bytes());actual=n.sql('select pid,process_start_time,status,ended_at from runtime_instances');assert len(actual)==1 and actual[0][0]==pid and actual[0][2]=='failed' and actual[0][3]
 assert f.old_process_finished(pid,actual[0][1])
 journal=json.loads(n.sql("select detail_json from operation_journal where operation_type='runtime.start'")[0][0]);assert journal['supervisor_guard']=='catalog_runtime_guard_v1' and journal['cleanup_verified'] and 'recovery' not in journal
 before=state(n);r=n.call('ps');assert r['recovery']['changed']==0 and state(n)==before
 # Only hardlink this *new closed test catalogue*. No alias opening or writes.
 alias=base/'hardlink-proof';alias.mkdir();os.link(n.catalog/'catalog.sqlite3',alias/'catalog.sqlite3')
 before=state(n);r=n.call('ps');assert r['recovery']['state']=='supervisor_lease_unknown' and r['recovery']['changed']==0 and state(n)==before
 return {'layout':layout,'actual_separate_cli_while_owned':True,'busy_zero_recovery_writes':True,'normal_supervisor_finish':True,'own_pid_filetime_ended':True,'hardlink_guard_refused':True,'real_user_data_untouched':True}
if __name__=='__main__':
 a=argparse.ArgumentParser();a.add_argument('cli',type=Path);a.add_argument('fixture',type=Path);a.add_argument('--work-root',type=Path,required=True);x=a.parse_args()
 assert os.name=='nt' and x.work_root.is_dir() and x.work_root.is_absolute() and f.sha(x.fixture)==FIXTURE_SHA
 for q in (x.work_root,*x.work_root.parents):assert not getattr(os.stat(q,follow_symlinks=False),'st_file_attributes',0)&0x400
 root=Path(tempfile.mkdtemp(prefix='V96-Owned-Guard-',dir=x.work_root));r=[]
 for lay in ('en','zh'):
  base=root/lay;base.mkdir();r.append(check(x.cli.resolve(),x.fixture.resolve(),base,lay));print(f.m.j(r[-1]),flush=True)
 print(f.m.j({'passed':len(r),'fixtures_preserved':True}),flush=True)
