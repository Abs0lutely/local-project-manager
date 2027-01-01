"""Actual production Chromium + real ordinary/advanced Rust dispatcher. Linux native assign refusal then explicit actual-scanner QA history. No mocked new draft RPC."""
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
 req=args['request'];method=req['method'];checked=method in ('scope.simple_component_rule_advice','scope.simple_component_draft_preview','scope.simple_component_draft_save','rules.personal_list','rules.list','scope.simple_list')
 before=state() if checked else None
 r=subprocess.run([str(bridge),str(db)],input=json.dumps(req),capture_output=True,text=True,encoding='utf8',timeout=90)
 assert r.returncode==0,r.stderr;response=json.loads(r.stdout)
 record={'request':req,'response':response}
 if checked:
  after=state()
  if method=='scope.simple_component_draft_save' and 'result' in response:
   changed=sorted(k for k,b in before['tables'].items() if b!=after['tables'][k]);assert changed==['catalog_meta','operation_journal','recognition_rule_packs'],changed
   record['changed_tables']=changed
  else:
   assert before==after,f'{method} mutated ledger';record['all_70_tables_unchanged']=True
 trace.append(record);return response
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
 def has_advice(available):
  panel=page.get_by_role('region',name='配套纠错建议',exact=True)
  b=button('发现配套纠错建议（2 次已确认）' if available else '查看配套纠错建议');expect(b).to_be_visible()
  if b.get_attribute('aria-expanded')!='true':b.click()
  if available:
   expect(panel.get_by_text('局部规则建议（仅供查看）',exact=True)).to_be_visible()
   expect(panel.get_by_text(re.compile('本次未逐一重查笔记'))).to_be_visible()
  else:
   expect(panel.get_by_text(re.compile('暂无符合条件的局部建议'))).to_be_visible()
   expect(panel.get_by_role('button',name='预览保存禁用草案')).to_have_count(0)
 def part(n):return r'[/\\]'+n+r'[/\\]notes'
 def pack_records():
  with sqlite3.connect(live.as_uri()+'?mode=ro',uri=True) as c:
   rows=c.execute("SELECT id,pack_id,source_type,is_enabled,manifest_yaml FROM recognition_rule_packs ORDER BY id").fetchall()
   return rows
 def check_sample_layout(region):
  # The rules page and preview must each render separately stacked pairs,
  # not collide as generic inline path chips. Test actual computed rectangles.
  entries=region.locator('.component-advice-examples > li')
  expect(entries).to_have_count(2)
  rows=entries.evaluate_all("""nodes=>nodes.map(n=>{const r=n.getBoundingClientRect();return {top:r.top,bottom:r.bottom,display:getComputedStyle(n).display,paths:[...n.querySelectorAll('.component-advice-path')].map(p=>{const b=p.getBoundingClientRect();return {left:b.left,right:b.right,top:b.top,bottom:b.bottom,display:getComputedStyle(p).display,over:p.scrollWidth>p.clientWidth+1}})}})""")
  assert rows[0]['bottom']<=rows[1]['top'] and all(row['display']=='grid' for row in rows),rows
  for row in rows:
   x,y=row['paths'];assert x['display']==y['display']=='block' and not x['over'] and not y['over'],row
   assert x['right']<=y['left'] and abs(x['top']-y['top'])<=1,row
  trace.append({'sample_layout_rectangles':rows})
 def rules_card():
  button('识别规则').click()
  card=page.get_by_role('article',name='普通配套禁用草案');expect(card).to_have_count(1)
  expect(card.get_by_text('普通配套规则草案 · 已保存 / 禁用',exact=True)).to_be_visible()
  expect(card.get_by_text(re.compile('保存时范围：.*QA-Component-Advice-Primary'))).to_be_visible()
  expect(card.get_by_text(re.compile('主项目条件：Node.*package.json.*index.js'))).to_be_visible()
  expect(card.get_by_text(re.compile('配套条件：精确相对目录 notes.*Obsidian'))).to_be_visible()
  check_sample_layout(card)
  expect(card.get_by_text(re.compile('未逐个重查笔记'))).to_be_visible()
  expect(card.get_by_role('button')).to_have_count(0)
  return card
 try:
  page.goto(origin);open_library();expect(row(part('C'))).to_be_visible();has_advice(False);shot('00-no-draft-without-evidence')
  # Actual native-required assignment on Linux refuses. Then only QA fixture
  # history is explicitly seeded from real scanner receipts.
  row(part('A')).locator('.candidate-name').dblclick();button('归为配套组件').click()
  page.get_by_label('选择主资源').select_option(seeds[0]['parent_id']);button('确认专属归属').click()
  expect(page.get_by_text("无法核对两个对象的本机物理身份；请更新盘点。",exact=True)).to_be_visible()
  assert state()==base;shot('01-linux-native-assignment-refused')
  seed(0);snapshot('seeded-one');page.reload();open_library();has_advice(False)
  seed(1);snapshot('seeded-two');confirmed=state()
  button('刷新资料与资源').click();has_advice(True)
  expect(row(part('C'))).to_be_visible()
  button('预览保存禁用草案').click()
  preview=page.get_by_role('region',name='禁用草案预览详情')
  expect(preview.get_by_text('确认前预览（尚未保存）',exact=True)).to_be_visible()
  expect(preview.get_by_text(re.compile('保存时范围：.*QA-Component-Advice-Primary'))).to_be_visible()
  expect(preview.get_by_text(re.compile('配套条件：精确相对目录 notes.*Obsidian'))).to_be_visible()
  check_sample_layout(preview)
  assert state()==confirmed and not pack_records();shot('02-actual-readonly-preview')
  button('取消草案预览').click();expect(preview).to_have_count(0)
  assert state()==confirmed and not pack_records();snapshot('cancelled')
  button('预览保存禁用草案').click();expect(preview).to_be_visible()
  button('确认保存普通禁用草案').click()
  expect(page.get_by_text('已保存普通配套禁用草案，可到识别规则查看；未改变任何分类或归属。',exact=True)).to_be_visible(timeout=30000)
  expect(preview).to_have_count(0);expect(row(part('C'))).to_be_visible()
  saved=state();assert saved['revision']==confirmed['revision']+1
  assert {k for k,b in confirmed['tables'].items() if b!=saved['tables'][k]}=={'catalog_meta','recognition_rule_packs','operation_journal'}
  packs=pack_records();assert len(packs)==1 and packs[0][2:4]==('personal',0)
  pk,pack_id,source,enabled,manifest_raw=packs[0];m=json.loads(manifest_raw)
  assert m['format']=='ordinary_component_draft_v1' and m['pack_id']==pack_id and m['condition']['relative_component_path']=='notes'
  assert len(m['source']['examples'])==2 and m['activation_supported'] is False
  shot('03-saved-disabled-third-independent');snapshot('saved')
  page.reload();rules_card();shot('04-reopened-historical-disabled-draft')
  assert state()==saved and pack_records()==packs;snapshot('reopened')
  open_library();has_advice(True);button('预览保存禁用草案').click()
  expect(page.get_by_text(re.compile('同一物理范围与条件的普通配套禁用草案已保存'))).to_be_visible()
  assert state()==saved and pack_records()==packs;shot('05-duplicate-refused')
  # Native ordinary UI actual revoke; do not touch saved draft.
  page.get_by_label('项目库分类').select_option('component');row(part('B')).locator('.candidate-name').dblclick()
  button('撤回专属配套关系').click();button('确认撤回关系').click()
  expect(page.get_by_text(re.compile('仅撤回这条专属关系'))).to_have_count(0)
  page.reload();open_library();has_advice(False);expect(row(part('B'))).to_be_visible();expect(row(part('C'))).to_be_visible()
  revoked=state();assert revoked['revision']==saved['revision']+1 and [r[5] for r in revoked['relations']]==['assign','assign','revoke']
  assert {k for k,b in saved['tables'].items() if b!=revoked['tables'][k]}=={'catalog_meta','provisional_exclusive_component_events'}
  assert pack_records()==packs;snapshot('revoked');shot('06-revoked-source-no-advice')
  # An actual captured stale preview cannot be replayed after relation revoke.
  old_plans=[t for t in trace if t.get('request',{}).get('method')=='scope.simple_component_draft_preview' and t['response'].get('result')]
  assert len(old_plans)==2;old=old_plans[0]['response']['result']
  stale={"jsonrpc":"2.0","id":999,"method":"scope.simple_component_draft_save","params":{"expected_revision":old['expected_revision'],"digest":old['digest'],"confirm":True}}
  assert invoke('rpc',{'request':stale})['error']['data']['internal_code']=='ERR_STALE_REVISION'
  assert state()==revoked;rules_card();shot('07-historical-still-disabled')
  snapshot('historical-reopened');assert state()==revoked and pack_records()==packs and physical()==files and not errors,errors
  read=[t for t in trace if t.get('all_70_tables_unchanged')];assert len(read)>=10
  successful=[t for t in trace if t.get('request',{}).get('method')=='scope.simple_component_draft_save' and t['response'].get('result')]
  assert len(successful)==1 and successful[0]['changed_tables']==['catalog_meta','operation_journal','recognition_rule_packs']
  (out/'result.json').write_text(json.dumps({'initial':base,'two_confirmed_qa_history':confirmed,'saved':saved,'revoked':revoked,'physical_before_after':files,'all_read_queries_no_writes':len(read),
   'page_errors':errors,'windows_native_assignment':'not tested; actual Linux refusal followed by explicit QA history seed',
   'draft_manifest':m,'draft_pack_id':pk,'actual_readonly_preview_cancel_disabled_save_reopen_duplicate_revoke_history':True},ensure_ascii=False,indent=2))
  print('PASS actual Chromium ordinary disabled draft preview/cancel/save/list/reopen/duplicate/refuse stale/revoke; all 70 tables checked and third object unchanged.')
 except Exception:
  shot('failure');(out/'page.txt').write_text(page.locator('body').inner_text());raise
 finally:
  (out/'trace.json').write_text(json.dumps(trace,ensure_ascii=False,indent=2));browser.close()
