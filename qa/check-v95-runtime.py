"""Actual CLI/SQLite production gate. Linux does not execute any candidate."""
import argparse,importlib.util,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location('gate',Path(__file__).with_name('check-runtime-gate.py'));at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
def check(exe,base,layout):
 n,target,interp,eid,id,marker=at.fixture(exe,base,layout)
 p={'entrypoint_id':id,'environment_id':eid,'interpreter_path':str(interp),'working_dir':str(target.parent),'args':['中文 参数','quoted "arg"'],'expected_revision':n.rev()}
 before=at.state(n);at.reject(n,'ERR_ENTRY_LOCKED_REVIEW','launch','start-preview',at.m.j({'entrypoint_id':id,'expected_revision':n.rev()}));assert at.state(n)==before
 v=n.call('launch','review-preview',at.m.j(p));assert v['plan']['exit_policy']=='detach_on_exit'
 n.call('launch','review-apply',at.m.j(p|{'digest':v['digest'],'confirm':True}));old=at.state(n)
 at.reject(n,'ERR_RUNTIME_POLICY_UNAVAILABLE','launch','start-preview',at.m.j({'entrypoint_id':id,'expected_revision':n.rev()}));assert at.state(n)==old
 p|={'expected_revision':n.rev(),'exit_policy':'stop_on_exit'}
 v=n.call('launch','review-preview',at.m.j(p));assert v['plan']['exit_policy']=='stop_on_exit' and v['plan']['command']==str(interp);assert at.state(n)==old
 at.reject(n,'ERR_CONFIRM_REQUIRED','launch','review-apply',at.m.j(p|{'digest':v['digest'],'confirm':False}))
 n.call('launch','review-apply',at.m.j(p|{'digest':v['digest'],'confirm':True}))
 req={'entrypoint_id':id,'expected_revision':n.rev()};before=at.state(n);rv=n.call('launch','start-preview',at.m.j(req));assert not rv['will_launch'] and rv['max_wait_ms']==30000 and not rv['supported_platform']
 assert rv['plan']['environment']['interpreter']==str(interp)
 req|={'digest':rv['digest'],'confirm':True,'wait':True}
 for patch,code in [({'confirm':False},'ERR_CONFIRM_REQUIRED'),({'wait':False},'ERR_CONFIRM_REQUIRED'),({'expected_revision':n.rev()+1},'ERR_STALE_REVISION'),({'digest':'0'*64},'ERR_STALE_REVISION'),({},'ERR_RUNTIME_POLICY_UNAVAILABLE')]:
  at.reject(n,code,'launch','start',at.m.j(req|patch));assert at.state(n)==before
 saved=base/'saved-interpreter';interp.rename(saved);msg=at.reject(n,'ERR_ENV_UNAVAILABLE','launch','start',at.m.j(req));assert 'rvc-env' in msg and '不会回退' in msg;saved.rename(interp)
 assert n.call('ps')['items']==[] and at.state(n)==before and not marker.exists()
 return {'layout':layout,'default_detach_unchanged':True,'explicit_stop_policy_saved':True,'preview_zero_write':True,'invalid_receipts_zero_write':True,'linux_denied_no_spawn':True,'missing_explicit_environment_no_fallback':True}
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('exe',type=Path);a=p.parse_args();results=[]
 for layout in ('en','zh'):
  with tempfile.TemporaryDirectory(prefix='pd-v95-') as t:results.append(check(a.exe,Path(t),layout))
 print(at.m.j({'passed':len(results),'cases':results}))
