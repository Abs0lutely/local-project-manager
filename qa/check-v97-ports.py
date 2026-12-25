"""Actual default production CLI+SQLite qualification. Only self-created inert
fixture; no candidate execution. Win bind and actual launch remain separate."""
import argparse, importlib.util, tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location('gate',Path(__file__).with_name('check-runtime-gate.py'));at=importlib.util.module_from_spec(sp);sp.loader.exec_module(at)
def check(exe,base,layout):
 n,target,interpreter,eid,id,marker=at.fixture(exe,base,layout)
 host='127.0.0.1' if layout=='en' else '::1'
 args=['--host',host,'--port','7860','literal','7860']
 p={'entrypoint_id':id,'environment_id':eid,'interpreter_path':str(interpreter),'working_dir':str(target.parent),'args':args,'exit_policy':'stop_on_exit','expected_revision':n.rev(),'port_binding':{'protocol':'tcp','address':host,'port':7860,'address_arg_index':1,'port_arg_index':3,'allow_override':True,'user_declared':True}}
 old=at.state(n)
 for patch in ({'protocol':'udp'},{'address':'localhost'},{'address':'0.0.0.0'},{'address':'::'},{'port':0},{'port':65536},{'port':9999},{'port_arg_index':1},{'address_arg_index':3},{'allow_override':False},{'user_declared':False}):
  bad=dict(p,port_binding=dict(p['port_binding'],**patch));at.reject(n,'ERR_PORT_BINDING_UNVERIFIED','launch','review-preview',at.m.j(bad));assert at.state(n)==old
 v=n.call('launch','review-preview',at.m.j(p)); assert v['plan']['args']==args and v['plan']['argv']==[str(target)]+args;assert at.state(n)==old
 at.reject(n,'ERR_CONFIRM_REQUIRED','launch','review-apply',at.m.j(p|{'digest':v['digest'],'confirm':False}));assert at.state(n)==old
 n.call('launch','review-apply',at.m.j(p|{'digest':v['digest'],'confirm':True}));original=at.state(n)
 assert n.sql('select expected_port from entrypoints')==[(7860,)]
 q={'entrypoint_id':id,'expected_revision':n.rev(),'override_port':7861}; tmp=n.call('launch','start-preview',at.m.j(q)); assert tmp['plan']['args']==args[:3]+['7861']+args[4:] and tmp['plan']['argv'][4]=='7861' and tmp['plan']['argv'][-1]=='7860';assert not tmp['supported_platform'] and tmp['port_check']['state']=='platform_unavailable';assert at.state(n)==original
 at.reject(n,'ERR_RUNTIME_POLICY_UNAVAILABLE','launch','start',at.m.j(q|{'digest':tmp['digest'],'confirm':True,'wait':True}));assert at.state(n)==original
 at.reject(n,'ERR_STALE_REVISION','launch','start',at.m.j(q|{'override_port':7862,'digest':tmp['digest'],'confirm':True,'wait':True}));assert at.state(n)==original
 new={'entrypoint_id':id,'expected_revision':n.rev(),'new_port':7862}; preview=n.call('launch','port-permanent-preview',at.m.j(new));assert preview['before']['args']==args and preview['after']['args']==args[:3]+['7862']+args[4:] and not preview['will_edit_disk'] and not preview['will_launch'];assert at.state(n)==original
 at.reject(n,'ERR_CONFIRM_REQUIRED','launch','port-permanent-apply',at.m.j(new|{'digest':preview['digest'],'confirm':False}));at.reject(n,'ERR_STALE_REVISION','launch','port-permanent-apply',at.m.j(new|{'digest':'0'*64,'confirm':True}));assert at.state(n)==original
 result=n.call('launch','port-permanent-apply',at.m.j(new|{'digest':preview['digest'],'confirm':True}));assert n.sql('select expected_port from entrypoints')==[(7862,)] and n.call('launch','preflight',at.m.j({'entrypoint_id':id}))['plan']==preview['after']
 undo={'entrypoint_id':id,'expected_revision':n.rev(),'journal_id':result['journal_id']};after=at.state(n);u=n.call('launch','port-undo-preview',at.m.j(undo));assert u['after']['args']==args and at.state(n)==after
 n.call('launch','port-undo-apply',at.m.j(undo|{'digest':u['digest'],'confirm':True}));assert n.sql('select expected_port from entrypoints')==[(7860,)]
 assert n.call('launch','preflight',at.m.j({'entrypoint_id':id}))['plan']==preview['before'];assert not marker.exists() and not n.sql('select * from runtime_instances') and not n.sql('select * from launch_logs') and not n.sql('pragma foreign_key_check')
 return {'layout':layout,'address':host,'11_invalid_declarations':True,'explicit_review_only':True,'temporary_exact_argv_and_zero_writes':True,'unsupported_platform_never_launch':True,'permanent_save_and_undo_actual_ledger':True,'no_candidate_execution_or_external_connections':True}
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('exe',type=Path);a=p.parse_args();res=[]
 for layout in ('en','zh'):
  with tempfile.TemporaryDirectory(prefix='pd-v97-port-') as t:res.append(check(a.exe,Path(t),layout))
 print(at.m.j({'passed':len(res),'cases':res}))
