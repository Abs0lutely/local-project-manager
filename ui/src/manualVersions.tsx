import {useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const txt=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const parent=(s:string)=>s.includes("/")?s.slice(0,s.lastIndexOf("/")):".";
const ver=(s:string)=>/^\d+(\.\d+){0,3}$/.test(s)?s.split(".").map(Number).concat([0,0,0,0]).slice(0,4).join("."):"";
function eligible(p:string,v:string,container:string){const d=parent(p),n=d.split("/").pop()||"";return d!=="."&&parent(d)===container&&!!ver(n)&&ver(n)===ver(v)}
export function ManualVersionChoice({group,root,session,revision,onChanged,close}:{group:JsonObject;root:string;session:string;revision:number;onChanged:()=>void;close:()=>void}){
 const meta=obj(group.metadata),path=txt(group.path),container=parent(parent(path));const picks=[{relative_file:path,version:meta.version},...arr(meta.possible_version_paths)].filter(x=>eligible(txt(x.relative_file),txt(x.version),container));
 const [selected,setSelected]=useState<string[]>([]),[name,setName]=useState(txt(meta.product)),[preferred,setPreferred]=useState(""),[plan,setPlan]=useState<JsonObject>({}),[receipt,setReceipt]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[error,setError]=useState("");
 useEffect(()=>{setPlan({})},[revision,selected,preferred,name]);
 const args={root_id:root,session_id:session,expected_revision:revision,display_name:name,entry_paths:selected,preferred_path:preferred||null};
 async function prepare(){if(busy||selected.length<2||selected.length>8)return;setBusy(true);setError("");try{setPlan(obj(await rpc("product.manual_versions_preview",args)))}catch(e){setError("不能安全登记本组："+String(e))}finally{setBusy(false)}}
 async function apply(){if(!plan.digest||busy)return;setBusy(true);setError("");try{setReceipt(obj(await rpc("product.manual_versions_apply",{...args,digest:plan.digest,confirm:true})));setPlan({});onChanged()}catch(e){setError("登记未完成："+String(e));setPlan({})}finally{setBusy(false)}}
 async function undo(){if(busy||!receipt.batch_id||!window.confirm("只撤回刚才的软件和版本台账，保留所有文件？"))return;setBusy(true);setError("");try{await rpc("review.undo_batch",{batch_id:txt(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt({});setSelected([]);onChanged()}catch(e){setError(undoError(e))}finally{setBusy(false)}}
 return <aside aria-label="人工确认同产品多部署" className="trial-preview"><h4>多个版本，一个软件条目</h4><p>文件内声明显示可能同产品，但不是身份认证。请只勾选你确认属于同一个软件的版本，并在每个位置确认该文件就是正常使用的入口。不同软件即使同名也不能合在一起。只支持并排的独立版本目录，不将公共根启动器判为一套独立软件。</p>
 {error&&<p role="alert">{error}</p>}{receipt.batch_id?<><p role="status">已登记一个软件主项、{Number(receipt.deployment_count)} 个独立版本位置，全部运行入口仍锁定。</p><button disabled={busy||revision!==Number(receipt.global_revision)} onClick={()=>void undo()}>撤销本次版本登记</button></>:<>
 {picks.length<2?<p>当前没有两份可核对的并列版本目录。保持文件为待辨认线索。</p>:<><label>软件名称 <input aria-label="软件名称" value={name} disabled={busy} onChange={e=>setName(e.target.value)}/></label>
 <ul>{picks.map(r=>{const p=txt(r.relative_file);return <li key={p}><label><input type="checkbox" aria-label={"确认版本入口 "+p} disabled={busy} checked={selected.includes(p)} onChange={e=>{setSelected(v=>e.target.checked?[...v,p]:v.filter(x=>x!==p));if(!e.target.checked&&preferred===p)setPreferred("")}}/>确认：{p} · {txt(r.version)}</label>{selected.includes(p)&&<label><input type="radio" name="preferred-version" checked={preferred===p} disabled={busy} onChange={()=>setPreferred(p)}/>设为首选位置（不运行）</label>}</li>})}</ul>
 <label><input type="radio" name="preferred-version" checked={!preferred} disabled={busy} onChange={()=>setPreferred("")}/>不指定首选，暂时未知</label><button disabled={busy||selected.length<2||selected.length>8||!name.trim()} onClick={()=>void prepare()}>预览同产品版本登记</button></>}
 {plan.digest&&<section aria-label="同产品多部署确认"><p>将建立一个软件条目，保留 {Number(plan.deployment_count)} 个独立版本位置；不移动、合并或运行文件。每个入口保持锁定。</p><ul>{arr(plan.locations).map(r=><li key={txt(r.entry_path)}>{txt(r.entry_path)} · {txt(r.version)}{r.preferred===true?"（首选）":""}</li>)}</ul><button disabled={busy} onClick={()=>void apply()}>确认这些是同一软件的版本</button><button disabled={busy} onClick={()=>setPlan({})}>取消预览</button></section>}</>}
 <button disabled={busy} onClick={close}>关闭</button></aside>
}
