import React,{useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
export function ComponentChoice({sid,relative,onChanged}:{sid:string;relative:string;onChanged:()=>void}){
 const [data,setData]=useState<JsonObject>({}),[selected,setSelected]=useState(""),[busy,setBusy]=useState(false),[err,setErr]=useState(""),[receipt,setReceipt]=useState<JsonObject>({}),[plan,setPlan]=useState<JsonObject>({});
 async function load(){setBusy(true);setErr("");try{setData(obj(await rpc("assets.component_choices",{scan_id:sid,relative_path:relative})));setSelected("");setPlan({})}catch(e){setErr(String(e));setData({})}finally{setBusy(false)}}
 async function prepare(){const parent=arr(data.choices).find(x=>x.deployment_id===selected);if(!parent||busy)return;setBusy(true);setErr("");setPlan({});
  try{const args={action:"mark_bundled",scan_id:sid,relative_path:relative,parent_asset_id:str(parent.asset_id),parent_deployment_id:str(parent.deployment_id)};
   const p=obj(await rpc("assets.relation_preview",args));setPlan({...p,args});
  }catch(e){setErr(String(e))}finally{setBusy(false)}
 }
 async function link(){if(!plan.digest||busy)return;setBusy(true);setErr("");try{
   const r=obj(await rpc("assets.adjust_relation",{...obj(plan.args),confirm:true,expected_revision:Number(plan.expected_revision),digest:str(plan.digest)}));setReceipt(r);setPlan({});
  }catch(e){setErr(String(e));setPlan({})}finally{setBusy(false)}
 }
 async function undo(){if(!window.confirm("撤销刚才的台账归属，不删除磁盘文件？"))return;setBusy(true);setErr("");try{await rpc("review.undo_batch",{batch_id:str(receipt.batch_id),confirm:true,expected_revision:Number(receipt.global_revision)});setReceipt({});setData({});onChanged()}catch(e){setErr(undoError(e))}finally{setBusy(false)}}
 return <section aria-label="人工选择随附归属"><h5>随附工具归属</h5><p>只列出本轮文件所在路径内、已有台账且物理身份核实的项目。目录相邻不代表归属；由你确认。未确认仍为未知。</p>
 <button disabled={busy||!!receipt.batch_id} onClick={()=>void load()}>选择所属项目</button>
 {Array.isArray(data.choices)&&<><label>所属项目<select aria-label="所属项目" value={selected} onChange={e=>{setSelected(e.target.value);setPlan({})}} disabled={busy||!!receipt.batch_id}><option value="">请选择实际父项目</option>{arr(data.choices).map(x=><option key={str(x.deployment_id)} value={str(x.deployment_id)}>{str(x.name)} · {str(x.path)}</option>)}</select></label>
 {!arr(data.choices).length&&<p>没有可确认的父项目。先登记实际父项目，确保完成扫描。</p>}
 <button disabled={!selected||busy||!!receipt.batch_id} onClick={()=>void prepare()}>预览随附归属</button>
 {plan.digest&&<section aria-label="归属确认"><p>归入：{str(obj(plan.parent).name)} · {str(obj(plan.parent).path)}</p><p>不合并同名文件、不执行、不修改磁盘。</p><button disabled={busy} onClick={()=>void link()}>确认归入随附组件</button> <button disabled={busy} onClick={()=>setPlan({})}>取消</button></section>}</>}
 {receipt.batch_id&&<p role="status">已保存人工归属；不再重复计入主项。 <button disabled={busy} onClick={()=>{onChanged();setReceipt({});setData({});setSelected("")}}>刷新发现结果</button> <button disabled={busy} onClick={()=>void undo()}>撤销归属登记</button></p>}
 {err&&<p role="alert">{err}</p>}</section>
}
export function LibraryComponents({asset,onChanged,onSelect,receipt,setReceipt}:{asset:JsonObject;onChanged:()=>void;onSelect:(id:string)=>void;receipt:JsonObject;setReceipt:(v:JsonObject)=>void}){
 const [error,setError]=useState(""),[busy,setBusy]=useState(false),[plan,setPlan]=useState<JsonObject>({});
 useEffect(()=>{setError("");setPlan({})},[asset.id]);
 async function prepareDetach(id:string){if(busy)return;setBusy(true);setError("");setPlan({});try{const args={action:"unassign_parent",relation_id:id};const p=obj(await rpc("assets.relation_preview",args));setPlan({...p,args})}catch(e){setError(String(e))}finally{setBusy(false)}}
 async function detach(){if(!plan.digest||busy)return;setBusy(true);setError("");try{setReceipt(obj(await rpc("assets.adjust_relation",{...obj(plan.args),expected_revision:Number(plan.expected_revision),digest:str(plan.digest),confirm:true})));setPlan({});onChanged()}catch(e){setError(String(e));setPlan({})}finally{setBusy(false)}}
 async function undo(){if(busy||!receipt.batch_id)return;setBusy(true);setError("");try{await rpc("review.undo_batch",{batch_id:str(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt({});onChanged()}catch(e){setError(undoError(e))}finally{setBusy(false)}}
 if(!arr(asset.component_relations).length&&!receipt.batch_id)return null;
 return <section aria-label="正式随附关系"><h4>随附组件和所属项目</h4><p>人工确认的历史台账关系，不证明当前可运行；路径换物不会继承旧身份。</p><ul>{arr(asset.component_relations).map(r=>{const parent=r.parent_asset_id===asset.id;return <li key={str(r.relation_id)}><button onClick={()=>onSelect(str(parent?r.child_asset_id:r.parent_asset_id))}>{parent?"随附：":"所属："}{str(parent?r.child_name:r.parent_name)}</button><p className="pl-path">{str(r.last_confirmed_path)}</p>{r.explicit_user===true&&<button disabled={busy} onClick={()=>void prepareDetach(str(r.relation_id))}>解除随附归属</button>}</li>})}</ul>{plan.digest&&<section aria-label="解除归属确认"><p>子工具保留独立条目；不删除文件。</p><button disabled={busy} onClick={()=>void detach()}>确认解除归属</button><button onClick={()=>setPlan({})}>取消</button></section>}{receipt.batch_id&&<p role="status">归属已解除，记录仍保留。 <button disabled={busy} onClick={()=>void undo()}>撤销解除</button></p>}{error&&<p role="alert">{error}</p>}</section>
}
