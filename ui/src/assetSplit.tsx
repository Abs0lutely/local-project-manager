import {useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const txt=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
export function AssetSplit({source,close,onChanged}:{source:JsonObject;close:()=>void;onChanged:(id:string)=>void}){
 const [data,setData]=useState<JsonObject>({}),[move,setMove]=useState(""),[name,setName]=useState(""),[pref,setPref]=useState<string|null|undefined>(undefined),[keep,setKeep]=useState(false),[plan,setPlan]=useState<JsonObject>({}),[receipt,setReceipt]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[error,setError]=useState("");
 const aid=txt(source.id),locations=arr(data.locations),selected=locations.find(x=>x.id===move),remaining=locations.filter(x=>x.id!==move);
 const args={action:"split_deployment",source_asset_id:aid,deployment_id:move,new_name:name,remaining_preferred_deployment_id:pref??null,metadata_policy:"keep_on_source",expected_revision:Number(data.revision)};
 useEffect(()=>{let active=true;rpc("assets.split_choices",{source_asset_id:aid}).then(v=>{if(active)setData(obj(v))}).catch(e=>{if(active)setError(String(e))});return()=>{active=false}},[aid]);
 useEffect(()=>{setPlan({})},[move,name,pref,keep]);
 const can=!!selected&&name.trim()===name&&!!name&&name!==data.source_name&&pref!==undefined&&keep&&!busy;
 async function preview(){if(!can)return;setBusy(true);setError("");try{setPlan(obj(await rpc("assets.relation_preview",args)))}catch(e){setError("未拆分："+String(e))}finally{setBusy(false)}}
 async function apply(){if(!plan.confirm_token||!can)return;setBusy(true);try{const r=obj(await rpc("assets.adjust_relation",{...args,confirm_token:plan.confirm_token,confirm:true}));setReceipt(r);setPlan({});onChanged(txt(r.new_asset_id))}catch(e){setError("未拆分："+String(e));setPlan({})}finally{setBusy(false)}}
 async function undo(){if(!receipt.batch_id||busy||!window.confirm("仅撤销本次台账拆分，文件不变？"))return;setBusy(true);try{await rpc("review.undo_batch",{batch_id:txt(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt({});onChanged(aid);close()}catch(e){setError(undoError(e))}finally{setBusy(false)}}
 const m=obj(data.source_metadata);
 return <section aria-label="拆分已登记部署" className="pl-editor"><h3>把一个位置独立为新软件</h3><p>原软件：{txt(source.display_name)}。如果误把两个软件登记在一起，可以拆开其中一个位置。原位置和入口保持不变，不移动或删除文件，不生成个人识别规则。</p>{error&&<p role="alert">{error}</p>}
 {receipt.batch_id?<><p role="status">已建立一个新主项，原主项仍保留其他位置及原资料。</p><button disabled={busy} onClick={()=>void undo()}>撤销本次位置拆分</button></>:data.supported===false?<p>此类条目或仅有一个位置，暂不支持拆分。</p>:<>
 <label>要拆出的部署<select aria-label="要拆出的部署" value={move} disabled={busy} onChange={e=>{setMove(e.target.value);setPref(undefined);setKeep(false);setName("")}}><option value="">请选择位置</option>{locations.map(x=><option key={txt(x.id)} value={txt(x.id)}>{txt(x.path)||txt(x.label)}{x.preferred===true?"（原首选）":""}</option>)}</select></label>
 {selected&&<><label>新软件名称<input aria-label="新软件名称" value={name} disabled={busy} maxLength={256} onChange={e=>setName(e.target.value)}/></label><p>新软件唯一位置将成为它的首选。请明确原软件的剩余首选：</p><ul>{remaining.map(x=><li key={txt(x.id)}><label><input type="radio" name="split-remaining" aria-label={"原软件首选 "+txt(x.label)} checked={pref===x.id} disabled={busy} onChange={()=>setPref(txt(x.id))}/>{txt(x.path)||txt(x.label)}{x.preferred===true?"（原首选）":""}</label></li>)}</ul><label><input type="radio" name="split-remaining" checked={pref===null} disabled={busy} onChange={()=>setPref(null)}/>原软件暂不指定首选</label>
 <h4>原软件资料保留在哪里？</h4><p>现有用途：{txt(m.primary_purpose)||"未填写"}；备注：{txt(m.quick_note)||"未填写"}；描述：{txt(m.description)||"未填写"}；标签：{txt(m.tags_json)||"[]"}。收藏、置顶、图标等仍留在原软件，新条目资料为空；你可以拆分后单独编辑。</p><label><input type="checkbox" checked={keep} disabled={busy} onChange={e=>setKeep(e.target.checked)}/>我确认所有原软件资料保留在原主项，不复制到新主项</label><button disabled={!can} onClick={()=>void preview()}>预览位置拆分</button></>}
 {plan.confirm_token&&<section aria-label="正式拆分预览"><h4>新主项：{txt(plan.new_name)}</h4><p>独立位置：{txt(plan.moved_location)}。按已核实物理身份保留、重新归属 {Number(plan.candidate_history_count)} 条相关候选历史。{arr(plan.preserved_locations).length} 个位置留在原软件。原软件资料保留，新条目资料为空。</p><ul>{arr(plan.preserved_locations).map(x=><li key={txt(x.id)}>{txt(x.path)}{x.preferred===true?"（原软件拆分后首选）":""}</li>)}</ul><p>预览十五分钟有效；不兼容的关系、人工锁、来源或知识记录会阻止拆分。</p><button disabled={busy} onClick={()=>void apply()}>确认拆分为新软件</button><button disabled={busy} onClick={()=>setPlan({})}>取消拆分预览</button></section>}</>}
 <button disabled={busy} onClick={close}>关闭拆分面板</button></section>
}
