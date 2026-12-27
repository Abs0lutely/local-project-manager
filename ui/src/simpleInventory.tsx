import React,{useEffect,useRef,useState} from "react";
import {rpc,Json,RpcError} from "./rpc";

const obj=(v:unknown):v is Record<string,unknown>=>v!==null&&typeof v==="object"&&!Array.isArray(v);
const count=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0;
const digest=(v:unknown):v is string=>typeof v==="string"&&/^[0-9a-f]{64}$/.test(v);
const identity=(x:unknown,y:unknown)=>obj(x)&&obj(y)&&typeof x.file_id==="string"&&!!x.file_id&&typeof x.volume_id==="string"&&!!x.volume_id&&x.file_id===y.file_id&&x.volume_id===y.volume_id;
const exact=(v:Record<string,unknown>,fields:string[])=>Object.keys(v).length===fields.length&&fields.every(k=>Object.hasOwn(v,k));
const malformed=()=>new Error("无法核对本机核心返回结果。");
const message=(e:unknown)=>e instanceof RpcError?e.message:e instanceof Error?e.message:"本机操作未完成，请重试。";
type Target={letter:string;path:string;volume_id:string|null};
function targets(value:Json):Target[]{
 if(!obj(value)||value.suggested_depth!==3||value.provisional_save_enabled!==true||typeof value.supported!=="boolean"||!Array.isArray(value.volumes))throw malformed();
 if(!value.supported){
  if(value.state!=="unsupported"||value.volumes.length!==0)throw malformed();
  throw new Error("当前平台不支持 Windows 固定盘盘点。");
 }
 const seen=new Set<string>(),out:Target[]=[];
 for(const v of value.volumes){
  if(!obj(v)||typeof v.letter!=="string"||!/^[A-Z]$/.test(v.letter)||v.path!==v.letter+":\\"||seen.has(v.letter)
     ||typeof v.available!=="boolean"||typeof v.kind!=="string"||v.suggested_selected!==(v.available&&v.kind==="fixed"))throw malformed();
  seen.add(v.letter);
  if(v.suggested_selected){
   out.push({letter:v.letter,path:v.path,volume_id:typeof v.volume_id==="string"&&/^win-[0-9a-f]{8}$/.test(v.volume_id)?v.volume_id:null});
  }
 }
 return out;
}
type Row={path:string; state:string; saved:boolean; added:number; revisited:number; gaps:number|null};
function confirmed(value:Json,target:Target):Row{
 if(!obj(value)||!exact(value,["saved","gaps"])||!count(value.gaps)||!obj(value.saved))throw malformed();
 const s=value.saved;
 if(!exact(s,["report_digest","root_identity","root_path","scope_complete","candidates_observed","inserted","revisited","category","global_revision","formal_assets_registered"])
   ||!digest(s.report_digest)||!obj(s.root_identity)||s.root_identity.volume_id!==target.volume_id||!identity(s.root_identity,s.root_identity)
   ||s.root_path!==target.path||s.scope_complete!==(value.gaps===0)||s.category!=="unclassified"||s.formal_assets_registered!==0
   ||!count(s.global_revision)||s.global_revision===0||!count(s.inserted)||!count(s.revisited)||!count(s.candidates_observed)
   ||s.inserted+s.revisited!==s.candidates_observed)throw malformed();
 return {path:target.path,state:value.gaps===0?"本次范围已读取":"有 "+value.gaps+" 项读取缺口",saved:true,added:s.inserted,revisited:s.revisited,gaps:value.gaps};
}
export function SimpleHome({ready,canStart,status,checking,prepare,recheck,onBusy,onComplete,openLibrary}:{
 ready:boolean;canStart:boolean;status:string;checking:boolean;prepare:()=>Promise<void>;recheck:()=>void;onBusy:(v:boolean)=>void;onComplete:(summary:string)=>void;openLibrary:()=>void
}){
 const running=useRef(false);
 const [busy,setBusy]=useState(false),[progress,setProgress]=useState(""),[results,setResults]=useState<Row[]>([]);
 async function start(){
  if(!canStart||running.current)return;
  running.current=true;setBusy(true);onBusy(true);setResults([]);setProgress("正在准备本地项目库…");
  try{
   await prepare();
   setProgress("正在读取可用固定盘…");
   const list=targets(await rpc("scope.simple_begin",{}));
   if(!list.length){setProgress("没有可扫描的可用固定盘。");return;}
   const done:Row[]=[];
   let inserted=0,revisited=0;
   for(const target of list){
    setProgress(`正在盘点 ${target.path}（已完成 ${done.length}/${list.length}，发现 ${inserted+revisited} 组）…`);
    let row:Row;
    try{
     if(!target.volume_id)throw new Error("卷身份无法核对。");
     row=confirmed(await rpc("scope.simple_import",{letter:target.letter,volume_id:target.volume_id}),target);
     inserted+=row.added;revisited+=row.revisited;
    }catch{
     // Failure/invalid receipt is never counted as persisted.
     row={path:target.path,state:"未收到保存成功确认，请稍后重试。",saved:false,added:0,revisited:0,gaps:null};
    }
    done.push(row);setResults([...done]);
   }
   const saved=done.filter(r=>r.saved).length,partial=done.filter(r=>r.saved&&r.gaps!==0).length;
   const summary=`盘点结束：保存 ${saved}/${list.length} 盘，新增 ${inserted} 组未分类候选，更新 ${revisited} 组；有读取缺口 ${partial} 盘，未确认保存 ${list.length-saved} 盘。`;
   setProgress(summary);
   if(saved)onComplete(summary);
  }catch(e){setProgress(message(e));}
  finally{running.current=false;setBusy(false);onBusy(false);}
 }
 return <section className="card simple-home" aria-labelledby="simple-home-heading">
  <h2 id="simple-home-heading">盘点我的软件与项目</h2>
  <p>一键盘点所有可用固定盘，仅浅查前三层目录内的名称线索。发现的候选自动保存到项目库的「未分类」，不会执行、移动或删除文件。</p>
  {!ready&&<p role="status">{status}</p>}
  <div className="actions"><button type="button" className="primary simple-start" disabled={busy||!canStart} onClick={()=>void start()}>{busy?"正在盘点…":"开始盘点"}</button>
   {ready&&<button disabled={busy} onClick={openLibrary}>打开项目库</button>}
   {!canStart&&!busy&&<button disabled={checking} onClick={recheck}>重新核对</button>}</div>
  {progress&&<p role="status" aria-live="polite">{progress}</p>}
  {!!results.length&&<ul className="simple-results">{results.map(r=><li key={r.path}><strong>{r.path}</strong>　{r.state}{r.saved?` · 已保存，新增 ${r.added} 组，更新 ${r.revisited} 组`:""}</li>)}</ul>}
 </section>;
}
type DisplayRow={id:string;name:string;path:string;family:string;members:number};
function relative(v:unknown):v is string{return typeof v==="string"&&(v==="."||v.length>0&&!v.includes("\\")&&!v.includes(":")&&v.split("/").every(p=>p!==""&&p!=="."&&p!==".."));}
function displayRows(value:Json):DisplayRow[]{
 if(!obj(value)||!exact(value,["items","reports","global_revision"])||!Array.isArray(value.items)||!Array.isArray(value.reports)||!count(value.global_revision))throw malformed();
 const reports=new Map<string,Record<string,unknown>>();
 for(const r of value.reports){
  if(!obj(r)||!digest(r.report_digest)||reports.has(r.report_digest)||typeof r.root_path!=="string"||!r.root_path.length||!identity(r.root_identity,r.root_identity))throw malformed();
  reports.set(r.report_digest,r);
 }
 const ids=new Set<string>(),rows:DisplayRow[]=[];
 for(const i of value.items){
  if(!obj(i)||!digest(i.provisional_id)||ids.has(i.provisional_id)||!digest(i.last_report_digest)||i.category!=="unclassified"||!relative(i.relative_group_path)
     ||(i.source_family!=="project_names"&&i.source_family!=="software_names")||!obj(i.group_evidence)||!obj(i.group_evidence.group)
     ||i.group_evidence.group.relative_root!==i.relative_group_path||!Array.isArray(i.group_evidence.observed_members)||!i.group_evidence.observed_members.length)throw malformed();
  const r=reports.get(i.last_report_digest);
  if(!r||!identity(r.root_identity,i.root_identity))throw malformed();
  ids.add(i.provisional_id);
  const root=r.root_path as string,rel=i.relative_group_path;
  const path=rel==="."?root:root.replace(/[\\/]$/,"")+"/"+rel;
  rows.push({id:i.provisional_id,name:rel==="."?root:rel.split("/").at(-1)!,path,family:i.source_family==="project_names"?"项目名称线索":"运行软件名称线索",members:i.group_evidence.observed_members.length});
 }
 return rows;
}
export function UnclassifiedLibrary({ready,visible}:{ready:boolean;visible:boolean}){
 const [rows,setRows]=useState<DisplayRow[]>([]),[status,setStatus]=useState(""),[loading,setLoading]=useState(false),[refresh,setRefresh]=useState(0);
 useEffect(()=>{
  if(!ready||!visible)return;
  let active=true;setRows([]);setLoading(true);setStatus("正在读取本地项目库…");
  void rpc("scope.simple_list",{}).then(value=>{
    const items=displayRows(value);if(active){setRows(items);setStatus(items.length?`已保存 ${items.length} 组未分类候选`:"暂无未分类候选。回首页开始盘点。");}
  }).catch(e=>{if(active)setStatus(message(e));}).finally(()=>{if(active)setLoading(false);});
  return()=>{active=false;};
 },[ready,visible,refresh]);
 return <section className="card simple-library" aria-label="未分类项目库"><header><div><h2>未分类</h2><p>已保存的目录名称线索，尚未确认独立身份或归属。不会把候选当成已确认资产。</p></div><button type="button" disabled={!ready||loading} onClick={()=>setRefresh(x=>x+1)}>刷新未分类</button></header>
  <p role="status">{ready?status:"先在首页开始盘点，创建本地项目库。"}</p>
  {!!rows.length&&<div className="simple-table-wrap"><table><thead><tr><th scope="col">名称</th><th scope="col">类别</th><th scope="col">位置</th><th scope="col">识别线索</th></tr></thead>
  <tbody>{rows.map(r=><tr key={r.id}><td>{r.name}</td><td>未分类</td><td title={r.path}>{r.path}</td><td>{r.family} · {r.members} 条</td></tr>)}</tbody></table></div>}
 </section>;
}
