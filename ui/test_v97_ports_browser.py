"""Real Chromium + production CLI/SQLite. OS conflict response injected only for
UI-control layout, all previews/permanent writes/undo use real CLI. No launch."""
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
  elif m=='launch.start_preview':
   v=n.invoke('launch','start-preview',at.m.j(p))
   if v['ok'] and not p.get('override_port'):
    v['data']['port_check']={'state':'conflict','code':'ERR_PORT_CONFLICT','os_error':10048,'suggested_port':7861,'reserved':False,'can_attempt':False,'message':'测试注入：端口冲突；建议未预留'}
    v['data']['digest']=None
  elif m in ('launch.port_permanent_preview','launch.port_permanent_apply','launch.port_undo_preview','launch.port_undo_apply'):
   v=n.invoke('launch',m.removeprefix('launch.').replace('_','-'),at.m.j(p))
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
  import json
  host='127.0.0.1' if layout=='en' else '::1'
  args=['--host',host,'--port','7860','literal','7860']
  area.get_by_label('绑定运行环境').select_option(eid);area.get_by_label('环境中的绝对解释器路径').fill(str(interpreter));area.get_by_label('参数数组').fill(json.dumps(args));area.get_by_label('退出策略').select_option('stop_on_exit')
  area.get_by_role('checkbox',name='我明确知道此入口支持下列 TCP 本机回环地址及端口参数，并允许换口').check();area.get_by_label('端口数字参数').select_option('3');area.get_by_label('回环地址参数').select_option('1');before=at.state(n)
  area.get_by_role('button',name='预览核对').click();pre=area.get_by_role('region',name='实际启动配置预览');expect(pre).to_contain_text(host);assert at.state(n)==before
  page.once('dialog',lambda d:d.accept());pre.get_by_role('button',name='确认并保存入口审核').click();expect(area.get_by_role('status')).to_contain_text('已保存明确核对');assert n.sql('select expected_port from entrypoints')==[(7860,)]
  before=at.state(n);area.get_by_role('button',name='预览本次启动').click();start=area.get_by_role('region',name='本次启动预览');expect(start).to_contain_text('ERR_PORT_CONFLICT');expect(start.get_by_role('button',name='确认实际启动')).to_be_disabled();assert at.state(n)==before
  change=area.get_by_role('region',name='换口选项');expect(change.get_by_label('新端口')).to_have_value('7861');change.get_by_role('button',name='预览临时换口').click();expect(start).to_contain_text('"7861","literal","7860"');expect(start.get_by_role('button',name='确认实际启动')).to_be_disabled();assert at.state(n)==before
  change.get_by_label('新端口').fill('7862');expect(start).to_have_count(0);assert at.state(n)==before
  change.get_by_role('button',name='取消换口').click();assert at.state(n)==before;change.get_by_label('新端口').fill('7862')
  change.get_by_role('button',name='预览永久换口').click();pr=change.get_by_role('region',name='永久端口修改预览');expect(pr).to_contain_text('"7862","literal","7860"');assert at.state(n)==before
  page.once('dialog',lambda d:d.dismiss());pr.get_by_role('button',name='确认永久台账修改').click();assert at.state(n)==before
  page.once('dialog',lambda d:d.accept());pr.get_by_role('button',name='确认永久台账修改').click();expect(area.get_by_role('status')).to_contain_text('永久端口记录已保存');assert n.sql('select expected_port from entrypoints')==[(7862,)]
  change.get_by_role('button',name='预览撤回上次永久修改').click();expect(pr).to_contain_text('"7860","literal","7860"');page.once('dialog',lambda d:d.accept());pr.get_by_role('button',name='确认永久台账修改').click();expect(area.get_by_role('status')).to_contain_text('已撤回');assert n.sql('select expected_port from entrypoints')==[(7860,)]
  assert not marker.exists() and calls.count('launch.start_entrypoint')==0 and not errors and not remote,(errors,remote)
  page.screenshot(path=os.environ['PANDIAN_SCREENSHOT'],full_page=True);print(at.m.j({'layout':layout,'conflict_control_ui_os_response_injected':True,'exact_actual_cli_temporary_preview':True,'changed_digit_invalidates_old_receipt':True,'cancel_zero_write':True,'actual_sql_permanent_undo':True,'zero_exec_or_external_requests':True}));c.close()
