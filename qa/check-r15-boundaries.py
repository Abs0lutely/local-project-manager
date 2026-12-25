"""R15 original boundary tree and separate offline historical scope.
Strictly no changes to ACL/account, real volume, or existing user files.
Optional actual Win32 sharing denial of a *new* synthetic directory is
different from NTFS ACL permission-denial; clearly label that limit.
"""
import argparse,contextlib,importlib.util,json,os,sqlite3,subprocess
from pathlib import Path
spec=importlib.util.spec_from_file_location('r20tools',Path(__file__).with_name('check-r20-long-path.py'));h=importlib.util.module_from_spec(spec);spec.loader.exec_module(h)
IS_WIN=h.IS_WIN
def safe_base(p):
 assert p.is_absolute() and not p.exists() and p.name.startswith('Pandian-R15-') and '..' not in p.parts
 for par in p.parents:
  st=os.stat(par,follow_symlinks=False);assert par.is_dir() and not par.is_symlink() and not getattr(st,'st_file_attributes',0)&0x400
 p.mkdir()
def create_loop(tree,link):
 path=tree/h.safe_relative(link['relative']);target=tree/h.safe_relative(link['target_relative']);path.parent.mkdir(parents=True,exist_ok=True)
 assert target==path.parent and not path.exists()
 if IS_WIN:
  # Static command, data values only via subprocess-local environment.
  env={**os.environ,'PANDIAN_FIXTURE_LINK':str(path),'PANDIAN_FIXTURE_TARGET':str(target)}
  p=subprocess.run(['powershell.exe','-NoProfile','-NonInteractive','-Command',"$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path $env:PANDIAN_FIXTURE_LINK -Target $env:PANDIAN_FIXTURE_TARGET | Out-Null"],env=env,capture_output=True,timeout=30)
  assert p.returncode==0,p.stderr
  assert os.lstat(path).st_file_attributes&0x400
  return 'new_local_ntfs_junction'
 os.symlink(path.parent,path,target_is_directory=True);assert path.is_symlink();return 'posix_symlink'
@contextlib.contextmanager
def share_block(path):
 """No security descriptor or permission changes. Hold only an exclusive
 read handle to a test directory; verify actual sharing violation on second
 CreateFileW. If unsupported, preserve skip evidence rather than pretend ACL."""
 if not IS_WIN:yield {'active':False,'reason':'not_windows'};return
 import ctypes as C
 from ctypes import wintypes as W
 dll=C.WinDLL('kernel32',use_last_error=True)
 dll.CreateFileW.argtypes=[W.LPCWSTR,W.DWORD,W.DWORD,C.c_void_p,W.DWORD,W.DWORD,W.HANDLE];dll.CreateFileW.restype=W.HANDLE;dll.CloseHandle.argtypes=[W.HANDLE]
 flags=0x02000000|0x00200000
 held=dll.CreateFileW(h.ext(path),0x80000000,0,None,3,flags,None)
 invalid=(None,C.c_void_p(-1).value)
 if held in invalid:yield {'active':False,'reason':'exclusive_read_handle_unavailable','win32_error':C.get_last_error()};return
 try:
  observed=dll.CreateFileW(h.ext(path),0x80000000,1,None,3,flags,None);err=C.get_last_error()
  if observed not in invalid:dll.CloseHandle(observed);yield {'active':False,'reason':'sharing_block_not_effective'};return
  assert err==32,err
  yield {'active':True,'win32_sharing_violation':err,'not_acl_denial':True}
 finally:dll.CloseHandle(held)
def baseline(n,rid):
 return n.query('SELECT last_baseline_scan_id FROM scan_roots WHERE id=?',(rid,))[0][0]
def scan_run(n,rid):
 t=n.call('discovery','prepare',rid,'--confirm')['task_id'];out=n.call('discovery','run',t)
 return out,out['results'][0]
def path_rows(n,sid,tree):
 by={}
 for p,status,reason in n.query('SELECT target_path,status,reason_code FROM scan_coverage WHERE scan_id=?',(sid,)):
  rel=h.normal(p)[len(h.normal(tree)):].lstrip('/') or '.'
  by.setdefault(rel,[]).append((status,reason))
 return by
def ledger(n):
 return n.query("SELECT a.id,a.kind,a.display_name,a.quick_note,d.id,d.root_path,d.root_dir_file_id,e.id,e.program_path,e.requires_review FROM assets a JOIN deployments d ON d.asset_id=a.id JOIN entrypoints e ON e.deployment_id=d.id ORDER BY a.id,e.id")
