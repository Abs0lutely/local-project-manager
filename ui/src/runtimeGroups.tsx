import {useState} from "react";
import {rpc, type Json, type JsonObject} from "./rpc";
import "./runtimeGroups.css";
const obj=(x:Json|undefined):JsonObject=>x!==null&&typeof x==="object"&&!Array.isArray(x)?x:{};
const str=(x:Json|undefined)=>typeof x==="string"?x:"";
const rows=(x:Json|undefined):JsonObject[]=>Array.isArray(x)?x.map(obj):[];
type Step={id:string;entrypoint_id:string;step_order:number;depends_on:string[];reuse_if_ready:boolean};
function stepsFrom(x:Json|undefined):Step[]{return rows(x).map(v=>({id:str(v.id),entrypoint_id:str(v.entrypoint_id),step_order:Number(v.step_order),depends_on:Array.isArray(v.depends_on)?v.depends_on.map(str):[],reuse_if_ready:v.reuse_if_ready===true}));}
function newStep(order:number):Step{return {id:crypto.randomUUID(),entrypoint_id:"",step_order:order,depends_on:[],reuse_if_ready:true};}
function GroupEditor(){
 const [catalog,setCatalog]=useState<JsonObject>({}),[choices,setChoices]=useState<JsonObject>({}),[revision,setRevision]=useState(0),[gid,setGid]=useState(""),[name,setName]=useState(""),[desc,setDesc]=useState(""),[steps,setSteps]=useState<Step[]>([]),[receipt,setReceipt]=useState<JsonObject>({}),[plan,setPlan]=useState<JsonObject>({}),[message,setMessage]=useState(""),[busy,setBusy]=useState(false),[loaded,setLoaded]=useState(false),[legacyIssue,setLegacyIssue]=useState(false);
 function invalidate(){setReceipt({});setPlan({});setMessage("");}
 function fail(e:unknown){setMessage(e instanceof Error?e.message:String(e));}
 async function refresh(groupPage=Number(catalog.page||0),entryPage=Number(choices.page||0)){
  setBusy(true);invalidate();
  try{
   const g=obj(await rpc("launch.groups_list",{page:groupPage}));const c=obj(await rpc("launch.group_choices",{page:entryPage}));
   if(g.revision!==c.revision)throw new Error("读取期间台账改变，请重新刷新。");
   setCatalog(g);setChoices(c);setRevision(Number(g.revision));setLoaded(true);
   // A refresh must not silently upgrade a draft's revision. Reset form.
   setGid("");setName("");setDesc("");setSteps([]);setLegacyIssue(false);
  }catch(e){fail(e)}finally{setBusy(false)}
 }
 async function load(id:string){setBusy(true);invalidate();
  try{let r=obj(await rpc("launch.group_get",{group_id:id}));let g=obj(r.group);setGid(id);setName(str(g.name));setDesc(str(g.description));setSteps(stepsFrom(g.steps));setRevision(Number(r.revision));setLegacyIssue(rows(g.steps).some(s=>!Array.isArray(s.depends_on)||typeof s.reuse_if_ready!=="boolean"||!Number.isInteger(s.step_order)));
  }catch(e){fail(e)}finally{setBusy(false)}}
 async function entryPage(page:number){setBusy(true);invalidate();
  try{let c=obj(await rpc("launch.group_choices",{page}));if(c.revision!==revision)throw new Error("台账已变，请刷新并重新选择组合组。");setChoices(c);}catch(e){fail(e)}finally{setBusy(false)}}
 function fresh(){invalidate();setGid("");setName("");setDesc("");setSteps([newStep(0)]);setLegacyIssue(false);}
 function update(i:number,change:Partial<Step>){invalidate();setSteps(prev=>prev.map((s,k)=>k===i?{...s,...change}:s));}
 function remove(i:number){invalidate();const removed=steps[i].id;setSteps(prev=>prev.filter((_,k)=>k!==i).map(s=>({...s,depends_on:s.depends_on.filter(x=>x!==removed)})));}
 const entryChoices=rows(choices.entries),groups=rows(catalog.groups);
 function choiceName(c:JsonObject){return [...new Set([str(c.asset),str(c.deployment),str(c.entrypoint_name)].filter(Boolean))].join(" · ")}
 function label(s:Step){const c=entryChoices.find(x=>x.entrypoint_id===s.entrypoint_id);return c?choiceName(c):s.entrypoint_id||"未选择入口"}
 async function preview(action:"create"|"edit"|"delete"){setBusy(true);invalidate();
  try{
   const request:JsonObject=action==="delete"?{action,group_id:gid,expected_revision:revision}:{action,group_id:gid||null,name,description:desc,steps:steps as unknown as Json,expected_revision:revision};
   const r=obj(await rpc("launch.group_preview",request));setReceipt({...r,request});setPlan(obj(r.plan));
  }catch(e){fail(e)}finally{setBusy(false)}
 }
 async function apply(){const request=obj(receipt.request);if(!str(receipt.digest))return;
  const deleting=request.action==="delete";if(!window.confirm(deleting?"只删除该组合组配置及其步骤，不删除任何项目、文件或入口，也不停止进程。确认？":"只保存当前组合配置，不启动、停止进程或改动入口。确认？"))return;
  setBusy(true);
  try{const r=obj(await rpc("launch.group_apply",{...request,digest:str(receipt.digest),confirm:true}));setReceipt({});setPlan({});setRevision(Number(r.revision));
   const g=obj(await rpc("launch.groups_list",{page:Number(catalog.page||0)}));const c=obj(await rpc("launch.group_choices",{page:Number(choices.page||0)}));if(g.revision!==c.revision||g.revision!==r.revision)throw new Error("本次已保存，但随后台账变化，刷新后查看。");setCatalog(g);setChoices(c);
   if(deleting){setGid("");setName("");setDesc("");setSteps([]);setLegacyIssue(false);setMessage("组合组配置已删除；入口、资产、文件和进程保持不变。");}
   else{setGid(str(r.group_id));setMessage("组合组配置已保存；未启动任何程序。");}
  }catch(e){fail(e)}finally{setBusy(false)}
 }
 async function storedPlan(){setBusy(true);invalidate();
  try{let r=obj(await rpc("launch.group_plan",{group_id:gid,expected_revision:revision}));setPlan(obj(r.plan));}catch(e){fail(e)}finally{setBusy(false)}}
 const hasEditor=Boolean(gid||steps.length);
 return <section className="card group-editor" aria-label="组合组管理">
  <h3>组合启动组（仅配置）</h3><p>把模型服务、后端、前端等已审核入口组成依赖图。先后顺序是配置，不代表服务实际已就绪。长期监管、真实就绪探测及局部重试尚未开放。</p>
  <div className="actions"><button disabled={busy} onClick={()=>void refresh(0,0)}>{loaded?"刷新组合组":"加载组合组"}</button><button disabled={busy||!loaded} onClick={fresh}>新建组合组</button></div>
  {loaded&&<><label>已保存组合组<select aria-label="已保存组合组" disabled={busy} value={gid} onChange={e=>{if(e.target.value)void load(e.target.value);else fresh();}}><option value="">请选择</option>{gid&&!groups.some(g=>g.group_id===gid)&&<option value={gid}>{name}（其他页）</option>}{groups.map(g=><option key={str(g.group_id)} value={str(g.group_id)}>{str(g.name)} · {Number(g.step_count)}步</option>)}</select></label>
  <div className="actions"><button disabled={busy||Number(catalog.page||0)===0} onClick={()=>void refresh(Number(catalog.page)-1,Number(choices.page||0))}>上一页组合组</button><button disabled={busy||catalog.has_more!==true} onClick={()=>void refresh(Number(catalog.page||0)+1,Number(choices.page||0))}>下一页组合组</button><span>第 {Number(catalog.page||0)+1} 页（每页50组）；刷新或切换组页会清空未保存草稿</span></div></>}
  {hasEditor&&<><label>组合组名称<input aria-label="组合组名称" disabled={busy} value={name} onChange={e=>{invalidate();setName(e.target.value)}}/></label><label>说明<input aria-label="组合组说明" disabled={busy} value={desc} onChange={e=>{invalidate();setDesc(e.target.value)}}/></label>
  {legacyIssue&&<p role="alert">历史组有无法读取的旧依赖或选项；必须明确删除/重建，不能静默修复或执行。</p>}
  <p>每个实际入口只出现一次。从「依赖步骤」选择必须先就绪的上游；同一个共享模型可以被多个节点引用。无依赖节点按顺序值、稳定步骤ID排列。</p>
  <div className="actions"><button disabled={busy||Number(choices.page||0)===0} onClick={()=>void entryPage(Number(choices.page)-1)}>上一页入口</button><button disabled={busy||choices.has_more!==true} onClick={()=>void entryPage(Number(choices.page||0)+1)}>下一页入口</button><span>入口第 {Number(choices.page||0)+1} 页（每页100）</span></div>
  {steps.map((s,i)=><fieldset className="group-step" key={s.id} aria-label={`组合步骤 ${i+1}`}><legend>步骤 {i+1} · {label(s)}</legend>
   <label>已审核入口<select aria-label={`步骤 ${i+1} 入口`} disabled={busy} value={s.entrypoint_id} onChange={e=>update(i,{entrypoint_id:e.target.value})}><option value="">请选择入口</option>{s.entrypoint_id&&!entryChoices.some(x=>x.entrypoint_id===s.entrypoint_id)&&<option value={s.entrypoint_id}>{s.entrypoint_id}（其他页或当前已不可见）</option>}{entryChoices.map(c=><option key={str(c.entrypoint_id)} value={str(c.entrypoint_id)} disabled={c.stored_review_present!==true&&c.entrypoint_id!==s.entrypoint_id}>{choiceName(c)}{c.stored_review_present===true?"":"（待审核）"}</option>)}</select></label>
   <label>顺序值<input type="number" min="0" max="10000" aria-label={`步骤 ${i+1} 顺序`} disabled={busy} value={s.step_order} onChange={e=>update(i,{step_order:Number(e.target.value)})}/></label>
   <label>依赖步骤（可多选）<select multiple size={Math.min(4,Math.max(2,steps.length-1))} aria-label={`步骤 ${i+1} 依赖`} disabled={busy} value={s.depends_on} onChange={e=>update(i,{depends_on:Array.from(e.target.selectedOptions,x=>x.value)})}>{steps.filter(x=>x.id!==s.id).map(x=><option key={x.id} value={x.id}>步骤 {steps.indexOf(x)+1} · {label(x)}</option>)}</select></label>
   <label className="group-check"><input type="checkbox" aria-label={`步骤 ${i+1} 允许就绪后复用`} checked={s.reuse_if_ready} disabled={busy} onChange={e=>update(i,{reuse_if_ready:e.target.checked})}/>未来若获得真实就绪和受管身份，可复用（现在不会复用任何进程）</label>
   <button disabled={busy||steps.length===1} onClick={()=>remove(i)}>移除此步骤</button>
  </fieldset>)}
  <div className="actions"><button disabled={busy||steps.length>=64} onClick={()=>{invalidate();setSteps(prev=>[...prev,newStep(prev.length)]);}}>添加步骤</button><button disabled={busy||legacyIssue||!steps.length||!name.trim()} onClick={()=>void preview(gid?"edit":"create")}>预览保存组合组</button>{gid&&<><button disabled={busy||legacyIssue} onClick={()=>void storedPlan()}>核对已保存拓扑</button><button disabled={busy} onClick={()=>void preview("delete")}>预览删除组合组配置</button></>}<button disabled={busy} onClick={invalidate}>取消预览</button></div>
  </>}
  {plan.topology!==undefined&&<section className="group-topology" aria-label="确定性依赖顺序"><h4>确定性拓扑（不执行）</h4>{rows(plan.nodes).map((n,i)=><p key={str(n.step_id)}><strong>{i+1}. {str(n.entrypoint_name)}</strong> · {str(n.program)} · {Array.isArray(n.depends_on)&&n.depends_on.length? `等待：${n.depends_on.map(id=>str(rows(plan.nodes).find(x=>x.step_id===id)?.entrypoint_name)||String(id)).join("、")}`:"无依赖"} · 退出策略 {str(n.exit_policy)} · 就绪未核实{Number(n.recorded_active_or_unverified_count)>0?"（有历史活跃/未知记录，不会接管或复用）":""}</p>)}<p>{str(plan.reason)}</p></section>}
  {str(receipt.digest)&&<section aria-label="组合组配置预览"><p>{obj(receipt.request).action==="delete"?`只删除组合组「${str(obj(receipt.before).name)}」及其 ${rows(obj(receipt.before).steps).length} 步配置；不删入口或文件、不停止进程。`:`保存 ${rows(obj(receipt.after).steps).length} 个入口和依赖顺序；未启动。 `}</p><button className="primary" disabled={busy} onClick={()=>void apply()}>确认修改组合组配置</button></section>}
  <details><summary>为什么现在只能保存组合组？</summary><p>配置保存成功并不代表服务可以安全启动。组合运行仍需要真实进程身份、就绪探测和恢复机制。</p><ol><li>只核实到 PID 或端口存在，并不代表是你审核的共享模型服务。</li><li>每个依赖都须重新核对身份和就绪结果；等待、失败或结果不明时不能启动下游。</li><li>只有已核实本轮失败入口及其子进程已安全清理，才允许单独重试；不重新拉起已确认的共享上游。</li><li>关闭软件后重开的旧记录只是历史，必须重新核实。（运行和重试尚未开放。）</li></ol></details>
  <button disabled aria-describedby="group-runtime-not-opened">启动组合组（尚未开放）</button><p id="group-runtime-not-opened">你现在可以整理并保存组合顺序；不会因此启动、停止或重启任何程序。</p>{message&&<p role="status">{message}</p>}
 </section>
}
export default function RuntimeGroups(){const [open,setOpen]=useState(false);return <section className="card" aria-label="组合启动"><h2>组合启动</h2><p>先整理依赖和入口，组执行尚未开放。</p><button onClick={()=>setOpen(x=>!x)}>{open?"收起组合组管理":"管理组合启动组"}</button>{open&&<GroupEditor/>}</section>}
