"""True Chromium with actual production group CLI/SQLite, no group execution."""
import importlib.util,mimetypes,os,tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
spec=importlib.util.spec_from_file_location('group',Path(__file__).parents[1]/'qa/check-v98-groups.py');group=importlib.util.module_from_spec(spec);spec.loader.exec_module(group);at=group.at
layout=os.environ['PANDIAN_AT_LAYOUT'];exe=Path(os.environ['PANDIAN_LPM']);dist=Path(__file__).with_name('dist')
with tempfile.TemporaryDirectory(prefix='pd-v87-browser-') as tmp:
 n,targets,interpreter,eid,entries,marker=group.fixture(exe,Path(tmp),layout);calls=[];errors=[];remote=[]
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
  elif m in ('launch.groups_list','launch.group_choices','launch.group_get','launch.group_plan','launch.group_preview','launch.group_apply'):
   op='groups' if m=='launch.groups_list' else m.removeprefix('launch.').replace('_','-');v=n.invoke('launch',op,at.m.j(p))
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
  page.route('**/*',route);page.expose_binding('nativeCall',handle);page.add_init_script('window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args)}};');page.goto('https://pandian-ui.invalid/');run=page.get_by_role('button',name='运行中心',exact=True);expect(run).to_be_visible(timeout=15000);run.click()
  outer=page.get_by_role('region',name='组合启动',exact=True);outer.get_by_role('button',name='管理组合启动组').click();area=outer.get_by_role('region',name='组合组管理');area.get_by_role('button',name='加载组合组').click();fresh=area.get_by_role('button',name='新建组合组');expect(fresh).to_be_enabled(timeout=15000);fresh.click()
  stable=group.preserved(n);before=group.snapshot(n)
  area.get_by_label('组合组名称').fill('Model / Backend / Frontend' if layout=='en' else '共享模型 / 后端 / 前端')
  area.get_by_role('button',name='添加步骤').click();area.get_by_role('button',name='添加步骤').click()
  for i,e in enumerate([entries[2],entries[1],entries[0]],1):
   area.get_by_label(f'步骤 {i} 入口').select_option(e)
  d1=area.get_by_label('步骤 1 依赖');d2=area.get_by_label('步骤 2 依赖');d3=area.get_by_label('步骤 3 依赖')
  d1.select_option(value=d1.locator('option').filter(has_text='步骤 2 ·').get_attribute('value'));d2.select_option(value=d2.locator('option').filter(has_text='步骤 3 ·').get_attribute('value'))
  d3.select_option(value=d3.locator('option').filter(has_text='步骤 1 ·').get_attribute('value'));area.get_by_role('button',name='预览保存组合组').click();expect(area.get_by_role('status')).to_contain_text('循环',timeout=15000);assert group.snapshot(n)==before
  d3.select_option([]);area.get_by_role('button',name='预览保存组合组').click();plan=area.get_by_role('region',name='确定性依赖顺序');expect(plan).to_be_visible(timeout=15000);ps=plan.locator('p');assert str(targets[0]) in ps.nth(0).inner_text() and str(targets[1]) in ps.nth(1).inner_text() and str(targets[2]) in ps.nth(2).inner_text();expect(area.get_by_role('button',name='启动组合组（尚未开放）')).to_be_disabled();assert group.snapshot(n)==before
  save=area.get_by_role('button',name='确认修改组合组配置');page.once('dialog',lambda d:d.dismiss());save.click();assert group.snapshot(n)==before
  page.once('dialog',lambda d:d.accept());save.click();expect(area.get_by_role('status')).to_contain_text('已保存',timeout=15000);gid=n.sql('select id from launch_groups')[0][0];assert len(n.sql('select * from launch_group_steps'))==3 and group.preserved(n)==stable
  area.get_by_role('button',name='核对已保存拓扑').click();expect(plan).to_contain_text('就绪未核实',timeout=15000)
  area.get_by_label('组合组名称').fill('Edited 组');expect(plan).to_have_count(0);area.get_by_role('button',name='预览保存组合组').click();expect(save).to_be_visible(timeout=15000);page.once('dialog',lambda d:d.accept());save.click();expect(area.get_by_role('status')).to_contain_text('已保存',timeout=15000);assert n.sql('select name from launch_groups')==[('Edited 组',)]
  area.get_by_role('button',name='核对已保存拓扑').click();expect(plan).to_be_visible(timeout=15000)
  area.get_by_text('为什么现在只能保存组合组？',exact=True).click()
  expect(area.get_by_text('每个依赖都须重新核对身份和就绪结果',exact=False)).to_be_visible()
  expect(area.get_by_text('不重新拉起已确认的共享上游',exact=False)).to_be_visible()
  print(at.m.j({'group_safety_diagnostics_visible':True,'layout':layout}),flush=True)
  page.screenshot(path=os.environ['PANDIAN_SCREENSHOT'],full_page=True)
  area.get_by_role('button',name='预览删除组合组配置').click();expect(save).to_be_visible(timeout=15000);before=group.snapshot(n);page.once('dialog',lambda d:d.dismiss());save.click();assert group.snapshot(n)==before
  page.once('dialog',lambda d:d.accept());save.click();expect(area.get_by_role('status')).to_contain_text('已删除',timeout=15000);assert not n.sql('select * from launch_groups') and not n.sql('select * from launch_group_steps') and group.preserved(n)==stable
  assert not marker.exists() and 'launch.start_entrypoint' not in calls and 'launch.start_group' not in calls and not errors and not remote,(errors,remote)
  print(at.m.j({'layout':layout,'true_chromium_and_cli':True,'cycle_ui_rejected':True,'actual_topology_and_group_CRUD':True,'cancel_zero_write':True,'group_start_disabled':True,'original_assets_no_change':True,'zero_execution_external_requests':True}));c.close()
