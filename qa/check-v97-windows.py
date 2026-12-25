"""Windows V97 port qualification. Actual self-authored PE and own test socket only. No user program, traffic, ACL/registry changes."""
import argparse,ctypes,hashlib,importlib.util,json,os,shutil,struct,tempfile,subprocess,socket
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
def check(exe,fixture,base,layout):
 n=WinDriver(exe,base);folder=base/('owned app' if layout=='en' else '自有 资格程序');folder.mkdir()
 binary=folder/'fixture.exe';shutil.copy2(fixture,binary);assert sha(binary)==sha(fixture)
 marker=folder/'V97-OWN-MARKER.bin'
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

 host='127.0.0.1' if layout=='en' else '::1';family=socket.AF_INET if layout=='en' else socket.AF_INET6
 # A self-owned bound TCP socket only; no traffic or other process control.
 with socket.socket(family,socket.SOCK_STREAM) as occupied:
  if family==socket.AF_INET6:occupied.setsockopt(socket.IPPROTO_IPV6,socket.IPV6_V6ONLY,1)
  occupied.bind((host,0));port=occupied.getsockname()[1]
  args=['--host',host,'--port',str(port),'literal','constant']
  conf={'entrypoint_id':entry,'expected_revision':n.rev(),'environment_id':None,'exit_policy':'stop_on_exit','working_dir':str(folder),'args':args,'port_binding':{'protocol':'tcp','address':host,'port':port,'port_arg_index':3,'address_arg_index':1,'allow_override':True,'user_declared':True}}
  v=n.call('launch','review-preview',m.j(conf));n.call('launch','review-apply',m.j(conf|{'digest':v['digest'],'confirm':True}))
  q={'entrypoint_id':entry,'expected_revision':n.rev()};before=n.sql('select * from entrypoints');pr=n.call('launch','start-preview',m.j(q));check=pr['port_check'];assert pr['supported_platform'] and not marker.exists()
  # On Windows 10013 is intentionally unknown; it never gets called occupied.
  assert check['state'] in ('conflict','unknown') and pr['digest'] is None,(layout,check)
  if check['state']=='conflict':assert check['os_error']==10048
  else:assert check['code']=='ERR_PORT_BIND_UNVERIFIED'
  assert n.sql('select * from entrypoints')==before and not n.sql('select * from runtime_instances')
  suggestion=check.get('suggested_port')
  if suggestion is None:
   with socket.socket(family,socket.SOCK_STREAM) as other:
    if family==socket.AF_INET6:other.setsockopt(socket.IPPROTO_IPV6,socket.IPV6_V6ONLY,1)
    other.bind((host,0));suggestion=other.getsockname()[1]
  assert suggestion!=port
  q=q|{'override_port':suggestion};pr2=n.call('launch','start-preview',m.j(q));assert pr2['port_check']['state']=='available_at_probe',pr2
  assert pr2['plan']['argv']==args[:3]+[str(suggestion)]+args[4:] and not pr2['port_check']['reserved']
  bad=n.invoke('launch','start',m.j(q|{'digest':pr2['digest'],'confirm':False,'wait':True}));assert not bad['ok'] and not marker.exists() and not n.sql('select * from runtime_instances')
  out=n.call('launch','start',m.j(q|{'digest':pr2['digest'],'confirm':True,'wait':True}))
  assert out['status']=='exited' and out['exit_code']==0 and out['cleanup_verified'],out
  pid,actual,v6=struct.unpack('<III',marker.read_bytes());assert actual==suggestion and bool(v6)==(layout=='zh')
  row=n.sql('select pid,process_start_time,bound_port,resolved_url from runtime_instances')[0]
  assert row[0]==pid and old_process_finished(pid,row[1]) and row[2:]==(None,None)
  assert occupied.getsockname()[1]==port and n.sql('select expected_port from entrypoints')==[(port,)]
  # Main actual listener cannot have been affected by temporary launch.
  second=n.call('launch','start-preview',m.j({'entrypoint_id':entry,'expected_revision':n.rev()}));assert second['port_check']['state'] in ('conflict','unknown')
  change={'entrypoint_id':entry,'expected_revision':n.rev(),'new_port':suggestion};pv=n.call('launch','port-permanent-preview',m.j(change));assert not pv['will_edit_disk'] and not pv['will_launch']
  result=n.call('launch','port-permanent-apply',m.j(change|{'digest':pv['digest'],'confirm':True}));assert n.sql('select expected_port from entrypoints')==[(suggestion,)]
  undo={'entrypoint_id':entry,'expected_revision':n.rev(),'journal_id':result['journal_id']};uv=n.call('launch','port-undo-preview',m.j(undo));n.call('launch','port-undo-apply',m.j(undo|{'digest':uv['digest'],'confirm':True}));assert n.sql('select expected_port from entrypoints')==[(port,)]
  assert occupied.getsockname()[1]==port and n.sql('pragma foreign_key_check')==[] and sha(binary)==sha(fixture)
 return {'layout':layout,'actual_WinSock_original_error':check.get('os_error'),'original_state':check['state'],'actual_own_PE_temporary_port_marker':True,'original_socket_still_bound':True,'permanent_actual_ledger_and_undo':True,'original_PE_bytes_unchanged':True,'no_unowned_process_control':True}
if __name__=='__main__':
 a=argparse.ArgumentParser();a.add_argument('cli',type=Path);a.add_argument('fixture',type=Path);a.add_argument('--fixture-sha',required=True);a.add_argument('--work-root',type=Path,required=True);x=a.parse_args()
 assert os.name=='nt' and x.work_root.is_dir() and x.work_root.is_absolute() and sha(x.fixture)==x.fixture_sha
 root=Path(tempfile.mkdtemp(prefix='V97-owned-fixtures-',dir=x.work_root));results=[]
 for layout in ('en','zh'):
  base=root/layout;base.mkdir();results.append(check(x.cli,x.fixture,base,layout));print(m.j(results[-1]),flush=True)
 print(m.j({'passed':len(results),'confirmed_10048_conflicts':sum(x['original_state']=='conflict' for x in results),'fixtures_preserved':True}),flush=True)
