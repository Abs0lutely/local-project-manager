import {useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const txt=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
export function AssetMerge({source,close,onChanged}:{source:JsonObject;close:()=>void;onChanged:(id:string)=>void}){
 const [data,setData]=useState<JsonObject>({}),[target,setTarget]=useState(""),[preferred,setPreferred]=useState<string|null|undefined>(undefined),[plan,setPlan]=useState<JsonObject>({}),[receipt,setReceipt]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[error,setError]=useState("");
 const sourceID=txt(source.id),chosen=arr(data.items).find(r=>r.id===target);const locations=[...arr(data.source_locations),...arr(chosen?.locations)];
 useEffect(()=>{let active=true;void rpc("assets.merge_choices",{source_asset_id:sourceID}).then(v=>{if(active)setData(obj(v))}).catch(e=>{if(active)setError(String(e))});return()=>{active=false}},[sourceID]);
 useEffect(()=>{setPlan({})},[target,preferred]);
 const args={action:"merge_assets",source_asset_id:sourceID,target_asset_id:target,preferred_deployment_id:preferred??null,expected_revision:Number(data.revision)};
 async function preview(){if(!chosen||preferred===undefined||busy)return;setBusy(true);setError("");try{setPlan(obj(await rpc("assets.relation_preview",args)))}catch(e){setError("没有合并："+String(e))}finally{setBusy(false)}}
 async function apply(){if(!plan.confirm_token||busy)return;setBusy(true);setError("");try{const r=obj(await rpc("assets.adjust_relation",{...args,confirm_token:plan.confirm_token,confirm:true}));setReceipt(r);setPlan({});onChanged(txt(r.retained_asset_id))}catch(e){setError("没有合并："+String(e));setPlan({})}finally{setBusy(false)}}
 async function undo(){if(busy||!receipt.batch_id||!window.confirm("只撤销刚才的主项合并，保留所有文件？"))return;setBusy(true);setError("");try{await rpc("review.undo_batch",{batch_id:txt(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt({});onChanged(sourceID);close()}catch(e){setError(undoError(e))}finally{setBusy(false)}}
 return <section aria-label="合并已登记重复软件" className="pl-editor"><h3>把两个已登记条目合为一个软件</h3><p>当前源软件：{txt(source.display_name)}。请选择要保留的主项。只有你确定它们实际上是同一个软件，才继续。不会移动或删除任何文件，也不会合并物理身份；不同的备注和无法核实的关系会阻止合并。</p>
 {error&&<p role="alert">{error}</p>}{receipt.batch_id?<><p role="status">已合并为一个主项，保留 {Number(receipt.deployment_count)} 个独立位置。源主项的记录仅在台账内移除，保留可撤回证据。</p><button disabled={busy} onClick={()=>void undo()}>撤销本次主项合并</button></>:<>
 {data.supported===false?<p>此类条目暂不支持合并。</p>:<><label>保留哪个软件主项<select aria-label="保留哪个软件主项" disabled={busy} value={target} onChange={e=>{setTarget(e.target.value);setPreferred(undefined)}}><option value="">先选择目标</option>{arr(data.items).map(r=><option key={txt(r.id)} value={txt(r.id)}>{txt(r.name)}</option>)}</select></label>
 {chosen&&<><p>所有位置都会保留。请选择合并后的首选位置：</p><ul>{locations.map(r=><li key={txt(r.id)}><label><input type="radio" name="merge-preferred" aria-label={"首选 "+txt(r.label)} checked={preferred===r.id} disabled={busy} onChange={()=>setPreferred(txt(r.id))}/>{txt(r.path)||txt(r.label)}{r.preferred===true?"（此前首选）":""}</label></li>)}</ul><label><input type="radio" name="merge-preferred" checked={preferred===null} disabled={busy} onChange={()=>setPreferred(null)}/>合并后暂不指定首选位置</label>
 <button disabled={busy||preferred===undefined} onClick={()=>void preview()}>预览合并主项</button></>}</>}
 {plan.confirm_token&&<section aria-label="正式合并预览"><h4>将保留：{txt(plan.retained_name)}</h4><p>源主项 {txt(plan.source_name)} 只从台账移除。{arr(plan.locations).length} 个部署和原入口保持独立，标签合并，单方备注会保留；无法兼容的内容不会覆盖。</p><ul>{arr(plan.locations).map(r=><li key={txt(r.id)}>{txt(r.path)}{r.preferred===true?"（合并后首选）":""}</li>)}</ul><p>预览十五分钟有效，台账变化须重新核对。</p><button disabled={busy} onClick={()=>void apply()}>确认合并为一个软件</button><button disabled={busy} onClick={()=>setPlan({})}>取消预览</button></section>}</>}
 <button disabled={busy} onClick={close}>关闭合并面板</button></section>
}
