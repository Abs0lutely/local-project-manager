"""Real Chromium + V95 default CLI/SQLite. Desktop transport replaced only by
CLI adapter. Explicit approval, actual missing interpreter, zero candidate launch."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location('gate',Path(__file__).parents[1]/'qa/check-runtime-gate.py');at=importlib.util.module_from_spec(spec);spec.loader.exec_module(at)
layout=os.environ['PANDIAN_AT_LAYOUT'];exe=Path(os.environ['PANDIAN_LPM']);dist=Path(__file__).with_name('dist')
with tempfile.TemporaryDirectory(prefix='pd-v87-browser-') as tmp:
 n,target,interpreter,eid,id,marker=at.fixture(exe,Path(tmp),layout);calls=[];errors=[];remote=[]
 def handle(_s,cmd,args):
  if cmd=='navigation_status':return {'sequence':0,'result':{'status':'not_registered','matches':[]}}
  if cmd.startswith('plugin:event|'):return 1
  assert cmd=='rpc';req=args['request'];m=req['method'];p=req['params'];calls.append(m)
  if m=='system.health':v=n.invoke('health')
  elif m=='assets.search':v=n.invoke('search','--json-filter',at.m.j(p))
  elif m=='scope.view':v=n.invoke('scope','view')
  elif m=='scope.plan':v=n.invoke('scope','plan')
  elif m=='roots.list':v=n.invoke('root','list')
  elif m=='discovery.pending_segments':v=n.invoke('discovery','pending-segments')
  elif m=='launch.entries':v=n.invoke('launch','entries')
  elif m=='launch.instances':v=n.invoke('ps')
  elif m=='launch.start_preview':v=n.invoke('launch','start-preview',at.m.j(p))
  elif m=='launch.review_preview':v=n.invoke('launch','review-preview',at.m.j(p))
  elif m=='launch.review_apply':v=n.invoke('launch','review-apply',at.m.j(p))
  elif m=='launch.start_entrypoint':v=n.invoke('launch','start',at.m.j(p))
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
  page.route('**/*',route);page.expose_binding('nativeCall',handle);page.add_init_script('window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};');page.goto('https://pandian-ui.invalid/');run=page.get_by_role('button',name='运行中心',exact=True);expect(run).to_be_visible(timeout=15000);run.click();area=page.get_by_role('region',name='运行中心');entry=area.get_by_label('选择日常入口');expect(entry.locator(f'option[value="{id}"]')).to_have_count(1,timeout=15000);entry.select_option(id);assert 'launch.start_entrypoint' not in calls
  area.get_by_label('绑定运行环境').select_option(eid);area.get_by_label('环境中的绝对解释器路径').fill(str(interpreter));area.get_by_label('参数数组').fill('["--demo","中文 参数"]');area.get_by_label('退出策略').select_option('stop_on_exit');before=at.state(n)
  area.get_by_role('button',name='预览核对').click();pre=area.get_by_role('region',name='实际启动配置预览');expect(pre).to_contain_text(str(interpreter));expect(pre).to_contain_text('中文 参数');assert at.state(n)==before
  approve=pre.get_by_role('button',name='确认并保存入口审核');page.once('dialog',lambda d:d.dismiss());approve.click();assert at.state(n)==before
  page.once('dialog',lambda d:d.accept());approve.click();expect(area.get_by_role('status')).to_contain_text('已保存明确核对',timeout=12000);assert n.sql('select env_id,requires_review from entrypoints where id=?',[id])==[(eid,0)];assert calls.count('launch.review_apply')==1
  assert n.sql('select exit_policy from entrypoints where id=?',[id])==[('stop_on_exit',)]
  before=at.state(n);area.get_by_role('button',name='预览本次启动').click();start=area.get_by_role('region',name='本次启动预览');expect(start).to_contain_text(str(interpreter));expect(start).to_contain_text('当前平台不能使用 Windows Job');expect(start.get_by_role('button',name='确认实际启动')).to_be_disabled();assert at.state(n)==before and 'launch.start_entrypoint' not in calls
  # Actual missing interpreter with an available system Python, no fallback.
  interpreter.rename(Path(tmp)/'old-interpreter');before=at.state(n);area.get_by_role('button',name='预览本次启动').click();expect(area.get_by_role('status')).to_contain_text('rvc-env',timeout=12000);expect(area.get_by_role('status')).to_contain_text('不会回退');expect(area.get_by_role('status')).to_contain_text('ERR_ENV_UNAVAILABLE');assert at.state(n)==before and not marker.exists() and calls.count('launch.start_entrypoint')==0
  assert not errors and not remote,(errors,remote);page.screenshot(path=os.environ['PANDIAN_SCREENSHOT'],full_page=True);print(at.m.j({'layout':layout,'real_review_preview_cancel_confirm':True,'actual_gui_missing_rvc_env_no_fallback':True,'same_sql_after_attempt':True,'zero_spawn':True,'zero_external_requests':True}));c.close()
