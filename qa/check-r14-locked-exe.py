"""Actual R14 public review flow, explicit self executable entry and legacy repair.
Never execute the candidate. Linux is an original fixture contract only.
"""
import argparse,base64,hashlib,importlib.util,json,os,sqlite3,subprocess
from pathlib import Path
spec=importlib.util.spec_from_file_location('r20tools',Path(__file__).with_name('check-r20-long-path.py'))
h=importlib.util.module_from_spec(spec);spec.loader.exec_module(h)
IS_WIN=h.IS_WIN
def safe_base(p):
 assert p.is_absolute() and not p.exists() and p.name.startswith('Pandian-R14-') and '..' not in p.parts
 for par in p.parents:
  st=os.stat(par,follow_symlinks=False);assert par.is_dir() and not par.is_symlink() and not getattr(st,'st_file_attributes',0)&0x400
 p.mkdir()
def read(p):
 with open(h.ext(p),'rb') as f:return f.read()
def write_new(p,b):
 with open(h.ext(p),'xb') as f:f.write(b)
def same_pin(n,sid,path):
 t=n.call('review','pin-targets',json.dumps({'scan_id':sid,'query':Path(path).name,'page':0,'include_local_labels':True}))
 row=next(v for v in t['items'] if v['relative_path']==path)
 req={'scan_id':sid,'candidate_id':row['candidate_id'],'kind':'cli_tool','independent':True,'expected_revision':n.call('health')['global_revision']}
 pre=n.call('review','pin-preview',json.dumps(req))
 return n.call('review','pin-apply',json.dumps(req|{'digest':pre['digest'],'confirm':True}))
def undo(n,res):
 return n.call('review','undo',json.dumps({'batch_id':res['batch_id'],'expected_revision':res['global_revision'],'confirm':True}))
def scan(n,rid,native_pe=False):
 flags=['--windows-installation'] if native_pe else []
 t=n.call('discovery','prepare',rid,'--confirm',*flags)['task_id'];r=n.call('discovery','run',t)['results'][0]
 assert r['status']=='completed',r
 return r['session_id']
def candidate(n,sid,path):
 rows=n.query('SELECT proposed_asset_json,tier,change_type FROM discovery_candidates WHERE scan_id=?',(sid,))
 x=[(json.loads(v),tier,ch) for v,tier,ch in rows if json.loads(v)['path']==path];assert len(x)==1,x;return x[0]
def intent(n,sid,rid,kind='cli_tool'):
 return {'selection':{'session_id':sid,'root_id':rid,'filter':{'kind':kind,'include_local_labels':True},'expected_revision':n.call('health')['global_revision']},'action':'accept'}
def preview(n,i):return n.call('review','preview',json.dumps(i))
def apply(n,i,p,confirm=True):return n.call('review','apply',json.dumps(i|{'digest':p['digest'],'confirm':confirm}))
def counts(n):return [n.query('SELECT count(*) FROM '+t)[0][0] for t in ('assets','deployments','entrypoints','user_overrides')]
def ledger(n):
 return n.query('SELECT a.id,a.kind,a.display_name,a.quick_note,a.revision,d.id,d.root_path,d.canonical_path,d.root_dir_file_id,d.delivery_form FROM assets a JOIN deployments d ON a.id=d.asset_id ORDER BY a.id')
def entry(n):
 return n.query('SELECT id,deployment_id,role,kind,program_path,working_dir,requires_review,is_preferred,target_file_id,created_by,args_json,pre_launch_hook,post_launch_hook FROM entrypoints ORDER BY id')
def check_entry(n,target,aid):
 a=ledger(n)[0];assert a[0]==aid and a[1]=='cli_tool' and a[9]=='single_file' and h.normal(a[6])==h.normal(target) and a[8]==h.physical(target)['file_id']
 e=entry(n);assert len(e)==1,e
 v=e[0];assert v[1]==a[5] and v[2:4]==('primary','executable') and h.normal(v[4])==h.normal(target) and h.normal(v[5])==h.normal(target.parent) and v[6:]==(1,0,h.physical(target)['file_id'],'user','[]',None,None),v
 loc=n.call('asset','show',aid)['locations'][0];assert loc['entry_count']==1 and loc['review_required_count']==1 and h.normal(loc['entrypoints'][0]['program_path'])==h.normal(target)
 return e
