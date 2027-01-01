"""Production Chromium and actual ordinary Rust dispatcher.
Linux native assignment is actually refused. Two QA-only historical records,
derived from real scanner facts, are inserted only into this disposable fixture;
no advice or revoke RPC is mocked.
"""
import argparse,hashlib,json,mimetypes,os,re,sqlite3,subprocess
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
p=argparse.ArgumentParser(description=__doc__)
for k in ('bridge','dist','fixture','output'):p.add_argument(k,type=Path)
a=p.parse_args();bridge=a.bridge.resolve(strict=True);dist=a.dist.resolve(strict=True);fixture=a.fixture.resolve(strict=True)
out=a.output.resolve();out.mkdir(exist_ok=False);db=fixture/'ledger';live=db/'catalog.sqlite3'
origin='https://pandian-ui.invalid/';trace=[];errors=[]
seeds=json.loads((fixture/'qa-confirmed-history-seeds.json').read_text());assert len(seeds)==2
sha=lambda x:hashlib.sha256(x).hexdigest()
def state():
 with sqlite3.connect(live.as_uri()+'?mode=ro',uri=True) as c:
  tables={}
  for key, in c.execute("SELECT name FROM sqlite_schema WHERE type='table'"):
   rows=c.execute('SELECT * FROM "'+key.replace('"','""')+'"').fetchall()
   v=sorted(json.dumps(x,ensure_ascii=False,separators=(',',':'),default=lambda b:{'blob_hex':b.hex()}) for x in rows)
   tables[key]={'count':len(rows),'digest':sha('\n'.join(v).encode())}
  s={'revision':c.execute('SELECT global_revision FROM catalog_meta WHERE id=1').fetchone()[0],'schema':c.execute('PRAGMA user_version').fetchone()[0],
     'tables':tables,'quick_check':c.execute('PRAGMA quick_check').fetchone()[0],'foreign_keys':c.execute('PRAGMA foreign_key_check').fetchall(),
     'relations':c.execute('SELECT revision,child_key,parent_key,child_candidate_id,parent_candidate_id,action,evidence_json FROM provisional_exclusive_component_events ORDER BY revision').fetchall()}
  assert len(tables)==70 and s['schema']==25 and s['quick_check']=='ok' and not s['foreign_keys'];return s
def snapshot(n):
 with sqlite3.connect(live.as_uri()+'?mode=ro',uri=True) as c,sqlite3.connect(out/(n+'.sqlite3')) as dst:c.backup(dst)
 (out/(n+'.json')).write_text(json.dumps(state(),ensure_ascii=False,indent=2))
def physical():
 tree=fixture/'tree';res={}
 for f in [tree,*sorted(tree.rglob('*'))]:
  s=f.stat();res[str(f.relative_to(tree))]=[s.st_dev,s.st_ino,s.st_mtime_ns,s.st_size,sha(f.read_bytes()) if f.is_file() else None]
 return res
def invoke(cmd,args):
 if cmd=='ordinary_close_ready':return None
 if cmd=='navigation_status':return {'sequence':0,'result':{'status':'not_registered','matches':[]}}
 if cmd.startswith('plugin:event|'):return 1
 assert cmd=='rpc',(cmd,args)
 req=args['request'];is_advice=req['method']=='scope.simple_component_rule_advice';before=state() if is_advice else None
 r=subprocess.run([str(bridge),str(db)],input=json.dumps(req),capture_output=True,text=True,encoding='utf8',timeout=90)
 assert r.returncode==0,r.stderr;response=json.loads(r.stdout)
 if is_advice:assert state()==before,'advice query mutated ledger'
 trace.append({'request':req,'response':response,**({'all_70_tables_unchanged':True} if is_advice else {})})
 return response
def route(r):
 if not r.request.url.startswith(origin):return r.abort()
 f=(dist/(r.request.url[len(origin):].split('?')[0] or 'index.html')).resolve()
 if not f.is_relative_to(dist) or not f.is_file():return r.abort()
 return r.fulfill(body=f.read_bytes(),content_type=mimetypes.guess_type(f)[0])
def seed(i):
 e=seeds[i];before=state()
 assert e['revision']==before['revision']+1 and len(before['relations'])==i
 with sqlite3.connect(live) as c:
  c.execute('BEGIN IMMEDIATE')
  c.execute("INSERT INTO provisional_exclusive_component_events VALUES(?,?,?,?,?,'assign',?,datetime('now'))",(e['revision'],e['child_key'],e['parent_key'],e['child_id'],e['parent_id'],json.dumps(e['evidence'],ensure_ascii=False,separators=(',',':'),sort_keys=True)))
  c.execute("UPDATE catalog_meta SET global_revision=?,updated_at=datetime('now') WHERE id=1",(e['revision'],))
 after=state();assert {k for k,b in before['tables'].items() if b!=after['tables'][k]}=={'catalog_meta','provisional_exclusive_component_events'}
 trace.append({'qa_only_seed':i+1,'actual_scan_receipt':e,'native_assignment_executed':False})
