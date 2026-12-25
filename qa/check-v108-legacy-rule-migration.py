"""Actual approved multi-personal scopes + independent T2 classification. No candidate execution.
Only corruption negatives edit isolated synthetic SQLite; no fabricated approvals."""
import importlib.util,hashlib,json,os,shutil,sys,tempfile
from pathlib import Path
s=importlib.util.spec_from_file_location('v102',Path(__file__).with_name('check-v102-personal-advice.py'));v=importlib.util.module_from_spec(s);s.loader.exec_module(v)
u=v.u;d=v.v;j=v.j
sp=importlib.util.spec_from_file_location('r',Path(__file__).with_name('check-at-dis-03.py'));r=importlib.util.module_from_spec(sp);sp.loader.exec_module(r)
def canonical(x):return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(',',':'))
def digest(x):return hashlib.sha256(x.encode()).hexdigest()
def second(n,q,base,layout,save=True):
 base.mkdir();root,f=u.b.exact_case(None,u.generate,base,layout,2,'fresh')
 for what,value in [('expect',f.expect),('provider',f.providers)]:assert value==json.loads((q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R02-{layout}-fresh-{what}.json').read_text())
 first=root/f.expect['relations'][0]['target'];name='Awaiting' if layout=='en' else '等待归属'
 shutil.copytree(first,root/name)
 rid=n.call('root','add',str(root),'--depth','32')['root_id'];sid=v.scan(n,rid)
 for kind in ('project','cli_tool'):
  p={'selection':{'session_id':sid,'root_id':rid,'filter':{'kind':kind,'include_local_labels':True},'expected_revision':u.rev(n)},'action':'accept'}
  pre=n.call('review','preview',j(p));n.call('review','apply',j(p|{'digest':pre['digest'],'confirm':True}))
 ids={Path(p).relative_to(root).as_posix():(aid,did) for aid,did,p in n.query('select asset_id,id,root_path from deployments') if Path(p).is_relative_to(root)}
 for edge in f.expect['relations']:u.confirmed(n,u.args(sid,ids,edge))
 req=d.req(n,rid,sid);aid=d.save(n,req,d.preview(n,req))['id'] if save else None
 return root,f,rid,sid,ids,name,aid

def external(n,base,label,kind='package',delivery='repack',confidence=.92):
 raw=r.pack(label,kind,delivery,confidence,marker='Marker.fixture');file=base/(label+'.json');file.write_text(raw)
 p=n.call('rules','import-preview',str(file));aid=n.call('rules','import',str(file),'--revision',str(p['expected_revision']),'--digest',p['digest'],'--confirm')['id'];return aid

def ext_toggle(n,aid,on):
 p=n.call('rules','activation-preview',j({'id':aid,'enabled':on}));return n.call('rules','set-enabled',j({'id':aid,'enabled':on,'expected_revision':p['expected_revision'],'digest':p['digest'],'confirm':True}))

def same_scope(n,rid,sid,rule,other,expected_child):
 x=v.advice(n,rid,sid);assert x['state']=='complete' and x['pending_count']==1,x
 assert {z['rule_id']: z['state'] for z in x['rule_summary']}=={rule:'complete',other:'out_of_scope'},x
 row=next(i for i in x['items'] if i['state']=='pending_review');assert row['child_path']==expected_child and row['ownership_inferred']==False and {s['rule_id'] for s in row['sources']}=={rule},row
 assert not x['actual_t3_precedence_engine'];raw=v.sidecar(n,sid);assert len(raw['rule_projections'])==2 and len(raw['active_receipt'])==2
 # Public response cannot leak raw proofs or labels in anonymous mode.
 anon=v.advice(n,rid,sid,False);assert 'rule_projections' not in anon and all(i['parent_path'] is None and i['child_path'] is None and all(s['parent_path'] is None for s in i['sources']) for i in anon['items'])
 return x

def check(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,a=v.setup(exe,q,base,layout);v.toggle(n,a,rid,sid,True)
 root2,f2,rid2,sid2,ids2,name2,b=second(n,q,base/'scope-two',layout)
 pre=v.req(n,b,rid2,sid2,True);plan=v.tp(n,pre);before=u.snap(n)
 assert len(plan['before_set']['personal'])==1 and u.reject(lambda:v.ta(n,pre,plan,False)) and u.reject(lambda:v.ta(n,pre,plan|{'digest':'0'*64})) and before==u.snap(n)
 v.ta(n,pre,plan);assert u.reject(lambda:v.ta(n,pre,plan));assert len([x for x in d.call(n,'personal-list')['items'] if x['is_enabled']])==2
 for folder in (root,root2):
  workshop=folder/('ExternalWorkshop' if layout=='en' else '外部工坊');workshop.mkdir();(workshop/'Marker.fixture').write_text('inert')
  (workshop/'pyproject.toml').write_text('[project]\nname="fixture"\nversion="1.0"\n');(workshop/'server.py').write_text('# inert; not run\n')
  (workshop/'Launch.exe').write_bytes((root/f.expect['relations'][0]['source']).read_bytes())
 ap=external(n,base,'outside-a');bp=external(n,base,'outside-b','project','self_deployed',.90);ext_toggle(n,ap,True);ext_toggle(n,bp,True)
 assert u.reject(lambda:n.prepare(rid,'--segmented')) and u.reject(lambda:n.call('discovery','prepare',rid,rid2,'--confirm'))
 prior=v.protected(n);s1=v.scan(n,rid);a1=same_scope(n,rid,s1,a,b,names[0]+'/tools/ffmpeg.exe')
 def conflict(sid):
  matches=n.query("select tier,change_type,proposed_asset_json,evidence_json from discovery_candidates where scan_id=? and json_extract(proposed_asset_json,'$.path')=?",(sid,workshop.name));assert len(matches)==1,matches
  tier,change,raw,ev=matches[0];p=json.loads(raw);e=json.loads(ev)
  assert tier=='pending_review' and change=='conflict' and p['kind']=='unknown' and p['rule_conflict'] is True
  assert {z['pack_id'] for z in e if z['source']=='pack'}=={'fixture.outside-a','fixture.outside-b'}
 conflict(s1)
 s2=v.scan(n,rid2);same_scope(n,rid2,s2,b,a,name2+'/tools/ffmpeg.exe');conflict(s2);assert v.protected(n)==prior
 # Deliberately change the other scope's confirmed sample. No filesystem
 # observation of that sample is needed for this selected root to remain valid.
 sample=root/f.expect['relations'][0]['source'];keep=base/'saved-other-sample';sample.rename(keep);shutil.copy2(keep,sample)
 s2=v.scan(n,rid2);same_scope(n,rid2,s2,b,a,name2+'/tools/ffmpeg.exe')
 s1=v.scan(n,rid);unavailable=v.sidecar(n,s1);assert unavailable['state']=='unavailable' and unavailable['pending_count']==0 and v.advice(n,rid,s1)['pending_count']==0,unavailable
 sample.unlink();keep.rename(sample)
 # Rename/replacement may alter the original full V76 stamp. Never assume
 # restored pathname or bytes re-authorize a stale physical proof. The valid
 # other scope continues; the affected rule can still be disabled explicitly.
 restored=v.scan(n,rid);assert v.advice(n,rid,restored)['pending_count']==0
 fresh=v.scan(n,rid2);same_scope(n,rid2,fresh,b,a,name2+'/tools/ffmpeg.exe')
 # Old snapshots and prior markers cannot be silently altered, even when
 # current actual enabled rows look unchanged. Restore only synthetic test DB.
 before=u.snap(n);events=n.query("select id,detail_json from operation_journal where operation_type='rules.active_set_v103' order by rowid")
 assert len(events)==4
 prev=None;after={'packs':[],'personal':[]}
 for eid,raw in events:
  ev=json.loads(raw);assert ev['previous_set_sha256']==prev and ev['before']==after;after=ev['after'];prev=digest(raw)
  base_raw=n.query('select detail_json from operation_journal where id=?',(ev['base_event_id'],))[0][0];assert ev['base_event_sha256']==digest(base_raw)
 assert len(after['personal'])==2 and len(after['packs'])==2
 eid,raw=events[0];bad=json.loads(raw);bad['after']['personal']=[];u.mutate(n,'update operation_journal set detail_json=? where id=?',[canonical(bad),eid]);blocked=u.snap(n);assert u.reject(lambda:n.prepare(rid)) and blocked==u.snap(n);u.mutate(n,'update operation_journal set detail_json=? where id=?',[raw,eid]);assert before==u.snap(n)
 pre=v.req(n,a,rid,sid,False);plan=v.tp(n,pre);job=n.prepare(rid);busy=u.snap(n);assert u.reject(lambda:v.tp(n,pre)) and u.reject(lambda:v.ta(n,pre,plan)) and busy==u.snap(n);n.call('discovery','cancel',job)
 v.toggle(n,a,rid,sid,False);assert v.advice(n,rid2,fresh)['pending_count']==0
 s1=v.scan(n,rid);assert v.sidecar(n,s1)['state']=='out_of_scope';conflict(s1)
 s2=v.scan(n,rid2);x=v.advice(n,rid2,s2);assert x['pending_count']==1 and len(x['rule_summary'])==1 and x['rule_summary'][0]['rule_id']==b;conflict(s2)
 # A tampered disabled approval with valid-looking hex must not become trusted
 # just because the affected rule is no longer active. No new task/session.
 jid,raw=n.query("select id,detail_json from operation_journal where operation_type='rules.personal_advice_toggle' and json_extract(detail_json,'$.draft_id')=? and json_extract(detail_json,'$.enabled')=0",(a,))[0]
 bad=json.loads(raw);assert bad['previous_active_sha256']!='0'*64;bad['previous_active_sha256']='0'*64
 u.mutate(n,'update operation_journal set detail_json=? where id=?',[canonical(bad),jid]);before=u.snap(n);assert u.reject(lambda:n.prepare(rid2)) and before==u.snap(n);u.mutate(n,'update operation_journal set detail_json=? where id=?',[raw,jid])
 ext_toggle(n,bp,False);s2=v.scan(n,rid2);x=v.advice(n,rid2,s2);assert x['pending_count']==1
 pr=n.query("select proposed_asset_json from discovery_candidates where scan_id=? and json_extract(proposed_asset_json,'$.path')=?",(s2,workshop.name));assert json.loads(pr[0][0])['kind']=='package'
 assert v.protected(n)==prior
 # Existing V76 user choice is still distinct; no generic sidecar acceptance.
 edge={'source':name2+'/tools/ffmpeg.exe','target':name2};u.confirmed(n,u.args(s2,ids2,edge));assert n.query('select count(*) from asset_relations')==[(5,)]
 print(j({'layout':layout,'two_real_distinct_scope_drafts_and_approvals':True,'two_T2_coexist_and_different_axis_conflict':True,'no_outer_scope_sample_read_required':True,'other_root_sample_replacement_only_withholds_that_scope':True,'tampered_previous_set_and_disabled_sha_refused':True,'busy_disable_rejected_no_writes':True,'disable_one_other_rule_and_T2_remain':True,'disable_T2_other_still_classifies_and_personal_still_advises':True,'explicit_V76_only':True,'no_auto_owner_asset_or_execution':True}))

def limits(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,a=v.setup(exe,q,base,layout);v.toggle(n,a,rid,sid,True)
 for i in range(2,6):
  root2,f2,rid2,sid2,ids2,name2,b=second(n,q,base/f'scope-{i}',layout)
  if i<=4:v.toggle(n,b,rid2,sid2,True)
  else:
   before=u.snap(n);assert u.reject(lambda:v.tp(n,v.req(n,b,rid2,sid2,True))) and before==u.snap(n)
 for i in range(1,6):
  rid3=external(n,base,f'limit-{i}')
  if i<=4:ext_toggle(n,rid3,True)
  else:
   before=u.snap(n);assert u.reject(lambda:n.call('rules','activation-preview',j({'id':rid3,'enabled':True}))) and before==u.snap(n)
 assert n.query('select source_type,count(*) from recognition_rule_packs where is_enabled=1 group by source_type order by source_type')==[('imported',4),('personal',4)]
 _,_,extra,extra_sid,_,_,_=second(n,q,base/'extra-scope-active-T2',layout,save=False)
 before=u.snap(n);assert u.reject(lambda:d.preview(n,d.req(n,extra,extra_sid))) and before==u.snap(n)
 s1=v.scan(n,rid);x=v.advice(n,rid,s1);assert x['pending_count']==1 and len(x['rule_summary'])==4 and len(v.sidecar(n,s1)['active_receipt'])==4
 print(j({'layout':layout,'four_actual_personal_four_actual_T2_enabled':True,'fifth_actual_draft_and_imported_activation_rejected':True,'actual_scan_8_active_preserves_selected_scope':True,'new_draft_while_external_T2_enabled_rejected_zero_writes':True}))

def same_root_distinct_patterns(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,a=v.setup(exe,q,base,layout);v.toggle(n,a,rid,sid,True)
 other=['PatchA','PatchB','PatchMaybe'] if layout=='en' else ['补丁项目一','补丁项目二','补丁待审']
 parent=root/f.expect['relations'][0]['target']
 for name in other:
  shutil.copytree(parent,root/name);(root/name/'tools'/'ffmpeg.exe').rename(root/name/'tools'/'auxiliary.exe')
 scan=v.scan(n,rid)
 for name in other:v.generic_accept(n,rid,scan,name)
 ids2={Path(p).relative_to(root).as_posix():(aid,did) for aid,did,p in n.query('select asset_id,id,root_path from deployments') if Path(p).is_relative_to(root)}
 for name in other[:2]:u.confirmed(n,u.args(scan,ids2,{'source':name+'/tools/auxiliary.exe','target':name}))
 pre=d.req(n,rid,scan);draft=d.preview(n,pre);assert draft['manifest']['condition']['exact_relative_component_path']=='tools/auxiliary.exe';b=d.save(n,pre,draft)['id'];v.toggle(n,b,rid,scan,True)
 before=v.protected(n);current=v.scan(n,rid);x=v.advice(n,rid,current);assert x['state']=='complete' and x['pending_count']==2 and x['eligible_rules']==2,x
 pending={r['child_path']:{s['rule_id'] for s in r['sources'] if s['state']=='pending_review'} for r in x['items'] if r['state']=='pending_review'}
 assert pending=={names[0]+'/tools/ffmpeg.exe':{a},other[-1]+'/tools/auxiliary.exe':{b}},pending
 # A same-scope rule's fresh proof fails independently; do not display
 # surviving matches as a complete safe aggregation, and expose which rule.
 changed=root/other[-1]/'tools'/'auxiliary.exe';keep=base/'preserved-candidate';changed.rename(keep);shutil.copy2(keep,changed)
 unknown=v.advice(n,rid,current);assert unknown['state']=='unavailable' and unknown['pending_count']==0 and unknown['live_revalidation_failed'] is True and {z['rule_id']:z['state'] for z in unknown['rule_summary']}=={a:'complete',b:'unavailable'},unknown
 assert v.protected(n)==before
 v.toggle(n,b,rid,scan,False);fresh=v.scan(n,rid);assert v.advice(n,rid,fresh)['pending_count']==1 and v.protected(n)==before
 print(j({'layout':layout,'same_scope_two_independent_real_patterns_four_distinct_human_confirmed_samples':True,'two_current_pending_paths_each_retains_own_rule_source':True,'live_failure_bounded_marks_exact_rule_and_withholds_current_group':True,'disable_failed_rule_preserves_other_and_formal_ledger':True}))

def legacy(exe,old,q,base,layout):
 n,root,f,rid,sid,ids,names,a=v.setup(old,q,base,layout);v.toggle(n,a,rid,sid,True)
 old_s=v.scan(n,rid);assert v.advice(n,rid,old_s)['pending_count']==1
 original=n.query("select id,detail_json from operation_journal where operation_type='rules.personal_advice_toggle'");assert len(original)==1 and json.loads(original[0][1])['format']=='personal_component_advice_v102'
 n.exe=exe;assert n.call('upgrade','--confirm')['schema_version']==7;assert v.advice(n,rid,old_s)['pending_count']==0
 new_s=v.scan(n,rid);assert v.advice(n,rid,new_s)['pending_count']==1
 ext=external(n,base,'legacy-external');ext_toggle(n,ext,True);assert v.scan(n,rid)
 v.toggle(n,a,rid,sid,False);assert n.query("select detail_json from operation_journal where id=?",(original[0][0],))==[(original[0][1],)]
 print(j({'layout':layout,'actual_V102_legacy_approval_loaded_without_rewrite':True,'old_sidecar_not_reused_new_rule_set':True,'V103_actual_T2_coexists_with_legacy_personal':True,'new_before_after_set_preserves_old_bytes':True}))
def legacy_disabled_chain(exe,old,q,base,layout):
 n,root,f,rid,sid,ids,names,a=v.setup(old,q,base,layout);v.toggle(n,a,rid,sid,True);v.toggle(n,a,rid,sid,False)
 x=external(n,base,'older-imported');ext_toggle(n,x,True);v.scan(n,rid)
 history=n.query("select id,operation_type,detail_json from operation_journal where operation_type in ('rules.personal_advice_toggle','rules.set_enabled') order by rowid");assert len(history)==3
 assert n.query("select count(*) from operation_journal where operation_type='rules.active_set_v103'")==[(0,)]
 n.exe=exe;assert n.call('upgrade','--confirm')['schema_version']==7;v.scan(n,rid)
 # The real legacy disable contains a prior activation hash; a valid hex lie
 # cannot pass merely because this personal rule is now disabled.
 jid,op,raw=history[1];bad=json.loads(raw);assert bad['previous_active_sha256']==digest(history[0][2]);bad['previous_active_sha256']='0'*64
 u.mutate(n,'update operation_journal set detail_json=? where id=?',[canonical(bad),jid]);before=u.snap(n);assert u.reject(lambda:n.prepare(rid)) and before==u.snap(n);u.mutate(n,'update operation_journal set detail_json=? where id=?',[raw,jid])
 y=external(n,base,'new-imported');ext_toggle(n,y,True);v.scan(n,rid)
 for eid,_,raw in history:assert n.query('select detail_json from operation_journal where id=?',(eid,))==[(raw,)]
 m=json.loads(n.query("select detail_json from operation_journal where operation_type='rules.active_set_v103' order by rowid limit 1")[0][0]);assert len(m['before']['packs'])==1 and len(m['after']['packs'])==2 and m['before']['personal']==[]
 print(j({'layout':layout,'real_legacy_V102_disabled_previous_sha_chain_verified':True,'real_legacy_V85_imported_approval_migrates_without_rewrite':True,'canonical_wrong_legacy_previous_sha_zero_new_task':True}))

if __name__=='__main__':
 exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();old=Path(sys.argv[3]).absolute();d.load_helpers(q)
 for layout in ('en','zh'):
  with tempfile.TemporaryDirectory(prefix='pd-v103-main-') as t:check(exe,q,Path(t),layout)
  with tempfile.TemporaryDirectory(prefix='pd-v103-legacy-') as t:legacy(exe,old,q,Path(t),layout)
  with tempfile.TemporaryDirectory(prefix='pd-v103-same-root-') as t:same_root_distinct_patterns(exe,q,Path(t),layout)
 with tempfile.TemporaryDirectory(prefix='pd-v103-cap-') as t:limits(exe,q,Path(t),'en')
 with tempfile.TemporaryDirectory(prefix='pd-v103-old-chain-') as t:legacy_disabled_chain(exe,old,q,Path(t),'en')
