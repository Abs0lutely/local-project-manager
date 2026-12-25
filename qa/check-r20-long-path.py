"""Same-source scanner + actual CLI/SQLite. Never execute candidate scripts.
Only creates/renames our new isolated fixture paths. Linux is a contract; Windows is R20.
"""
import argparse,base64,hashlib,json,os,sqlite3,subprocess
from pathlib import Path,PurePosixPath
IS_WIN=os.name=='nt'
PREFIX=chr(92)*2+'?'+chr(92)
def ext(p):
 p=Path(p)
 if IS_WIN:
  assert p.is_absolute() and p.drive and not str(p).startswith(PREFIX)
  return PREFIX+str(p).replace('/',chr(92))
 return str(p)
def normal(v):return str(v).replace(chr(92),'/')
def safe_relative(s):
 p=PurePosixPath(s)
 assert not p.is_absolute() and p.parts and all(x not in ('','.','..') and ':' not in x and chr(92) not in x for x in p.parts)
 return p
def sha(b):return hashlib.sha256(b).hexdigest()
def safe_base(p):
 assert p.is_absolute() and not p.exists() and p.name.startswith('Pandian-R20-') and '..' not in p.parts
 for par in p.parents:
  st=os.stat(par,follow_symlinks=False)
  assert par.is_dir() and not par.is_symlink() and not getattr(st,'st_file_attributes',0)&0x400
 p.mkdir()
def create_tree(tree,record):
 os.makedirs(ext(tree),exist_ok=False)
 for f in record['files']:
  p=tree/safe_relative(f['relative']);raw=base64.b64decode(f['base64'],validate=True);assert sha(raw)==f['sha256']
  os.makedirs(ext(p.parent),exist_ok=True)
  with open(ext(p),'xb') as handle:handle.write(raw)
def physical(p):
 if not IS_WIN:
  s=os.stat(ext(p),follow_symlinks=False);return {'volume_id':f'dev-{s.st_dev:x}','file_id':f'{s.st_ino:x}'}
 import ctypes as C
 from ctypes import wintypes as W
 class Info(C.Structure):
  _fields_=[('attr',W.DWORD),('creation',W.FILETIME),('access',W.FILETIME),('write',W.FILETIME),('volume',W.DWORD),('size_hi',W.DWORD),('size_lo',W.DWORD),('links',W.DWORD),('id_hi',W.DWORD),('id_lo',W.DWORD)]
 k=C.WinDLL('kernel32',use_last_error=True);k.CreateFileW.argtypes=[W.LPCWSTR,W.DWORD,W.DWORD,C.c_void_p,W.DWORD,W.DWORD,W.HANDLE];k.CreateFileW.restype=W.HANDLE
 k.GetFileInformationByHandle.argtypes=[W.HANDLE,C.POINTER(Info)];k.GetFileInformationByHandle.restype=W.BOOL;k.CloseHandle.argtypes=[W.HANDLE]
 handle=k.CreateFileW(ext(p),0x80,7,None,3,0x00200000|0x02000000,None);assert handle not in (None,C.c_void_p(-1).value)
 try:
  x=Info();assert k.GetFileInformationByHandle(handle,C.byref(x)) and not x.attr&0x400
  return {'volume_id':f'win-{x.volume:08x}','file_id':f'{((x.id_hi<<32)|x.id_lo):016x}'}
 finally:k.CloseHandle(handle)
class Native:
 def __init__(self,exe,catalog):self.exe=exe;self.catalog=catalog;catalog.mkdir();self.call('init')
 def call(self,*args):
  p=subprocess.run([str(self.exe),'--json','--data-dir',str(self.catalog),*map(str,args)],capture_output=True,encoding='utf-8',timeout=120)
  v=json.loads(p.stdout)
  if not v['ok']:raise ValueError(v)
  return v['data']
 def query(self,s,args=()):
  import contextlib
  with contextlib.closing(sqlite3.connect(self.catalog/'catalog.sqlite3')) as c:return c.execute(s,args).fetchall()
 def scan(self,rid):
  t=self.call('discovery','prepare',rid,'--confirm')['task_id'];r=self.call('discovery','run',t)['results'][0];assert r['status']=='completed',r;return r['session_id']
def scanner_run(scanner,tree,stage,depth):
 stage.mkdir();p=subprocess.run([str(scanner),'--root',str(tree),'--stage',str(stage),'--depth',str(depth)],capture_output=True,encoding='utf-8',timeout=120)
 try:v=json.loads(p.stdout)
 except Exception:raise RuntimeError(f'scanner rc={p.returncode}, stderr={p.stderr[-500:]}')
 return p.returncode,v
