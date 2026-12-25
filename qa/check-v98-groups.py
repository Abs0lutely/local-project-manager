"""Actual production CLI+SQLite group configuration; self-made inert files.
SQL only for isolated negative Given and untrusted historical ready."""
import argparse,importlib.util,tempfile,os,copy
from pathlib import Path
sp=importlib.util.spec_from_file_location('gate',Path(__file__).with_name('check-runtime-gate.py'));at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
j=at.m.j
def cmd(n,op,p):return n.call('launch',op,j(p))
def reject(n,op,p,code=None):
 r=n.invoke('launch',op,j(p));assert not r['ok'] and (not code or r['error']['code']==code),(op,r);return r['error']['code']
def snapshot(n):
 return at.state(n)|{t:n.sql(f'select * from {t} order by rowid') for t in ('launch_groups','launch_group_steps','tasks','scan_sessions','scan_coverage','discovery_candidates')}
def preserved(n):
 return {k:v for k,v in snapshot(n).items() if k not in ('launch_groups','launch_group_steps','operation_journal','catalog_meta')}
def fixture(exe,base,layout):
 n,first,interpreter,eid,entry,marker=at.fixture(exe,base,layout)
 names=['model','backend','frontend','helper'] if layout=='en' else ['共享 模型','后端 API','前端 Web','辅助 工具']
 targets=[first];entries=[entry]
 for name in names[1:]:
  target=first.parent/(name+'.py');target.write_text('from pathlib import Path\nPath('+repr(str(marker))+').write_text("must-not-execute")\n');targets.append(target)
 rid=n.sql('select id from scan_roots')[0][0];scan=n.call('discovery','scan',rid,'--confirm');assert scan['staging']['baseline_advanced'],scan
 for name,target in zip(names[1:],targets[1:]):
  p={'display_name':name,'kind':'cli_tool','delivery_form':'single_file','root_path':str(target),'entrypoint':str(target)}
  v=n.call('asset','manual-preview',j(p));a=n.call('asset','create-manual',j(p|{'expected_revision':v['expected_revision'],'digest':v['digest'],'confirm':True}))
  e=n.sql('select e.id from entrypoints e join deployments d on d.id=e.deployment_id where d.asset_id=?',[a['asset_id']])[0][0];entries.append(e)
 for i,e in enumerate(entries):
  p={'entrypoint_id':e,'environment_id':eid,'interpreter_path':str(interpreter),'working_dir':str(first.parent),'exit_policy':'detach_on_exit' if i==0 else 'stop_on_exit','args':['fixture',names[i]],'expected_revision':n.rev()}
  v=cmd(n,'review-preview',p);cmd(n,'review-apply',p|{'digest':v['digest'],'confirm':True})
 return n,targets,interpreter,eid,entries,marker
def create_steps(entries,prefix='s'):
 a,b,c,d=[prefix+x for x in 'abcd']
 return [{'id':c,'entrypoint_id':entries[2],'step_order':0,'depends_on':[b],'reuse_if_ready':False},{'id':b,'entrypoint_id':entries[1],'step_order':1,'depends_on':[a],'reuse_if_ready':False},{'id':a,'entrypoint_id':entries[0],'step_order':2,'depends_on':[],'reuse_if_ready':True}]
def req(n,steps,action='create',gid=None,name='Model -> Backend -> Frontend'):
 return {'action':action,'group_id':gid,'name':name,'description':'Configuration only','steps':steps,'expected_revision':n.rev()}
def save(n,p):
 v=cmd(n,'group-preview',p);r=cmd(n,'group-apply',p|{'digest':v['digest'],'confirm':True});return v,r
