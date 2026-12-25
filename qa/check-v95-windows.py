"""Independent Windows direct-PE qualification driver. Only the exact hashed
self-authored inert fixture is launched, under a new dedicated test directory.
No real user app, no Python environment download, no ACL/registry changes."""
import argparse,ctypes,hashlib,importlib.util,json,os,shutil,struct,tempfile,subprocess
from pathlib import Path
sp=importlib.util.spec_from_file_location('driver',Path(__file__).with_name('check-at-lib-02.py'));m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
class WinDriver(m.Driver):
 def invoke(self,*a):
  p=subprocess.run([str(self.exe),"--json","--data-dir",str(self.catalog),*map(str,a)],capture_output=True,encoding="utf-8",timeout=90)
  v=json.loads(p.stdout);assert bool(v["ok"])==(p.returncode==0),(a,p.returncode,v);return v
def old_process_finished(pid,ticks):
 # Read-only independent process observation from marker PID + DB creation time.
 # Do not stop, modify, or inspect memory of any process.
 from ctypes import wintypes as W
 k=ctypes.WinDLL('kernel32',use_last_error=True)
 k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
 k.GetProcessTimes.argtypes=[W.HANDLE,ctypes.POINTER(W.FILETIME),ctypes.POINTER(W.FILETIME),ctypes.POINTER(W.FILETIME),ctypes.POINTER(W.FILETIME)];k.GetProcessTimes.restype=W.BOOL
 k.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD];k.WaitForSingleObject.restype=W.DWORD
 k.CloseHandle.argtypes=[W.HANDLE];k.CloseHandle.restype=W.BOOL
 h=k.OpenProcess(0x1000|0x100000,False,pid)
 if not h:return ctypes.get_last_error()==87
 try:
  c,e,sys,user=(W.FILETIME() for _ in range(4))
  if not k.GetProcessTimes(h,ctypes.byref(c),ctypes.byref(e),ctypes.byref(sys),ctypes.byref(user)):return False
  actual=(c.dwHighDateTime<<32)|c.dwLowDateTime
  return actual!=ticks or k.WaitForSingleObject(h,0)==0
 finally:k.CloseHandle(h)
def check(exe,fixture,base,layout,mode):
 n=WinDriver(exe,base);folder=base/('owned app' if layout=='en' else '自有 资格程序');folder.mkdir()
 binary=folder/'fixture.exe';shutil.copy2(fixture,binary);assert sha(binary)==sha(fixture)
 marker=folder/'V95-OWN-MARKER.txt'
 # Reuse formal R14 pinned-single-EXE flow, not the V67 script-only API.
 (folder/'README.md').write_text('Synthetic private qualification project. No executable invocation during scan.',encoding='utf-8')
 (folder/'pyproject.toml').write_text('[project]\nname="v95-inert"\n',encoding='utf-8')
 rid=n.call('root','add',str(folder),'--depth','32')['root_id']
 sid=n.call('discovery','scan',rid,'--confirm')['session_id']
 targets=n.call('review','pin-targets',m.j({'scan_id':sid,'query':'fixture.exe','page':0,'include_local_labels':True}))
 item=next(v for v in targets['items'] if v['relative_path']=='fixture.exe')
 p={'scan_id':sid,'candidate_id':item['candidate_id'],'kind':'cli_tool','independent':True,'expected_revision':n.rev()}
 v=n.call('review','pin-preview',m.j(p));n.call('review','pin-apply',m.j(p|{'digest':v['digest'],'confirm':True}))
 sid=n.call('discovery','scan',rid,'--confirm')['session_id']
 p={'selection':{'session_id':sid,'root_id':rid,'filter':{'kind':'cli_tool','include_local_labels':True},'expected_revision':n.rev()},'action':'accept'}
 v=n.call('review','preview',m.j(p));assert v['new_pinned_executable_entries']==1
 n.call('review','apply',m.j(p|{'digest':v['digest'],'confirm':True}))
 assert n.sql('select count(*) from assets')==[(1,)]
 entry,kind,locked=n.sql('select id,kind,requires_review from entrypoints')[0];assert kind=='executable' and locked==1
 assert not marker.exists()
 conf={'entrypoint_id':entry,'expected_revision':n.rev(),'environment_id':None,'exit_policy':'stop_on_exit','working_dir':str(folder),'args':['fixture literal "quoted" \\',mode]}
 v=n.call('launch','review-preview',m.j(conf));n.call('launch','review-apply',m.j(conf|{'digest':v['digest'],'confirm':True}))
 pr=n.call('launch','start-preview',m.j({'entrypoint_id':entry,'expected_revision':n.rev()}));assert pr['supported_platform'] and not marker.exists()
 before=n.sql('select count(*) from runtime_instances');bad=n.invoke('launch','start',m.j({'entrypoint_id':entry,'expected_revision':n.rev(),'digest':'0'*64,'confirm':True,'wait':True}));assert not bad['ok'] and before==n.sql('select count(*) from runtime_instances') and not marker.exists()
 out=n.invoke('run',entry,'--wait','--confirm','--revision',n.rev(),'--digest',pr['digest'])
 result=out['data'];assert result['status']==('exited' if mode=='ok' else 'failed'),out
 assert marker.exists();pid,=struct.unpack('<I',marker.read_bytes())
 rows=n.sql('select pid,process_start_time,cmdline_fingerprint,status,exit_code,ended_at from runtime_instances')
 assert len(rows)==1 and rows[0][0]==pid and rows[0][1]>0 and len(rows[0][2])==64 and rows[0][-1] is not None
 expected=0 if mode=='ok' else 259 if mode=='exit259' else None
 assert old_process_finished(pid,rows[0][1]),"own PID/FILETIME still active or unverifiable"
 assert result['exit_code']==expected and rows[0][4]==expected and result['cleanup_verified'] and result['timed_out']==(mode=='timeout')
 assert bool(out['ok'])==(mode=='ok')
 assert n.sql('select last_verified_run_at from deployments')==[(None,)] and len(n.call('ps')['items'])==1
 assert n.sql('pragma foreign_key_check')==[]
 return {'layout':layout,'mode':mode,'physical_marker_pid_matches':True,'actual_exit_code':expected,'job_cleanup_reported':True,'external_readonly_pid_filetime_confirmed':True,'no_verified_use_inference':True}
if __name__=='__main__':
 a=argparse.ArgumentParser();a.add_argument('cli',type=Path);a.add_argument('fixture',type=Path);a.add_argument('--fixture-sha',required=True);a.add_argument('--work-root',type=Path,required=True);x=a.parse_args()
 assert os.name=='nt' and x.work_root.is_dir() and x.work_root.is_absolute() and sha(x.fixture)==x.fixture_sha
 root=Path(tempfile.mkdtemp(prefix='V95-owned-fixtures-',dir=x.work_root));results=[]
 for layout in ('en','zh'):
  for mode in ('ok','exit259','timeout'):
   base=root/(layout+'-'+mode);base.mkdir();results.append(check(x.cli,x.fixture,base,layout,mode));print(m.j(results[-1]),flush=True)
 print(m.j({'passed':len(results),'fixtures_preserved':True}),flush=True)