def case(cli,scanner,base,record,layout):
 tree=base/'tree';create_tree(tree,record)
 want=record['expect'];project=tree/safe_relative(want['main'][0]['path']);readme=tree/safe_relative(want['checks']['long_readme']);entry=tree/safe_relative(want['entries'][0]['path'])
 length=len(str(readme).encode('utf-16-le'))//2;assert length>260 and len(want['checks']['long_readme'].encode('utf-16-le'))//2>=310
 expected_readme=next(f for f in record['files'] if f['relative']==want['checks']['long_readme'])
 rc,raw=scanner_run(scanner,tree,base/'stage',32);assert rc==0 and raw['run']['status']=='completed' and not raw['run']['incomplete'],raw['coverage']
 obs={v['path']:v for v in raw['observations']};o=obs[want['checks']['long_readme']]
 text=base64.b64decode(expected_readme['base64']).decode('utf-8')
 assert o['text']==text and o['details']['content_sha256']==expected_readme['sha256'] and not o['details']['content_truncated']
 assert o['identity']==physical(readme) and obs[want['main'][0]['path']]['identity']==physical(project) and obs[want['entries'][0]['path']]['identity']==physical(entry)
 assert all(not v['path'].startswith(PREFIX) for v in raw['observations'])
 if IS_WIN:assert o['details']['windows_extended_path_used'] is True
 else:assert 'windows_extended_path_used' not in o['details']
 rc,short=scanner_run(scanner,tree,base/'shallow-stage',3);assert short['run']['incomplete'] and not any(v['path']==want['checks']['long_readme'] for v in short['observations'])
 assert any(v['status']=='depth_limited' for v in short['coverage'])
 if IS_WIN:
  badstage=base/'external-prefix-stage';badstage.mkdir()
  bad=subprocess.run([str(scanner),'--root',ext(tree),'--stage',str(badstage),'--depth','32'],capture_output=True,encoding='utf8',timeout=60)
  assert bad.returncode!=0,'external device-prefix root must not be accepted'
 n=Native(cli,base/'catalog');rid=n.call('root','add',str(tree),'--depth','32')['root_id'];sid=n.scan(rid)
 assert n.query('SELECT count(*) FROM assets')==[(0,)]
 rows=n.query("SELECT proposed_asset_json,id FROM discovery_candidates WHERE scan_id=? AND tier='auto_recommended'",(sid,))
 assert len(rows)==1
 candidate=json.loads(rows[0][0]);assert candidate['path']==want['main'][0]['path'] and candidate['kind']=='project'
 assert candidate['identity']==physical(project) and any(e['path']==want['entries'][0]['path'] and e['role']=='primary' and e['requires_review'] for e in candidate['entries'])
 def intent():
  return {'selection':{'session_id':sid,'root_id':rid,'filter':{'kind':'project','include_local_labels':True},'expected_revision':n.call('health')['global_revision']},'action':'accept'}
 i=intent();p=n.call('review','preview',json.dumps(i));assert p['eligible_before_disk_check']==1
 def apply(i,p):return n.call('review','apply',json.dumps(i|{'digest':p['digest'],'confirm':True}))
 # Replace only the synthetic project directory with an identical new inode,
 # no deletion. This must not register the changed root. Move both generated
 # directories outside the scanned root when displaced; restore original.
 old=base/'old-project';replacement=base/'replacement-project'
 os.rename(ext(project),ext(old))
 os.makedirs(ext(project),exist_ok=False)
 for f in record['files']:
  relative=PurePosixPath(f['relative']).relative_to(want['main'][0]['path'])
  p2=project/relative;os.makedirs(ext(p2.parent),exist_ok=True)
  with open(ext(p2),'xb') as h:h.write(base64.b64decode(f['base64']))
 try:
  failed=apply(i,p);assert not failed['succeeded'] and failed['failed']
  assert n.query('SELECT count(*) FROM assets')==[(0,)]
 finally:
  os.rename(ext(project),ext(replacement));os.rename(ext(old),ext(project))
 i=intent();p=n.call('review','preview',json.dumps(i));a=apply(i,p);assert len(a['succeeded'])==1
 aid=a['succeeded'][0]['asset_id'];db=n.query('SELECT d.id,d.root_path,d.canonical_path,d.root_dir_file_id,e.program_path,e.role,e.requires_review,e.is_preferred FROM deployments d JOIN entrypoints e ON e.deployment_id=d.id WHERE d.asset_id=?',(aid,))
 assert len(db)==1;v=db[0];assert normal(v[1])==normal(project) and normal(v[2])==normal(project) and v[3]==physical(project)['file_id'] and normal(v[4])==normal(entry) and v[5:]==('primary',1,0)
 detail=n.call('asset','show',aid);loc=detail['locations'][0];assert normal(loc['root_path'])==normal(project) and normal(loc['entrypoints'][0]['program_path'])==normal(entry)
 assert not any(str(x).startswith(PREFIX) for x in [v[1],v[2],v[4],loc['root_path'],loc['entrypoints'][0]['program_path']])
 sid2=n.scan(rid);assert sid2!=sid and n.query('SELECT d.id,d.root_path,d.canonical_path,d.root_dir_file_id,e.program_path,e.role,e.requires_review,e.is_preferred FROM deployments d JOIN entrypoints e ON e.deployment_id=d.id WHERE d.asset_id=?',(aid,))==db
 assert sha(open(ext(readme),'rb').read())==expected_readme['sha256']
 return {'layout':layout,'actual_windows':IS_WIN,'absolute_readme_utf16':length,'original_r20':True,'actual_readme_text_and_bytes_sha256':expected_readme['sha256'],'native_extended_read_marker':o['details'].get('windows_extended_path_used',False),'observed_three_physical_ids_match':True,'shallow_unknown':True,'explicit_external_device_root_rejected':IS_WIN,'formal_one_project_one_locked_entry':True,'ordinary_display_paths_exact':True,'replaced_same_bytes_root_rejected':True,'repeat_sql_unchanged':True,'zero_candidate_execution':True}
def main():
 p=argparse.ArgumentParser()
 for k in ('cli','scanner','manifest','base'):p.add_argument(k,type=Path)
 a=p.parse_args();base=a.base.absolute();safe_base(base);record=json.loads(a.manifest.read_text(encoding='utf8'));out=[]
 for layout in ('en','zh'):
  d=base/layout;d.mkdir();out.append(case(a.cli.resolve(),a.scanner.resolve(),d,record[layout],layout))
 print(json.dumps({'platform':os.name,'passed':2,'cases':out},ensure_ascii=False,indent=2))
if __name__=='__main__':main()