base=state();assert not base['relations'];files=physical();snapshot('initial')
with sync_playwright() as api:
 browser=api.chromium.launch(executable_path=os.environ.get('PANDIAN_CHROMIUM','/usr/bin/chromium'),headless=True)
 page=browser.new_page(viewport={'width':1366,'height':768});page.set_default_timeout(30000);page.on('pageerror',lambda e:errors.append(str(e)))
 page.route('**/*',route);page.expose_function('nativeCall',invoke)
 page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
 window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args||{})}}""")
 def button(n):return page.get_by_role('button',name=n,exact=True)
 def open_library(cat='resource'):
  expect(page.get_by_text('本地项目库已就绪',exact=True)).to_be_visible();button('项目库').click();page.get_by_label('项目库分类').select_option(cat)
 def row(n):return page.locator('tbody tr').filter(has_text=re.compile(n))
 def shot(n):page.screenshot(path=str(out/(n+'.png')),full_page=True)
 def no_advice():
  panel=page.get_by_role('region',name='配套纠错建议');b=button('查看配套纠错建议');expect(b).to_be_visible()
  if b.get_attribute('aria-expanded')!='true':b.click()
  expect(panel.get_by_text(re.compile('暂无符合条件的局部建议'))).to_be_visible()
  expect(panel.get_by_text('局部规则建议（仅供查看）',exact=True)).to_have_count(0)
 def available():
  b=button('发现配套纠错建议（2 次已确认）');expect(b).to_be_visible()
  if b.get_attribute('aria-expanded')!='true':b.click()
  expect(page.get_by_text('局部规则建议（仅供查看）',exact=True)).to_be_visible()
  expect(page.get_by_text(re.compile('配套相对位置：notes'))).to_be_visible()
  expect(page.get_by_text(re.compile('不会读取笔记正文'))).to_be_visible()
  expect(page.get_by_text(re.compile('本次未逐一重查笔记'))).to_be_visible()
  samples=page.locator('.component-advice-examples > li')
  expect(samples).to_have_count(2)
  first,second=[samples.nth(i).bounding_box() for i in range(2)]
  assert first['y']+first['height']<=second['y']+1,'sample rows overlap'
  assert page.locator('.component-advice-path').evaluate_all('(els)=>els.every(e=>e.scrollWidth<=e.clientWidth+1)'), 'path text overflows'
 def part(n):return r'[/\\]'+n+r'[/\\]notes'
 try:
  page.goto(origin);open_library();expect(row(part('C'))).to_be_visible();no_advice();shot('00-no-advice')
  # Real Linux rejection; we do NOT stand in for the native action.
  row(part('A')).locator('.candidate-name').dblclick();button('归为配套组件').click()
  page.get_by_label('选择主资源').select_option(seeds[0]['parent_id']);button('确认专属归属').click()
  expect(page.get_by_text("无法核对两个对象的本机物理身份；请更新盘点。",exact=True)).to_be_visible()
  assert state()==base;shot('01-linux-native-assignment-refused')
  seed(0);snapshot('seeded-one');page.reload();open_library();no_advice();shot('02-one-not-enough')
  seed(1);snapshot('seeded-two');confirmed=state()
  button('刷新资料与资源').click();available()
  expect(row(part('C'))).to_be_visible();expect(row(part('A'))).to_have_count(0);expect(row(part('B'))).to_have_count(0)
  shot('03-available-third-independent');assert state()==confirmed
  page.reload();open_library();available();shot('04-persistent-advice');assert state()==confirmed;snapshot('reopened')
  page.get_by_label('项目库分类').select_option('component');row(part('B')).locator('.candidate-name').dblclick()
  button('撤回专属配套关系').click();button('确认撤回关系').click()
  expect(page.get_by_text(re.compile('仅撤回这条专属关系'))).to_have_count(0)
  page.reload();open_library();no_advice();expect(row(part('B'))).to_be_visible();expect(row(part('C'))).to_be_visible();shot('05-revoked-no-advice')
  final=state();snapshot('revoked');assert final['revision']==base['revision']+3 and [r[5] for r in final['relations']]==['assign','assign','revoke']
  assert {k for k,b in base['tables'].items() if b!=final['tables'][k]}=={'catalog_meta','provisional_exclusive_component_events'}
  assert files==physical() and not errors,errors
  assert len([t for t in trace if t.get('request',{}).get('method')=='scope.simple_revoke_component'])==1
  qs=[t for t in trace if t.get('request',{}).get('method')=='scope.simple_component_rule_advice'];assert qs and all(t['all_70_tables_unchanged'] for t in qs)
  (out/'result.json').write_text(json.dumps({'initial':base,'two_confirmed_qa_history':confirmed,'final':final,'physical_before_after':files,'queries_no_writes':len(qs),'page_errors':errors,'windows_native_assignment':'not tested; actual Linux refusal followed by explicit QA history seed','actual_readonly_advice_and_revoke':True},ensure_ascii=False,indent=2))
  print('PASS actual production Chromium read-only advice and revoke, after native-only Linux refusal + explicit observed QA history; all 70 tables unchanged per advice query.')
 except Exception:
  shot('failure');(out/'page.txt').write_text(page.locator('body').inner_text());raise
 finally:
  (out/'trace.json').write_text(json.dumps(trace,ensure_ascii=False,indent=2));browser.close()
