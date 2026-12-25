import React,{useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const label=(v:Json|undefined)=>v==="identity_rechecked"?"物理身份已复核（未运行）":v==="requires_review"?"身份或归属变化，待复核":"当前范围未知，保留历史记录";
const error=(v:unknown)=>{const x=String(v);return x.includes("ERR_DEPENDENCY_SCOPE_UNKNOWN")?"当前范围证据不足。请先完成所选两端的扫描，不会自动扫描其他目录。 "+x:x.includes("ERR_DEPENDENCY_IDENTITY_CHANGED")?"实际部署或入口已换物，不会继承旧关系。 "+x:x};
function eLabel(v:JsonObject){return str(v.name)+" · "+str(v.entry_path)+"（范围："+str(v.root_path)+"）"}
export function SharedDependencies({asset,onPick,onChanged,receipt,setReceipt}:{asset:JsonObject;onPick:(id:string)=>void;onChanged:()=>void;receipt:JsonObject;setReceipt:(v:JsonObject)=>void}){
 const [open,setOpen]=useState(false),[source,setSource]=useState<JsonObject>({}),[target,setTarget]=useState<JsonObject>({}),[a,setA]=useState(""),[b,setB]=useState(""),[query,setQuery]=useState(""),[appliedQuery,setAppliedQuery]=useState(""),[sp,setSp]=useState(1),[tp,setTp]=useState(1),[plan,setPlan]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[problem,setProblem]=useState("");
 const items=arr(asset.shared_dependencies);const outward=items.filter(x=>x.source_asset_id===asset.id),inward=items.filter(x=>x.target_asset_id===asset.id);
 useEffect(()=>{setOpen(false);setSource({});setTarget({});setA("");setB("");setPlan({});setProblem("")},[asset.id])
 async function load(sPage=1,tPage=1,q=""){setBusy(true);setProblem("");setPlan({});setA("");setB("");try{
  const src=obj(await rpc("assets.shared_dependency_choices",{asset_id:str(asset.id),page:sPage})),dst=obj(await rpc("assets.shared_dependency_choices",{query:q,page:tPage}));
  if(src.revision!==dst.revision)throw Error("台账已更新，请重新选择两端。");
  setSource(src);setTarget(dst);setSp(sPage);setTp(tPage);setAppliedQuery(q);setOpen(true)
 }catch(e){setProblem(error(e));setSource({});setTarget({})}finally{setBusy(false)}}
 const sa=arr(source.items),ta=arr(target.items).filter(v=>obj(v.selection).asset_id!==asset.id&&v.target_eligible===true);
 async function prepare(id?:string){setBusy(true);setProblem("");setPlan({});try{
  const args:JsonObject=id?{action:"remove_shared_dependency",relation_id:id,expected_revision:Number(obj(await rpc("system.health",{})).global_revision)}:{action:"mark_shared_dependency",source:obj(sa[Number(a)]?.selection),target:obj(ta[Number(b)]?.selection),expected_revision:Number(source.revision)};
  setPlan({...obj(await rpc("assets.relation_preview",args)),args});
 }catch(e){setProblem(error(e))}finally{setBusy(false)}}
 async function commit(){if(!plan.digest||busy)return;setBusy(true);setProblem("");try{const r=obj(await rpc("assets.adjust_relation",{...obj(plan.args),digest:str(plan.digest),expected_revision:Number(plan.expected_revision),confirm:true}));setReceipt(r);setPlan({});setOpen(false);onChanged()}catch(e){setProblem(error(e));setPlan({})}finally{setBusy(false)}}
 async function undo(){setBusy(true);setProblem("");try{await rpc("review.undo_batch",{batch_id:str(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt({});onChanged()}catch(e){setProblem(undoError(e))}finally{setBusy(false)}}
 function edge(r:JsonObject,forward:boolean){return <li key={str(r.relation_id)}><button onClick={()=>onPick(str(forward?r.target_asset_id:r.source_asset_id))}>{forward?"使用 → ":"← 被使用于 "}{str(forward?r.target_name:r.source_name)}</button><p className="pl-path">{str(r.source_entry)} → {str(r.target_entry)}</p><small>源：{label(r.source_state)}；目标：{label(r.target_state)}。{r.explicit_user===true?"人工确认":"来源未核实"}</small>{r.explicit_user===true&&<p><button disabled={busy} onClick={()=>void prepare(str(r.relation_id))}>解除这条共享依赖</button></p>}</li>}
 return <section aria-label="共享外部依赖" className="pl-editor"><h4>共享外部依赖</h4><p>独立工具可以被多个项目使用。只记录你确认的具体部署之间的方向，不合并、不隐藏、不运行，也不表示独占所有权。</p>
 <h5>本条目使用的工具（{outward.length}）</h5>{outward.length?<ul>{outward.map(r=>edge(r,true))}</ul>:<small>没有已确认的共享依赖；未确认不代表没有依赖。</small>}
 <h5>使用本条目的项目（{inward.length}）</h5>{inward.length?<ul>{inward.map(r=>edge(r,false))}</ul>:<small>没有已确认的消费者。</small>}{asset.shared_dependencies_truncated===true&&<p>关系较多，仅列前100条。</p>}
 <p><button disabled={busy} onClick={()=>void load()}>添加共享依赖</button></p>
 {open&&<div aria-label="选择共享依赖端点"><label>使用方入口<select aria-label="使用方入口" value={a} onChange={e=>{setA(e.target.value);setPlan({})}} disabled={busy}><option value="">请选择实际部署及入口</option>{sa.map((v,i)=><option key={i} value={i}>{eLabel(v)}</option>)}</select></label>{!sa.length&&<p>使用方没有可核对的独立入口，请先完成登记与扫描。</p>}
 {sp>1&&<button disabled={busy} onClick={()=>void load(sp-1,tp,appliedQuery)}>使用方上一页</button>}{source.has_more===true&&<button disabled={busy} onClick={()=>void load(sp+1,tp,appliedQuery)}>使用方下一页</button>}
 <label>查找独立工具<input aria-label="查找独立工具" value={query} onChange={e=>setQuery(e.target.value)}/></label><button disabled={busy} onClick={()=>void load(sp,1,query)}>查找已登记工具</button>
 <label>被使用的工具入口<select aria-label="被使用的工具入口" value={b} onChange={e=>{setB(e.target.value);setPlan({})}} disabled={busy}><option value="">请选择具体工具部署</option>{ta.map((v,i)=><option key={i} value={i}>{eLabel(v)}</option>)}</select></label>{!ta.length&&<p>暂无可选独立工具；不自动发现或归类。</p>}
 {tp>1&&<button disabled={busy} onClick={()=>void load(sp,tp-1,appliedQuery)}>工具上一页</button>}{target.has_more===true&&<button disabled={busy} onClick={()=>void load(sp,tp+1,appliedQuery)}>工具下一页</button>}
 <button disabled={busy||!a||!b} onClick={()=>void prepare()}>预览共享依赖</button><button disabled={busy} onClick={()=>{setOpen(false);setPlan({})}}>取消添加</button></div>}
 {plan.digest&&<section aria-label="共享关系确认"><h5>{plan.action==="mark_shared_dependency"?"确认新增共享依赖":"确认解除这条共享依赖"}</h5><p>{str(obj(plan.source).name)} → {str(obj(plan.target).name)}</p><p className="pl-path">{str(obj(plan.source).entry_path)} → {str(obj(plan.target).entry_path)}</p>{obj(plan.source).entry_identity_basis==="scope_observed_locked_project"&&<p>使用方历史入口没有正式物理身份锁；本次仅关联当前观察到的物理文件（{str(obj(obj(plan.source).entry_identity).file_id)}）。入口仍需单独核对，不会获得运行授权。</p>}<p>仅此两具体部署；不会删除文件、修改归属或启动程序。</p><button disabled={busy} onClick={()=>void commit()}>{plan.action==="mark_shared_dependency"?"确认保存共享依赖":"确认解除共享依赖"}</button><button disabled={busy} onClick={()=>setPlan({})}>取消预览</button></section>}
 {receipt.batch_id&&<p role="status">已保存本次台账变更。<button disabled={busy} onClick={()=>void undo()}>撤销本次共享关系变更</button></p>}{problem&&<p role="alert">{problem}</p>}
 </section>
}
