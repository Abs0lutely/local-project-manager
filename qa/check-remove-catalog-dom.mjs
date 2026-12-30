// Fallback behavioral QA when actual Chromium is unavailable. This is NOT
// a browser/visual test: jsdom only emulates DOM/event transport. Real
// built production React JS and Rust desktop dispatch own the affected calls.
// Usage: node qa/check-remove-catalog-dom.mjs CLI GUI_BRIDGE DIST JSDOM_DIR SOURCE_DISPOSABLE_LEDGER OUTPUT
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
import {resolve,join,dirname} from 'node:path';
import {pathToFileURL,fileURLToPath} from 'node:url';
import {createRequire} from 'node:module';
import {DatabaseSync} from 'node:sqlite';
const [cli,bridge,dist,jsdomDir,source,output,phase]=process.argv.slice(2).map((p,i)=>i<6?resolve(p):p);
const thisFile=fileURLToPath(import.meta.url);
const db=join(output,'ledger');
const run=(...args)=>{const v=JSON.parse(execFileSync(cli,['--json','--data-dir',db,...args.map(x=>typeof x==='object'?JSON.stringify(x):String(x))],{encoding:'utf8',timeout:90000}));assert.equal(v.ok,true);return v.data};
const rows=()=>{const c=new DatabaseSync(join(db,'catalog.sqlite3'),{readOnly:true});try{return c.prepare('SELECT id,display_name,quick_note FROM assets ORDER BY id').all().map(r=>({...r}))}finally{c.close()}};
if(!phase){
 mkdirSync(output);mkdirSync(db);
 // Copy an explicitly synthetic QA ledger, never any user DB.
 execFileSync('python',['-c','import sqlite3,sys; s=sqlite3.connect(sys.argv[1]); d=sqlite3.connect(sys.argv[2]); s.backup(d); d.close(); s.close()',join(source,'catalog.sqlite3'),join(db,'catalog.sqlite3')]);
 const initial=rows();assert.equal(initial.length,2);
 const target=initial.find(r=>r.quick_note?.length>0);assert.ok(target);
 writeFileSync(join(output,'initial.json'),JSON.stringify({initial,target},null,2));
 for(const step of ['remove','undo','verify']){
  const report=execFileSync(process.execPath,[thisFile,cli,bridge,dist,jsdomDir,source,output,step],{encoding:'utf8',timeout:120000});
  process.stdout.write(report);
 }
 assert.deepEqual(rows(),initial);
 console.log('PASS production React module in emulated DOM: 2->2 cancel->1 remove, separate process reload 1->undo 2, separate process reload 2');
 process.exit(0);
}