def check(exe,base,layout):
 n,targets,interpreter,eid,entries,marker=fixture(exe,base,layout);steps=create_steps(entries)
 stable=preserved(n);before=snapshot(n);p=req(n,steps,name='共享模型 → 后端 → 前端' if layout=='zh' else 'Model -> Backend -> Frontend')
 v=cmd(n,'group-preview',p);assert v['plan']['topology']==['sa','sb','sc'] and not v['execution_supported'] and not v['will_launch'] and not v['will_stop'];assert snapshot(n)==before
 reject(n,'group-apply',p|{'digest':v['digest'],'confirm':False},'ERR_CONFIRM_REQUIRED');reject(n,'group-apply',p|{'digest':'0'*64,'confirm':True},'ERR_STALE_REVISION');assert snapshot(n)==before
 altered=copy.deepcopy(p);altered['steps'][0]['depends_on']=['sa'];reject(n,'group-apply',altered|{'digest':v['digest'],'confirm':True},'ERR_STALE_REVISION')
 result=cmd(n,'group-apply',p|{'digest':v['digest'],'confirm':True});gid=result['group_id'];assert len(n.sql('select * from launch_groups'))==1 and len(n.sql('select * from launch_group_steps'))==3 and preserved(n)==stable
 assert n.sql('select id,depends_on_json from launch_group_steps order by id')==[('sa','[]'),('sb','["sa"]'),('sc','["sb"]')]
 before=snapshot(n);g=cmd(n,'group-get',{'group_id':gid});assert cmd(n,'groups',{})['groups'][0]['group_id']==gid
 assert cmd(n,'group-plan',{'group_id':gid,'expected_revision':n.rev()})['plan']['topology']==['sa','sb','sc'];assert snapshot(n)==before
 assert len(cmd(n,'group-choices',{})['entries'])==4 and snapshot(n)==before
 assert not n.invoke('run','--group',gid)['ok'];reject(n,'start-group',{'group_id':gid,'confirm':True,'digest':v['digest']},'ERR_RUNTIME_POLICY_UNAVAILABLE');assert snapshot(n)==before
 at.mutate(n,"insert into runtime_instances(id,entrypoint_id,pid,process_start_time,cmdline_fingerprint,status,started_at) values('given-ready',?,1,2,'not-a-receipt','ready',datetime('now'))",[entries[0]])
 old=snapshot(n);rp=cmd(n,'group-plan',{'group_id':gid,'expected_revision':n.rev()});node=rp['plan']['nodes'][0];assert node['recorded_active_or_unverified_count']==1 and node['readiness']=='not_verified' and not node['can_reuse_now'];assert snapshot(n)==old
 at.mutate(n,"delete from runtime_instances where id='given-ready'");assert preserved(n)==stable
 diamond=copy.deepcopy(steps);diamond[0]['depends_on']=['sb','sd'];diamond.append({'id':'sd','entrypoint_id':entries[3],'step_order':1,'depends_on':['sa'],'reuse_if_ready':True})
 ed=req(n,diamond,'edit',gid,'Diamond');pv=cmd(n,'group-preview',ed);assert pv['plan']['topology']==['sa','sb','sd','sc']
 r=cmd(n,'group-apply',ed|{'digest':pv['digest'],'confirm':True});assert len(n.sql('select * from launch_group_steps'))==4 and preserved(n)==stable
 reject(n,'group-apply',ed|{'digest':pv['digest'],'confirm':True},'ERR_STALE_REVISION')
 ed2=req(n,diamond,'edit',gid,'new name');pv2=cmd(n,'group-preview',ed2)
 aid=n.sql('select d.asset_id from entrypoints e join deployments d on d.id=e.deployment_id where e.id=?',[entries[0]])[0][0]
 asset=n.call('asset','show',aid);n.call('asset','edit',aid,asset['revision'],j({'quick_note':'later note'}))
 after_note=snapshot(n);reject(n,'group-apply',ed2|{'digest':pv2['digest'],'confirm':True},'ERR_STALE_REVISION');assert snapshot(n)==after_note
 bads=[]
 for k in ('cycle','self','duplicate_dep','missing_dep','duplicate_entry','duplicate_id','missing_entry','asset_as_dep','bad_reuse','bad_order','empty','oversize','extra_field','too_many_edges'):
  b=copy.deepcopy(diamond)
  if k=='cycle':b[2]['depends_on']=['sc']
  elif k=='self':b[0]['depends_on']=['sc']
  elif k=='duplicate_dep':b[0]['depends_on']=['sb','sb']
  elif k=='missing_dep':b[0]['depends_on']=['other-group-step']
  elif k=='duplicate_entry':b[0]['entrypoint_id']=b[1]['entrypoint_id']
  elif k=='duplicate_id':b[0]['id']=b[1]['id']
  elif k=='missing_entry':b[0]['entrypoint_id']='nonexistent-entry'
  elif k=='asset_as_dep':b[0]['depends_on']=[entries[0]]
  elif k=='bad_reuse':b[0]['reuse_if_ready']=1
  elif k=='bad_order':b[0]['step_order']=-1
  elif k=='empty':b=[]
  elif k=='oversize':b=[{'id':f'n{i}','entrypoint_id':f'e{i}','step_order':i,'depends_on':[],'reuse_if_ready':False} for i in range(65)]
  elif k=='extra_field':b[0]['command']='never accepted'
  elif k=='too_many_edges':b=[{'id':f'n{i}','entrypoint_id':f'e{i}','step_order':i,'depends_on':[f'n{x}' for x in range(i)],'reuse_if_ready':False} for i in range(25)]
  before=snapshot(n);code=reject(n,'group-preview',req(n,b,'edit',gid));assert snapshot(n)==before;bads.append((k,code))
 b=create_steps(entries,'t');_,other=save(n,req(n,b,name='Other'));otherid=other['group_id']
 before=snapshot(n);reject(n,'group-preview',req(n,diamond,'edit',otherid),'ERR_GROUP_VALIDATION');assert snapshot(n)==before
 # Damaged historical dependency text must not become an empty usable graph.
 oldraw=n.sql("select depends_on_json from launch_group_steps where id='ta'")[0][0]
 at.mutate(n,"update launch_group_steps set depends_on_json='not json' where id='ta'")
 before=snapshot(n);legacy=cmd(n,'group-get',{'group_id':otherid});a=next(x for x in legacy['group']['steps'] if x['id']=='ta');assert a['depends_on'] is None and a['stored_depends_raw']=='not json'
 reject(n,'group-plan',{'group_id':otherid,'expected_revision':n.rev()});assert snapshot(n)==before
 at.mutate(n,"update launch_group_steps set depends_on_json=? where id='ta'",[oldraw])
 # B audit: byte count, not Unicode codepoints; historical oversized ID
 # must not be silently truncated. Direct SQL only on our own fixture.
 multibyte='"'+'汉'*50000+'"'
 at.mutate(n,"update launch_group_steps set depends_on_json=? where id='ta'",[multibyte])
 before=snapshot(n);reject(n,'group-get',{'group_id':otherid},'ERR_GROUP_VALIDATION');assert snapshot(n)==before
 at.mutate(n,"update launch_group_steps set depends_on_json=? where id='ta'",[oldraw])
 oversized='x'*129;at.mutate(n,"update launch_group_steps set id=? where id='ta'",[oversized])
 before=snapshot(n);reject(n,'group-get',{'group_id':otherid},'ERR_GROUP_VALIDATION');assert snapshot(n)==before
 at.mutate(n,"update launch_group_steps set id='ta' where id=?",[oversized])

 # A separate registered entry pointing at the same physical target is not a
 # second independent group process. Only this fixture row is injected, review real.
 alias='v98-fixture-second-entry'
 at.mutate(n,"insert into entrypoints(id,deployment_id,name,role,kind,program_path,working_dir,requires_review,target_file_id,created_by,created_at,updated_at) select ?,deployment_id,'fixture alias',role,kind,program_path,working_dir,1,target_file_id,'user',datetime('now'),datetime('now') from entrypoints where id=?",[alias,entries[0]])
 conf={'entrypoint_id':alias,'environment_id':eid,'interpreter_path':str(interpreter),'working_dir':str(targets[0].parent),'args':['fixture','other role'],'expected_revision':n.rev()}
 tmp=cmd(n,'review-preview',conf);cmd(n,'review-apply',conf|{'digest':tmp['digest'],'confirm':True})
 extra=copy.deepcopy(diamond);extra[0]['entrypoint_id']=alias;before=snapshot(n);reject(n,'group-preview',req(n,extra,'edit',gid),'ERR_GROUP_VALIDATION');assert snapshot(n)==before
 at.mutate(n,'delete from entrypoints where id=?',[alias])
 initial_role=n.sql('select role from entrypoints where id=?',[entries[0]])[0][0]
 for mode in ('locked','role','hook','needs_rebuild','same_id_changed'):
  if mode=='locked':at.mutate(n,'update entrypoints set requires_review=1 where id=?',[entries[0]])
  elif mode=='role':at.mutate(n,"update entrypoints set role='maintenance' where id=?",[entries[0]])
  elif mode=='hook':at.mutate(n,"update entrypoints set pre_launch_hook='inert-invalid-hook' where id=?",[entries[0]])
  elif mode=='needs_rebuild':at.mutate(n,'update environments set needs_rebuild=1 where id=?',[eid])
  else:
   original=targets[0].read_bytes();stat=targets[0].stat();targets[0].write_bytes(original.replace(b'executed',b'EXECUTED'));os.utime(targets[0],ns=(stat.st_atime_ns,stat.st_mtime_ns))
  before=snapshot(n);reject(n,'group-plan',{'group_id':gid,'expected_revision':n.rev()});assert snapshot(n)==before
  if mode=='locked':at.mutate(n,'update entrypoints set requires_review=0 where id=?',[entries[0]])
  elif mode=='role':at.mutate(n,'update entrypoints set role=? where id=?',[initial_role,entries[0]])
  elif mode=='hook':at.mutate(n,'update entrypoints set pre_launch_hook=NULL where id=?',[entries[0]])
  elif mode=='needs_rebuild':at.mutate(n,'update environments set needs_rebuild=0 where id=?',[eid])
  else:targets[0].write_bytes(original);os.utime(targets[0],ns=(stat.st_atime_ns,stat.st_mtime_ns))
 host='127.0.0.1' if layout=='en' else '::1'
 for e in entries[:2]:
  conf={'entrypoint_id':e,'environment_id':eid,'interpreter_path':str(interpreter),'working_dir':str(targets[0].parent),'args':['--host',host,'--port','7860'],'expected_revision':n.rev(),'port_binding':{'protocol':'tcp','address':host,'port':7860,'port_arg_index':3,'address_arg_index':1,'allow_override':True,'user_declared':True}}
  q=cmd(n,'review-preview',conf);cmd(n,'review-apply',conf|{'digest':q['digest'],'confirm':True})
 before=snapshot(n);reject(n,'group-plan',{'group_id':gid,'expected_revision':n.rev()},'ERR_GROUP_VALIDATION');assert snapshot(n)==before
 stable=preserved(n);delete={'action':'delete','group_id':gid,'expected_revision':n.rev()}
 pv=cmd(n,'group-preview',delete);assert len(pv['before']['steps'])==4 and pv['after'] is None and not pv['will_stop'];before=snapshot(n)
 reject(n,'group-apply',delete|{'digest':pv['digest'],'confirm':False},'ERR_CONFIRM_REQUIRED');assert snapshot(n)==before
 done=cmd(n,'group-apply',delete|{'digest':pv['digest'],'confirm':True});assert n.sql('select count(*) from launch_groups')==[(1,)] and n.sql('select count(*) from launch_group_steps')==[(3,)] and preserved(n)==stable
 assert not marker.exists() and not n.sql('select * from launch_logs') and not n.sql('select * from runtime_instances') and not n.sql('pragma foreign_key_check')
 return {'layout':layout,'reverse_order_chain':True,'diamond_stable_tie_and_single_shared_node':True,'actual_create_edit_delete':True,'preview_and_cancel_zero_writes':True,'stale_old_note_protected':True,'negative_graphs':bads,'foreign_group_step_id_rejected':True,'damaged_history_not_reinterpreted':True,'old_multibyte_budget_and_oversized_id_refused':True,'same_physical_target_alias_refused':True,'locked_role_hook_environment_and_same_ID_bytes_refused':True,'same_declared_endpoint_refused':True,'old_ready_not_reused':True,'explicit_group_start_refused':True,'zero_candidate_execution':True}
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('exe',type=Path);a=p.parse_args();res=[]
 for layout in ('en','zh'):
  with tempfile.TemporaryDirectory(prefix='pd-v98-group-') as t:res.append(check(a.exe,Path(t),layout))
 print(j({'passed':len(res),'cases':res}))