def case(cli,base,record,layout):
 v=record['before'];want=v['expect'];coverage=want['checks']['coverage'];tree=base/'boundary-tree'
 h.create_tree(tree,v);loop=create_loop(tree,v['links'][0]);n=h.Native(cli,base/'boundary-catalog');rid=n.call('root','add',str(tree),'--depth','32')['root_id']
 n.call('root','set-exclusions',json.dumps({'root_id':rid,'paths':coverage['excluded'],'expected_revision':n.call('health')['global_revision'],'confirm':True}))
 denied=tree/h.safe_relative(coverage['failed'][0])
 with share_block(denied) as block:
  task,s=scan_run(n,rid);sid=s['session_id']
  raw=path_rows(n,sid,tree)
  assert any(a=='excluded' and b=='explicit_user_exclusion' for a,b in raw[coverage['excluded'][0]]),raw
  assert any(a in ('skipped','excluded','failed') and ('reparse' in b or 'symlink' in b or 'link' in b) for a,b in raw[coverage['cycle_not_followed']]),raw
  if block['active']:
   assert any(a=='failed' for a,b in raw[coverage['failed'][0]]),raw
  assert baseline(n,rid) is None and task['coverage_complete']==False
  main=want['main'][0]['path']
  candidates=[json.loads(x[0]) for x in n.query('SELECT proposed_asset_json FROM discovery_candidates WHERE scan_id=?',(sid,))]
  assert any(c['path']==main and c['kind']=='project' for c in candidates),(s,candidates)
  assert not any(c['path'].startswith(coverage['excluded'][0]+'/') for c in candidates)
  assert n.query('SELECT count(*) FROM assets')==[(0,)]
  ex=n.call('discovery','query',json.dumps({'method':'discovery.exclusions','params':{'session_id':sid,'root_id':rid,'include_local_labels':True,'page':1,'page_size':100}}))
  assert any(x['relative_path']==coverage['excluded'][0] and x['reason']=='explicit_user_exclusion' for x in ex['items'])
 # Actual registered scope unavailable after first complete baseline and
 # prepare; move only new isolated fixture root, NOT a real disk/drive.
 ordinary=want['main'][0]['path'];offline=base/'offline-tree'
 partial={'files':[f for f in v['files'] if f['relative'].startswith(ordinary+'/')]}
 h.create_tree(offline,partial);off=h.Native(cli,base/'offline-catalog');rid2=off.call('root','add',str(offline),'--depth','32')['root_id'];t0,s0=scan_run(off,rid2)
 old=baseline(off,rid2);assert old==s0['session_id'] and t0['coverage_complete']==True
 i={'selection':{'session_id':old,'root_id':rid2,'filter':{'kind':'project','include_local_labels':True},'expected_revision':off.call('health')['global_revision']},'action':'accept'}
 p=off.call('review','preview',json.dumps(i));assert p['eligible_before_disk_check']==1
 off.call('review','apply',json.dumps(i|{'digest':p['digest'],'confirm':True}));saved=ledger(off);assert len(saved)==1
 t=off.call('discovery','prepare',rid2,'--confirm')['task_id'];moved=base/'offline-tree-relocated'
 os.rename(h.ext(offline),h.ext(moved))
 try:
  res=off.call('discovery','run',t);s=res['results'][0];sid2=s['session_id']
  assert s['status']=='offline' and baseline(off,rid2)==old and ledger(off)==saved,(res,baseline(off,rid2))
  rows=path_rows(off,sid2,offline);assert any(a=='offline' for a,b in rows['.'])
 finally:os.rename(h.ext(moved),h.ext(offline))
 return {'layout':layout,'actual_windows':IS_WIN,'original_r15_inputs':True,'actual_loop_not_followed':loop,'actual_explicit_exclusion':True,'healthy_original_project_visible':True,'incomplete_root_baseline_not_advanced':True,'sharing_control':block,'acl_permission_denial_verified':False,'offline_registered_scope_loss_actual':True,'physical_drive_detach_verified':False,'old_baseline_asset_entry_preserved':True,'coverage_public_cli_labels':True,'actual_boundary_rows':{key:raw.get(key,[]) for key in [coverage['excluded'][0],coverage['failed'][0],coverage['cycle_not_followed']]},'no_acl_or_real_volume_changes':True}
def main():
 p=argparse.ArgumentParser()
 for k in ('cli','manifest','base'):p.add_argument(k,type=Path)
 a=p.parse_args();base=a.base.absolute();safe_base(base);record=json.loads(a.manifest.read_text(encoding='utf8'));out=[]
 for layout in ('en','zh'):
  d=base/layout;d.mkdir();out.append(case(a.cli.resolve(),d,record[layout],layout))
 print(json.dumps({'passed':2,'cases':out},ensure_ascii=False,indent=2))
if __name__=='__main__':main()
