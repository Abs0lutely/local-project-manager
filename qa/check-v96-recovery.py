"""Actual production CLI and SQLite on Linux. Given old ledger records only;
no OS mock exposed by product, no actual process or arbitrary PID query."""
import argparse,contextlib,importlib.util,json,sqlite3,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location('driver',Path(__file__).with_name('check-at-lib-02.py'));m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
def given(exe,base,layout):
 n=m.Driver(exe,base);label='Known old' if layout=='en' else '旧任务 核验'
 with contextlib.closing(sqlite3.connect(n.catalog/'catalog.sqlite3')) as c:
  c.execute('pragma foreign_keys=on')
  c.execute("INSERT INTO assets(id,slug,display_name,kind,quick_note,created_at,updated_at) VALUES('a','a',?,'cli_tool','保留','t','t')",[label])
  c.execute("INSERT INTO deployments(id,asset_id,label,delivery_form,created_at,updated_at) VALUES('d','a','v1','single_file','t','t')")
  c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,requires_review,created_at,updated_at) VALUES('e','d',?,'cli','executable','known-old-fixture.exe',1,'t','t')",[label])
  for ident,pid,status,closed in [('root-ended',4321,'exited','2026-01-02T03:04:05.000Z'),('legacy-active',4322,'running_task',None)]:
   c.execute("INSERT INTO runtime_instances(id,entrypoint_id,pid,process_start_time,cmdline_fingerprint,status,started_at,ended_at) VALUES(?,'e',?,123456,?,?,?,?)",[ident,pid,'a'*64,status,'given-old',closed])
   c.execute("INSERT INTO launch_logs(id,instance_id,entrypoint_id,deployment_id,error_summary,started_at,ended_at) VALUES(?,?,'e','d','known historical','given-old',?)",[ident+'-log',ident,closed])
   detail={'instance_id':ident,'entrypoint_id':'e','actor':'cli','mode':'bounded_foreground','exit_policy':'stop_on_exit','start_receipt_digest':'b'*64,'commandline_sha256':'a'*64}
   if closed:detail|={'pid':pid,'start_ticks':123456,'recovery':{'root_exit_only':True,'reason':'different_creation_time','checked_at':closed,'tree_cleanup_verified':False}}
   c.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at) VALUES(?,'runtime.start',1,?,?,'t','t')",[ident,'completed' if closed else 'in_progress',m.j(detail)])
  c.commit()
 return n
def state(n):return {t:n.sql('select * from '+t+' order by rowid') for t in ('assets','deployments','entrypoints','runtime_instances','launch_logs','operation_journal','catalog_meta')}
def check(exe,base,layout):
 n=given(exe,base,layout);before=state(n);r=n.call('launch','reconcile');assert r['platform_unavailable'] and r['changed']==0
 assert state(n)==before;items=n.call('ps')['items'];a={x['id']:x for x in items}
 assert a['root-ended']['root_exit_only'] and a['root-ended']['recovery_checked_at']=='2026-01-02T03:04:05.000Z'
 assert a['legacy-active']['recorded_status']=='running_task' and not a['legacy-active']['can_control'] and not a['legacy-active']['current_process_verified']
 assert not n.invoke('launch','reconcile',m.j({'pid':4321}))['ok'] and state(n)==before
 assert not n.invoke('launch','start-preview',m.j({'entrypoint_id':'e','expected_revision':n.rev()}))['ok'] and state(n)==before
 return {'layout':layout,'actual_cli_sqlite':True,'linux_no_os_observation':True,'previous_root_exit_only_history_visible':True,'old_active_unowned':True,'arbitrary_pid_refused':True,'zero_write_invalid_preview':True}
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('exe',type=Path);a=p.parse_args();r=[]
 for l in ('en','zh'):
  with tempfile.TemporaryDirectory(prefix='pd-v96-') as t:r.append(check(a.exe,Path(t),l))
 print(m.j({'passed':len(r),'cases':r}))
