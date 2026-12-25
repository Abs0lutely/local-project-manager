import React,{useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
export function Suites({root,session,reload,onChanged}:{root:string;session:string;reload:number;onChanged:()=>void}){
 const [data,setData]=useState<JsonObject>({}),[plan,setPlan]=useState<JsonObject>({}),[receipt,setReceipt]=useState<JsonObject>({}),[error,setError]=useState(""),[busy,setBusy]=useState(false);
 useEffect(()=>{let active=true;void rpc("suite.status",{root_id:root,session_id:session,include_local_labels:true}).then(v=>{if(active)setData(obj(v))}).catch(()=>{if(active)setData({})});return()=>{active=false}},[root,session,reload]);
 async function prepare(path:string){if(busy)return;setBusy(true);setError("");setPlan({});try{const args={root_id:root,session_id:session,relative_path:path,expected_revision:Number(data.revision)};const p=obj(await rpc("suite.preview",args));setPlan({...p,args})}catch(e){setError(String(e))}finally{setBusy(false)}}
 async function apply(){if(!plan.digest||busy)return;setBusy(true);setError("");try{const r=obj(await rpc("suite.apply",{...obj(plan.args),confirm:true,digest:str(plan.digest)}));setReceipt(r);setPlan({})}catch(e){setError(String(e));setPlan({})}finally{setBusy(false)}}
 async function undo(){if(!receipt.batch_id||busy)return;setBusy(true);setError("");try{await rpc("review.undo_batch",{batch_id:str(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt({});onChanged()}catch(e){setError(undoError(e))}finally{setBusy(false)}}
 if(!arr(data.items).length&&!receipt.batch_id)return null;
 return <section aria-label="合集正式登记"><h4>共同分发的工具合集</h4><p>总入口与共同分发说明、子项目及共同资源配置均须核实。仅用户确认登记，不执行总入口或工具。</p>
 {arr(data.items).map(v=><p key={str(v.relative_path)}>{str(v.relative_path)} · {Number(v.child_count)} 个子项目 {v.existing_group===true?" · 已有关系，请在项目库核对":" "} <button disabled={busy||v.candidate!==true||!!receipt.batch_id} onClick={()=>void prepare(str(v.relative_path))}>预览登记合集</button></p>)}
 {!data.current_complete&&<p>本轮来源不完整，保留旧记录；不能登记。</p>}
 {plan.digest&&<section aria-label="合集登记确认"><h5>确认登记 {str(plan.parent)}</h5><p>1 个合集主项，{Number(plan.child_count)} 个子项目不重复计数；共享模型 {Number(plan.shared_resources)}，共同环境 {Number(plan.environments)}。</p><ul>{Array.isArray(plan.members)&&plan.members.map(m=><li key={str(m)}>{str(m)}</li>)}</ul><p>入口锁定待核对，不会运行文件。</p><button disabled={busy} onClick={()=>void apply()}>确认登记合集和共享关系</button><button onClick={()=>setPlan({})}>取消</button></section>}
 {receipt.batch_id&&<p role="status">登记成功：1 个合集主项，{Number(receipt.children)} 个子项目，{Number(receipt.resources)} 份共享模型，{Number(receipt.environment_count)} 个共用环境。 <button disabled={busy} onClick={()=>void undo()}>撤销合集登记</button> <button disabled={busy} onClick={()=>{setReceipt({});onChanged()}}>刷新发现</button></p>}
 {error&&<p role="alert">{error}</p>}</section>
}
export function SuiteLedgerDetails({asset,onSelect}:{asset:JsonObject;onSelect:(id:string)=>void}){
 const children=arr(asset.suite_members),resources=arr(asset.suite_shared_resources),env=arr(asset.suite_shared_environments);
 if(!children.length&&!resources.length&&!env.length)return null;
 return <section aria-label="正式合集和共享关系"><h4>合集子项目与共享依赖</h4>
 {children.length>0&&<ul>{children.map(c=>{const top=c.parent_asset_id===asset.id;return <li key={str(c.relation_id)}><button onClick={()=>onSelect(str(top?c.child_asset_id:c.parent_asset_id))}>{top?"子项目：":"所属合集："}{str(top?c.child_name:c.parent_name)}{top&&c.child_is_pinned===true?" · 置顶":""}</button></li>})}</ul>}
 {resources.map(g=><details key={str(g.id)}><summary>共享模型 {str(g.name)} · {Number(g.consumer_count)} 个已确认引用</summary><p className="pl-path">{str(g.path)}</p><p>逻辑文件长度 {typeof g.logical_bytes==="number"?g.logical_bytes+" 字节":"未知"}。仅一份物理记录，不重复计入首页；不表示当前可运行或能删除。</p><h5>反向查看使用项目</h5><ul>{arr(g.consumers).map(c=><li key={str(c.asset_id)}><button onClick={()=>onSelect(str(c.asset_id))}>{str(c.name)}</button></li>)}</ul>{Number(g.consumer_count)>arr(g.consumers).length&&<p>仅显示前100个引用。</p>}</details>)}
 {env.map(e=><details key={str(e.id)}><summary>共用环境 {str(e.name)}</summary><p className="pl-path">{str(e.path)}</p><p>已登记配置引用，运行解释器及可用性未验证。</p></details>)}
 {asset.suite_relations_truncated===true&&<p>关系列表有上限，请分别查看子项目。</p>}</section>
}