def rejected(fn):
 try:r=fn()
 except ValueError:return True
 return isinstance(r,dict) and not r.get('succeeded') and bool(r.get('failed'))
def actual_product(path):
 if not IS_WIN:return None
 import ctypes as C
 from ctypes import wintypes as W
 dll=C.WinDLL('version',use_last_error=True)
 dll.GetFileVersionInfoSizeW.argtypes=[W.LPCWSTR,C.POINTER(W.DWORD)];dll.GetFileVersionInfoSizeW.restype=W.DWORD
 dll.GetFileVersionInfoW.argtypes=[W.LPCWSTR,W.DWORD,W.DWORD,C.c_void_p];dll.GetFileVersionInfoW.restype=W.BOOL
 dll.VerQueryValueW.argtypes=[C.c_void_p,W.LPCWSTR,C.POINTER(C.c_void_p),C.POINTER(W.UINT)];dll.VerQueryValueW.restype=W.BOOL
 n=dll.GetFileVersionInfoSizeW(str(path),None);assert n>0 and n<1024*1024
 buf=C.create_string_buffer(n);assert dll.GetFileVersionInfoW(str(path),0,n,buf)
 out={}
 for label in ('ProductName','CompanyName','ProductVersion','FileVersion'):
  ptr=C.c_void_p();size=W.UINT();key=chr(92)+'StringFileInfo'+chr(92)+'040904b0'+chr(92)+label
  assert dll.VerQueryValueW(buf,key,C.byref(ptr),C.byref(size)) and 0<size.value<256
  out[label]=C.wstring_at(ptr,size.value).rstrip('\0')
 return out
def expected_metadata(m,oracle):
 if IS_WIN:assert m['ProductName']==oracle['product_name'] and m['CompanyName']==oracle['publisher'] and m['FileVersion']==oracle['file_version']
