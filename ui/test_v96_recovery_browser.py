"""Actual Chromium/CLI historical status presentation. Given records only;
production Linux deliberately does not simulate an OS observation."""
import os,importlib.util,mimetypes,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
sp=importlib.util.spec_from_file_location('r',Path(__file__).parents[1]/'qa/check-v96-recovery.py');a=importlib.util.module_from_spec(sp);sp.loader.exec_module(a)
layout=os.environ['PANDIAN_AT_LAYOUT'];exe=Path(os.environ['PANDIAN_LPM']);dist=Path(__file__).with_name('dist')
with tempfile.TemporaryDirectory(prefix='pd-v96-browser-') as t:
 n=a.given(exe,Path(t),layout);before=a.state(n);calls=[];errors=[];remote=[]
 def handle(_s,cmd,args):
  if cmd=='navigation_status':return {'sequence':0,'result':{'status':'not_registered','matches':[]}}
  if cmd.startswith('plugin:event|'):return 1
  assert cmd=='rpc';req=args['request'];m=req['method'];p=req['params'];calls.append(m)
  if m=='system.health':v=n.invoke('health')
  elif m=='assets.search':v=n.invoke('search','--json-filter',a.m.j(p))
  elif m=='scope.view':v=n.invoke('scope','view')
  elif m=='scope.plan':v=n.invoke('scope','plan')
  elif m=='roots.list':v=n.invoke('root','list')
  elif m=='discovery.pending_segments':v=n.invoke('discovery','pending-segments')
  elif m=='launch.entries':v=n.invoke('launch','entries')
  elif m=='launch.instances':v=n.invoke('ps')
  else:raise AssertionError(m)
  return {'jsonrpc':'2.0','id':req['id'],**({'result':v['data']} if v['ok'] else {'error':{'code':-32000,'message':v['error']['message'],'data':{'internal_code':v['error']['code']}}})}
 with sync_playwright() as p:
  c=p.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"),args=[]);page=c.new_page(viewport={'width':1366,'height':900});page.on('pageerror',lambda e:errors.append(str(e)))
  def route(r):
   u=r.request.url
   if not u.startswith('https://pandian-ui.invalid/'):remote.append(u);return r.abort()
   rel=u.removeprefix('https://pandian-ui.invalid/').split('?')[0];f=dist/(rel or 'index.html')
   if '..' in Path(rel).parts or not f.is_file():return r.abort()
   r.fulfill(status=200,body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0] or 'application/octet-stream')
  page.route('**/*',route);page.expose_binding('nativeCall',handle);page.add_init_script('window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};');page.goto('https://pandian-ui.invalid/')
  btn=page.get_by_role('button',name='运行中心',exact=True);expect(btn).to_be_visible(timeout=15000);btn.click()
  area=page.get_by_role('region',name='运行中心');expect(area).to_contain_text('仅旧根进程退出；任务树未知，暂不能重复启动',timeout=15000)
  expect(area).to_contain_text('核验时间：2026-01-02T03:04:05.000Z（非实际退出时间）')
  expect(area).to_contain_text('尚未核实结束')
  assert area.get_by_role('button',name='停止',exact=True).count()==0
  assert a.state(n)==before and 'launch.start_entrypoint' not in calls and not errors and not remote
  page.screenshot(path=os.environ['PANDIAN_SCREENSHOT'],full_page=True);c.close()
 print(a.m.j({'layout':layout,'actual_browser_cli':True,'historical_given_only':True,'root_only_and_unknown_visible':True,'recovery_time_not_exit_time':True,'no_stop_no_spawn_no_writes':True,'zero_external_requests':True}))