const require=createRequire(join(jsdomDir,'package.json'));
const {JSDOM}=require('jsdom');
const dom=new JSDOM(readFileSync(join(dist,'index.html'),'utf8'),{url:'https://pandian-ui.invalid/',pretendToBeVisual:true,runScripts:'outside-only'});
const w=dom.window;
for(const name of ['window','document','navigator','Event','MouseEvent','CustomEvent','HTMLElement','HTMLInputElement','HTMLSelectElement','Node','Element','MutationObserver','localStorage','history','location','getComputedStyle','requestAnimationFrame','cancelAnimationFrame','DOMParser','XMLSerializer']){
 let value=name==='window'?w:w[name];if(['getComputedStyle','requestAnimationFrame','cancelAnimationFrame'].includes(name))value=value.bind(w);
 Object.defineProperty(globalThis,name,{value,configurable:true,writable:true});
}
w.matchMedia=()=>({matches:false,addListener(){},removeListener(){},addEventListener(){},removeEventListener(){},dispatchEvent(){return true}});
w.scrollTo=()=>{};w.HTMLElement.prototype.scrollIntoView=function(){};
w.CSS={supports(){return false},registerProperty(){},escape(x){return String(x)}};
globalThis.CSS=w.CSS;globalThis.matchMedia=w.matchMedia;
globalThis.customElements=w.customElements;globalThis.ShadowRoot=w.ShadowRoot;
w.Element.prototype.getAnimations=function(){return []};
w.ShadowRoot.prototype.getAnimations=function(){return []};
w.ResizeObserver=class{observe(){}unobserve(){}disconnect(){}};
globalThis.ResizeObserver=w.ResizeObserver;
const trace=[];
w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
w.__TAURI_INTERNALS__={transformCallback(){return 1},invoke:async(cmd,args={})=>{
 if(cmd==='ordinary_close_ready')return null;
 if(cmd==='navigation_status')return {sequence:0,result:{status:'not_registered',matches:[]}};
 if(cmd.startsWith('plugin:event|'))return 1;
 assert.equal(cmd,'rpc');const req=args.request;
 if(req.method==='scope.simple_status')return {jsonrpc:'2.0',id:req.id,result:{state:'ready'}};
 if(req.method==='scope.simple_list')return {jsonrpc:'2.0',id:req.id,result:{items:[],global_revision:run('health').global_revision}};
 if(req.method==='scope.preview_volumes')return {jsonrpc:'2.0',id:req.id,result:{volumes:[]}};
 const result=JSON.parse(execFileSync(bridge,[db],{input:JSON.stringify(req),encoding:'utf8',timeout:90000}));
 trace.push({request:req,response:result});return result;
}};
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const wait=async(fn,label)=>{for(let i=0;i<160;i++){const v=fn();if(v)return v;await sleep(50)}throw new Error(label+' | '+document.body.textContent.slice(0,3000))};
const visible=e=>e&& !e.closest('[hidden]');
const button=(label,scope=document)=>[...scope.querySelectorAll('button')].find(e=>visible(e)&&(e.getAttribute('aria-label')||e.textContent.trim())===label&&!e.disabled);
const has=s=>[...document.querySelectorAll('p,summary,small,dd')].find(e=>visible(e)&&e.textContent===s);
const click=async(label,scope)=>{const e=await wait(()=>button(label,scope),'button '+label);e.click();return e};
const panel=()=>document.querySelector('[aria-label="移出台账确认"]');
const count=async(n)=>{await wait(()=>has('已登记 '+n+' 个主项'),'visible count '+n);assert.equal(run('search').total_assets,n)};
const initial=JSON.parse(readFileSync(join(output,'initial.json'),'utf8'));
const target=initial.target;
const modulePath=document.querySelector('script[type=module]').getAttribute('src').replace(/^\//,'');
try{await import(pathToFileURL(join(dist,modulePath)).href)}catch(e){console.error("renderer import:",e.name,e.message,String(e.stack).split("\n").slice(0,7).join("\n"));process.exit(1)}
await wait(()=>has('本地项目库已就绪'),'registered status');
await click('项目库');
const selector=await wait(()=>document.querySelector('[aria-label="项目库分类"]'),'category select');
selector.value='registered';selector.dispatchEvent(new w.Event('change',{bubbles:true}));
if(phase==='remove'){
 await count(2);
 const row=await wait(()=>[...document.querySelectorAll('.pl-list .pl-row')].find(e=>visible(e)&&e.textContent.includes(target.display_name)),'target row');
 row.click();await click('移出台账');
 await wait(()=>panel()&&button('确认仅移出台账',panel()),'preview');
 assert.ok(panel().textContent.includes('不删除、不卸载、不移动'));
 await click('取消',panel());await wait(()=>!panel(),'dismiss');await count(2);
 assert.deepEqual(rows(),initial.initial);
 await click('移出台账');await wait(()=>panel()&&button('确认仅移出台账',panel()),'second preview');await click('确认仅移出台账',panel());
 await count(1);await wait(()=>button('撤销本次移出'),'recent receipt');assert.ok(!rows().some(a=>a.id===target.id));
}else if(phase==='undo'){
 await count(1);await click('撤销本次移出');await count(2);await wait(()=>has(target.quick_note),'restored note');assert.deepEqual(rows(),initial.initial);
}else if(phase==='verify'){
 await count(2);const row=await wait(()=>[...document.querySelectorAll('.pl-list .pl-row')].find(e=>visible(e)&&e.textContent.includes(target.display_name)),'restored row');row.click();await wait(()=>has(target.quick_note),'note persisted');assert.deepEqual(rows(),initial.initial);
}
writeFileSync(join(output,phase+'.json'),JSON.stringify({trace,rows:rows(),html:document.body.innerHTML},null,2));
console.log('PASS '+phase+' ('+trace.length+' actual native RPC responses)');
dom.window.close();
process.exit(0);