def case(cli,base,layout,record,real_pe=None,legacy=None):
 before=record['before'];after=record['after'];path=before['expect']['checks']['manual_decision_retained'];tree=base/'tree'
 h.create_tree(tree,before);target=tree/h.safe_relative(path)
 raw_before=read(target);raw_after=base64.b64decode(next(f['base64'] for f in after['files'] if f['relative']==path))
 # The conflict fence deliberately works even without scanning unrelated OS registration.
 # Actual distinct PE ProductName is independently read through Win32 VersionInfo.
 native_pe=False
 if real_pe is not None:
  raw_before=read(real_pe/'original.exe');raw_after=read(real_pe/'replacement.exe')
  with open(h.ext(target),'wb') as f:f.write(raw_before)
  original_meta=actual_product(target);expected_metadata(original_meta,before['provider']['pe'][0])
 else:original_meta=None
 orig=h.physical(target)
 n=h.Native(legacy or cli,base/'catalog');rid=n.call('root','add',str(tree),'--depth','32')['root_id'];sid=scan(n,rid,native_pe)
 assert counts(n)==[0,0,0,0]
 # Explicit change then undo of the original human independent pin, then pin again.
 pinned=same_pin(n,sid,path);assert counts(n)==[0,0,0,1]
 undo(n,pinned);assert counts(n)==[0,0,0,0]
 sid=scan(n,rid,native_pe);same_pin(n,sid,path);sid=scan(n,rid,native_pe)
 c,t,ch=candidate(n,sid,path)
 assert c['kind']=='cli_tool' and c['delivery_form']=='single_file' and c['entries']==[] and c['manual_decision']['state']=='retained_same_identity' and c['identity']==orig and c['owner'] is None,(c,t,ch)
 i=intent(n,sid,rid);p=preview(n,i);assert p['eligible_before_disk_check']==1,p
 if legacy:
  res=apply(n,i,p);assert counts(n)==[1,1,0,1];aid=res['succeeded'][0]['asset_id']
  a=ledger(n)[0];n.call('asset','edit',aid,str(a[4]),json.dumps({'quick_note':'Synthetic R14 preserved note'}));old=ledger(n);old_origin=n.query("SELECT source_origin_json FROM deployments")
  # Switching the executable must NOT silently alter the old catalog.
  n.exe=cli;assert counts(n)==[1,1,0,1] and ledger(n)==old
  sid=scan(n,rid,native_pe);i=intent(n,sid,rid);p=preview(n,i)
  assert p['repair_missing_pinned_entries']==1 and p['new_pinned_executable_entries']==0 and counts(n)==[1,1,0,1],p
  res=apply(n,i,p);assert res['succeeded'][0]['repaired_existing_entry'] and counts(n)==[1,1,1,1] and ledger(n)==old and n.query("SELECT source_origin_json FROM deployments")==old_origin
  check_entry(n,target,aid)
  # Older CLI must not silently undo a new-version missing-entry repair.
  n.exe=legacy;assert rejected(lambda:undo(n,res));n.exe=cli
  undo(n,res);assert counts(n)==[1,1,0,1] and ledger(n)==old and n.query("SELECT source_origin_json FROM deployments")==old_origin
  i=intent(n,sid,rid);p=preview(n,i);assert p['repair_missing_pinned_entries']==1;p2=apply(n,i,p);assert counts(n)==[1,1,1,1] and ledger(n)==old
 else:
  assert p['new_pinned_executable_entries']==1 and p['repair_missing_pinned_entries']==0,p
  assert rejected(lambda:apply(n,i,p,False)) and rejected(lambda:apply(n,i,p|{'digest':'0'*64}))
  # Actual physical same-byte replacement between preview and apply is rejected.
  old=base/'old-pre-confirm.exe';fake=base/'replacement-pre-confirm.exe'
  os.rename(h.ext(target),h.ext(old));write_new(target,raw_before)
  try:assert h.physical(target)!=orig and rejected(lambda:apply(n,i,p)) and counts(n)==[0,0,0,1]
  finally:os.rename(h.ext(target),h.ext(fake));os.rename(h.ext(old),h.ext(target))
  # A directory misleadingly named EXE is not an ordinary file.
  i=intent(n,sid,rid);p=preview(n,i);old_dir=base/'old-before-directory.exe';fake_dir=base/'replacement-directory.exe'
  os.rename(h.ext(target),h.ext(old_dir));os.mkdir(h.ext(target))
  try:assert rejected(lambda:apply(n,i,p)) and counts(n)==[0,0,0,1]
  finally:os.rename(h.ext(target),h.ext(fake_dir));os.rename(h.ext(old_dir),h.ext(target))
  # A stale preview following a new scan cannot re-use the prior receipt.
  i=intent(n,sid,rid);p=preview(n,i);sid=scan(n,rid,native_pe);assert rejected(lambda:apply(n,i,p)) and counts(n)==[0,0,0,1]
  i=intent(n,sid,rid);p=preview(n,i);res=apply(n,i,p);assert len(res['succeeded'])==1 and res['succeeded'][0]['created_locked_pinned_entry'] and counts(n)==[1,1,1,1],res
  aid=res['succeeded'][0]['asset_id'];check_entry(n,target,aid)
  provenance=json.loads(n.query("SELECT source_origin_json FROM deployments WHERE asset_id=?",(aid,))[0][0]);assert provenance["source"]=="explicit_pinned_single_executable_v74" and provenance["physical_identity"]==orig and provenance["explicit_user_confirmation"] and not provenance["runtime_verified"]
  undo(n,res);assert counts(n)==[0,0,0,1]
  i=intent(n,sid,rid);p=preview(n,i);res=apply(n,i,p);aid=res['succeeded'][0]['asset_id'];check_entry(n,target,aid)
  a=ledger(n)[0];n.call('asset','edit',aid,str(a[4]),json.dumps({'quick_note':'Synthetic R14 preserved note'}))
 saved=ledger(n);saved_entries=check_entry(n,target,aid);assert saved[0][3]=='Synthetic R14 preserved note'
 sid=scan(n,rid,native_pe);c,t,ch=candidate(n,sid,path);assert c['manual_decision']['state']=='retained_same_identity' and c['identity']==orig and ledger(n)==saved and entry(n)==saved_entries
 # No duplicate entry on same identity cross-round.
 i=intent(n,sid,rid)
 try:
  p=preview(n,i)
  assert p['new_pinned_executable_entries']==0 and p['repair_missing_pinned_entries']==0
  if p['eligible_before_disk_check']:apply(n,i,p)
 except ValueError:pass
 assert counts(n)==[1,1,1,1] and ledger(n)==saved and entry(n)==saved_entries
 # Original after fixture: same path, different physical identity. Actual
 # optional PE bytes also carry the different original oracle ProductName.
 os.rename(h.ext(target),h.ext(base/'original-displaced.exe'));write_new(target,raw_after)
 new=h.physical(target);assert new!=orig
 replacement_meta=actual_product(target) if real_pe is not None else None
 if real_pe is not None:expected_metadata(replacement_meta,after['provider']['pe'][0]);assert not IS_WIN or replacement_meta['ProductName']!=original_meta['ProductName']
 sid=scan(n,rid,native_pe);c,t,ch=candidate(n,sid,path)
 assert t=='pending_review' and ch=='conflict' and c['manual_decision']['state']=='prior_path_identity_changed' and c['manual_decision']['retained_for_old_identity'] and c['suggestion_diff']['prior_decision_not_inherited'] and c['suggestion_diff']['requires_review'],(c,t,ch)
 panel=n.call('discovery','query',json.dumps({'method':'discovery.list','params':{'session_id':sid,'root_id':rid,'filter':{'include_local_labels':True}}}))
 assert any(x['change_type']=='conflict' and x['requires_review'] for x in panel['items'])
 i=intent(n,sid,rid,c['kind'])
 try:p=preview(n,i);assert p['eligible_before_disk_check']==0;assert rejected(lambda:apply(n,i,p))
 except ValueError:pass
 assert counts(n)==[1,1,1,1] and ledger(n)==saved and entry(n)==saved_entries and saved_entries[0][8]==orig['file_id'] and saved_entries[0][8]!=new['file_id']
 return {'layout':layout,'platform':os.name,'fixture_variant':'real_pe' if real_pe else 'frozen_inert_bytes','legacy_explicit_repair':bool(legacy),'original_physical_identity':orig,'replacement_physical_identity':new,'original_product':original_meta,'replacement_product':replacement_meta,'explicit_pin_and_undo':True,'actual_one_asset_one_deployment_one_locked_entry':True,'actual_target_file_id_stays_old':True,'same_identity_cross_round':True,'same_path_new_identity_review_conflict':True,'old_note_and_ledger_unchanged':True,'no_execution':True}
def main():
 p=argparse.ArgumentParser()
 for k in ('cli','manifest','base'):p.add_argument(k,type=Path)
 p.add_argument('--legacy',type=Path);p.add_argument('--real-pe',type=Path)
 a=p.parse_args();base=a.base.absolute();safe_base(base);records=json.loads(a.manifest.read_text(encoding='utf8'));out=[]
 for layout in ('en','zh'):
  for variant,real,legacy in [('original',None,None)]+([('real-pe',a.real_pe,None)] if a.real_pe else [])+([('legacy',None,a.legacy.resolve())] if a.legacy else []):
   d=base/f'{layout}-{variant}';d.mkdir();out.append(case(a.cli.resolve(),d,layout,records[layout],real.resolve() if real else None,legacy))
 print(json.dumps({'passed':len(out),'cases':out},ensure_ascii=False,indent=2))
if __name__=='__main__':main()
