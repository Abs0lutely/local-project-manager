import React,{useState,useEffect} from "react";
import {rpc,Json,JsonObject} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const list=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const s=(v:Json|undefined)=>typeof v==="string"?v:"";
const num=(v:Json|undefined)=>typeof v==="number"?v:0;
const readable=(v:number,precision=3)=>new Intl.NumberFormat("zh-CN",{maximumFractionDigits:precision}).format(v);
const validBytes=(v:Json|undefined):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0;
export function gbLabel(v:Json|undefined):string{
 if(!validBytes(v))return "未知";
 if(v<1024)return readable(v,0)+" B";
 if(v<1024**2)return readable(v/1024)+" KiB";
 if(v<1024**3)return readable(v/1024**2)+" MiB";
 return readable(v/1024**3)+" GiB（"+readable(v/1e9,9)+" GB 十进制）";
}
export const byteTitle=(v:Json|undefined)=>validBytes(v)?readable(v,0)+" 字节（逻辑大小）":"大小未知";
const reasons:Record<string,string>={not_measured_or_deployment_changed:"尚未核验或位置已变化",missing_registered_identity:"已登记物理身份不足",deployment_health_unknown_or_incomplete:"位置离线或不完整",entry_budget:"达到本轮条目上限",time_budget:"超过核验时间预算",asset_size_budget:"本项目剩余预算不足",depth_boundary:"目录超过安全深度",link_or_reparse_unknown:"含不跟随的链接或重解析目录",scope_or_catalog_unverified:"范围或台账保护边界不可核验",scope_or_program_unverified:"范围或程序保护边界不可核验",registered_identity_changed:"登记物理对象已变化",unreadable_directory:"目录无法完整读取",unreadable_file:"文件元数据无法读取",metadata_changed_between_passes:"两次元数据观察不一致",receipt_unverified:"既有体积证据无法核实"};
function reason(v:Json|undefined){return reasons[s(v)]||"范围无法完整核验"}
export function SizeReceipt({assetId,refresh,onChanged}:{assetId:string;refresh:number;onChanged:()=>void}){
 const [open,setOpen]=useState(false),[data,setData]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[err,setErr]=useState("");
 useEffect(()=>{if(!open)return;let valid=true;setErr("");void rpc("assets.size_status",{asset_id:assetId}).then(v=>{if(valid)setData(obj(v))}).catch(e=>{if(valid)setErr(String(e))});return()=>{valid=false}},[open,assetId,refresh]);
 async function measure(){if(busy||!num(data.revision)||!window.confirm("只核验此项目已登记的活动部署位置的文件元数据，不读取文件内容、不运行软件、不删除文件。两次完整观察受安全预算限制，不完整则标未知。继续？"))return;setBusy(true);setErr("");try{const v=obj(await rpc("assets.measure_size",{asset_id:assetId,expected_revision:num(data.revision),confirm:true}));setData(v);onChanged()}catch(e){setErr(String(e))}finally{setBusy(false)}}
 return <details onToggle={e=>setOpen(e.currentTarget.open)}><summary>已登记部署的体积核验</summary>{open&&<section aria-label="已登记部署体积"><p>关联逻辑文件体积（同一物理文件硬链接折叠）：<strong title={byteTitle(data.logical_bytes)}>{gbLabel(data.logical_bytes)}</strong></p><p className="pl-sub">显示 B、KiB、MiB、GiB（1024 进位）；筛选阈值仍为十进制 GB（1 GB = 1,000,000,000 B）。上次完整元数据观察，不含登记部署之外的共享资源或环境，不等于实际占用、独占大小或可释放空间。无法完整核验时显示未知，不按 0 计算。</p>{list(data.items).map(d=><article key={s(d.deployment_id)}><p>{d.state==="complete"?<span title={byteTitle(d.logical_bytes)}>{gbLabel(d.logical_bytes)}</span>:"大小未知："+reason(d.reason)}{d.observed_at?" · 核验时间 "+s(d.observed_at):""}</p></article>)}{err&&<p role="alert">{err}</p>}<button type="button" disabled={busy||!num(data.revision)||data.upgrade_required===true} onClick={()=>void measure()}>{busy?"正在两次核验元数据…":"核验此项目的体积"}</button></section>}</details>
}
function exactMin(v:string):number|null{
 if(!v.trim())return null;
 const m=/^(\d{1,7})(?:\.(\d{1,9}))?$/.exec(v.trim());
 if(!m)throw Error("请输入有效的十进制 GB（最多9位小数）");
 const bytes=BigInt(m[1])*1000000000n+BigInt((m[2]||"").padEnd(9,"0"))+1n;
 if(bytes>BigInt(Number.MAX_SAFE_INTEGER))throw Error("大小阈值太大");
 return Number(bytes)
}
export function DynamicViews({ready,refresh,currentQuery,onApply}:{ready:boolean;refresh:number;currentQuery:string;onApply:(filter:JsonObject,savedId:string)=>void}){
 const [open,setOpen]=useState(false),[rows,setRows]=useState<JsonObject[]>([]),[rev,setRev]=useState(0),[id,setId]=useState("");
 const [name,setName]=useState(""),[gb,setGb]=useState("10"),[days,setDays]=useState("180"),[other,setOther]=useState<JsonObject>({}),[err,setErr]=useState(""),[busy,setBusy]=useState(false);
 const [local,setLocal]=useState(0);
 useEffect(()=>{if(!open||!ready)return;let alive=true;void rpc("views.list",{}).then(v=>{if(alive){const r=obj(v);setRows(list(r.items));setRev(num(r.revision))}}).catch(e=>{if(alive)setErr(String(e))});return()=>{alive=false}},[open,ready,refresh,local]);
 function select(v:string){
  setId(v);setErr("");const row=rows.find(x=>x.id===v);const filter=obj(row?.filter);setName(s(row?.name));
  setGb(typeof filter.min_size_bytes==="number"?String(Math.max(0,filter.min_size_bytes-1)/1e9):"");
  setDays(typeof filter.idle_days==="number"?String(filter.idle_days):"");setOther(filter);
  if(!v){setGb("10");setDays("180");}
 }
 function draft():JsonObject{
  const f:JsonObject={...other};delete f.min_size_bytes;delete f.idle_days;
  const bound=exactMin(gb);if(bound!==null)f.min_size_bytes=bound;
  if(days.trim()){
    const d=Number(days);if(!Number.isInteger(d)||d<1||d>36500)throw Error("闲置天数必须为1至36500的整数");
    f.idle_days=d;delete f.usage_status;
  }
  if(!id&&currentQuery.trim())f.query=currentQuery.trim();
  return f
 }
 async function save(update:boolean){if(busy||!name.trim()||!rev)return;setErr("");setBusy(true);try{
   const filter=draft();const result=obj(await rpc("views.save",{name:name.trim(),filter,expected_revision:rev,confirm:true,...(update&&id?{view_id:id}:{})}));
   setId(s(result.id));setRev(num(result.revision));setOther(obj(result.filter));setLocal(x=>x+1);onApply(obj(result.filter),s(result.id));
 }catch(e){setErr(String(e));setLocal(x=>x+1)}finally{setBusy(false)}}
 return <details onToggle={e=>setOpen(e.currentTarget.open)}><summary>动态集合：按大小和成功使用时间筛选</summary>{open&&<section aria-label="动态集合筛选">
 <p>逻辑体积阈值采用十进制 GB，严格大于；闲置按最后一次成功核验使用时间严格超过所设天数。未知体积或时间不会进入符合条件的集合。无需重新扫描目录。</p>
 <label>已保存动态集合<select aria-label="已保存动态集合" value={id} onChange={e=>select(e.target.value)}><option value="">新集合</option>{rows.map(v=><option key={s(v.id)} value={s(v.id)}>{s(v.name)}</option>)}</select></label>
 <button type="button" disabled={!id||busy} onClick={()=>{const row=rows.find(x=>x.id===id);if(row)onApply(obj(row.filter),id)}}>打开已保存集合</button>
 <label>逻辑体积大于（GB）<input aria-label="逻辑体积大于（GB）" inputMode="decimal" value={gb} onChange={e=>setGb(e.target.value)} placeholder="留空不限"/></label>
 <label>闲置超过（天）<input aria-label="闲置超过（天）" inputMode="numeric" value={days} onChange={e=>setDays(e.target.value)} placeholder="留空不限"/></label>
 <label>动态集合名称<input aria-label="动态集合名称" maxLength={160} value={name} onChange={e=>setName(e.target.value)}/></label>
 <div className="pl-footer"><button type="button" disabled={busy} onClick={()=>{setErr("");try{onApply(draft(),"")}catch(e){setErr(String(e))}}}>应用组合条件</button><button type="button" disabled={busy||!name.trim()||!rev} onClick={()=>void save(false)}>保存新动态集合</button><button type="button" disabled={busy||!id||!name.trim()||!rev} onClick={()=>void save(true)}>更新当前集合</button><button type="button" disabled={busy} onClick={()=>onApply({},"")}>清除组合筛选</button></div>{err&&<p role="alert">{err}</p>}
 </section>}</details>
}
export function UnknownSizeUsage({results,onSelect}:{results:JsonObject;onSelect:(id:string)=>void}){
 return <>{[{key:"unknown_usage",title:"使用时间未知",explanation:"没有可靠的成功验证运行时间，不能判断闲置超过设定天数。"},{key:"unknown_size",title:"大小未知",explanation:"尚未完成可靠体积核验，不进入大小阈值结果。"}].map(x=>{
   const count=num(results[x.key+"_assets"]);if(!count)return null;return <section key={x.key} aria-label={x.title}><h3>{x.title}（{count}）</h3><p>{x.explanation}</p>{list(results[x.key+"_items"]).map(v=><button type="button" key={s(v.id)} onClick={()=>onSelect(s(v.id))}>{s(v.display_name)} · <span title={byteTitle(v.size_bytes)}>{gbLabel(v.size_bytes)}</span></button>)}{count>20&&<small>仅显示前20项。</small>}</section>
 })}</>
}
