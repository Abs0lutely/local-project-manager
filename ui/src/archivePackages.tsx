import React,{useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const arr=(v:Json|undefined):JsonObject[]=>Array.isArray(v)?v.map(obj):[];
const txt=(v:Json|undefined)=>typeof v==="string"?v:"";
export const archiveHealth=(v:Json|undefined)=>v==="complete"?"结构完整":v==="partial_missing"?"疑似缺卷或分卷不可核实（保护）":"归档状态未知（保护）";
export const archiveBasis=(r:JsonObject)=>r.payload_verified===true?"ZIP成员 CRC、长度及内容已核实":r.integrity_basis==="7z_header_crc_structure_only"?"7z头部CRC与结构已核实；未验证全部解压内容":r.integrity_basis==="rar_multipart_unverified"?"分卷标记存在，无法确认完整性；不推断缺失哪个分卷":r.integrity_basis==="full_byte_budget_exceeded"?"超过内容核实预算；仅保留普通文件身份":"格式或内容尚未完整核实";
export function ArchivePackages({root,session,reload,disabled,onChanged}:{root:string;session:string;reload:number;disabled:boolean;onChanged:()=>void}){
 const [data,setData]=useState<JsonObject|null>(null),[plan,setPlan]=useState<JsonObject|null>(null),[receipt,setReceipt]=useState<JsonObject|null>(null),[msg,setMsg]=useState(""),[error,setError]=useState(""),[busy,setBusy]=useState(false),[refresh,setRefresh]=useState(0);
 useEffect(()=>{let active=true;setData(null);setPlan(null);setError("");void rpc("archive.status",{root_id:root,session_id:session,include_local_labels:true}).then(v=>{if(active)setData(obj(v))}).catch(e=>{if(active)setError(String(e))});return()=>{active=false}},[root,session,reload,refresh]);
 async function preview(){if(busy||disabled||data?.can_register!==true)return;setBusy(true);setError("");setMsg("");setPlan(null);try{const q={root_id:root,session_id:session,expected_revision:Number(data.revision)};const r=obj(await rpc("archive.preview",q));setPlan({...r,...q})}catch(e){setError("尚未登记："+String(e)+"。请先登记已解压项目或重扫较小完整范围。")}finally{setBusy(false)}}
 async function confirm(){if(!plan||busy||disabled)return;setBusy(true);setError("");try{const r=obj(await rpc("archive.apply",{root_id:root,session_id:session,expected_revision:Number(plan.expected_revision),digest:txt(plan.digest),confirm:true}));setReceipt(r);setPlan(null);setMsg("已保护登记 "+Number(r.new_resources)+" 个原始归档、"+Number(r.new_relations)+" 条已核实部署关联；未新增软件主项。");setRefresh(n=>n+1);onChanged()}catch(e){setError(String(e));setPlan(null)}finally{setBusy(false)}}
 async function undo(){if(!receipt||busy||disabled||!window.confirm("仅撤销本次归档台账及关联；保留原始归档和解压项目文件。"))return;setBusy(true);setError("");try{await rpc("review.undo_batch",{batch_id:txt(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt(null);setMsg("已撤销归档台账登记，原文件保留。");setRefresh(n=>n+1);onChanged()}catch(e){setError(undoError(e))}finally{setBusy(false)}}
 if(data&&arr(data.items).length===0&&arr(data.historical).length===0&&!error)return null;
 return <section aria-label="原始归档与已解压部署"><h3>原始归档与已解压部署</h3><p>把原始压缩包保留成共享资源，不当成可运行软件，也不会自动清理。发现匹配的已解压项目时先确认项目登记，再确认归档关联；不同内容或不确定分卷保持独立和保护。</p>
 {error&&<p role="alert">{error}</p>}{msg&&<p role="status">{msg}</p>}
 {!data?<p>正在读取归档观察…</p>:<>
 {Number(data.withheld||0)>0&&<p>有 {Number(data.withheld)} 条归档未充分核实，保留未知；不能登记不完整范围。</p>}
 <ul>{arr(data.items).map((g,i)=><li key={txt(g.resource_id)||i}><details><summary>{txt(g.name)||"匿名归档"} · {archiveHealth(g.health_status)}</summary><p>{archiveBasis(g)}。{g.logical_bytes_count_once!=null?Number(g.logical_bytes_count_once).toLocaleString()+" 字节（逻辑长度；可释放空间未知）":""}</p>{Array.isArray(g.aliases)&&<ul>{g.aliases.map((path,j)=><li key={j}>{txt(path)}</li>)}</ul>}<p>部署关联：{g.link_state==="exact_match"?txt(g.link_target)+"（本轮逐成员字节匹配）":g.link_state==="unknown"?"原关系未充分核实":"未证明归属，不猜测。"}</p></details><p>{g.status==="registered"?"已登记保护":g.status==="unregistered"?"待确认保护":g.status==="requires_confirmation_or_project"?"先核对人工分类锁或登记已解压项目":g.status==="conflict"?"归档与旧记录冲突，原台账保留":"本轮未知，保留旧记录"}</p></li>)}</ul>
 <button disabled={busy||disabled||data.can_register!==true} onClick={()=>void preview()}>预览保留归档登记</button>
 {plan&&<section aria-label="归档登记确认"><p>保护登记 {Number(plan.new_resources)} 个物理归档、{Number(plan.new_relations)} 条部署关联；不新增主项、不会解压、运行、移动或删除文件。</p><ul>{arr(plan.entries).map((v,i)=><li key={i}>{Array.isArray(v.aliases)?v.aliases.map(txt).join("；"):"归档"} · {archiveHealth(v.health_status)}{txt(v.link_target)?" · 关联 "+txt(v.link_target):""}</li>)}</ul><button disabled={busy||disabled} onClick={()=>void confirm()}>确认登记归档</button><button disabled={busy} onClick={()=>setPlan(null)}>取消</button></section>}
 {receipt&&<button disabled={busy||disabled||Number(data.revision)!==Number(receipt.global_revision)} onClick={()=>void undo()}>撤销归档登记</button>}
 {arr(data.historical).length>0&&<><h4>当前未核实的历史归档</h4><ul>{arr(data.historical).map(g=><li key={txt(g.resource_id)}>{txt(g.name)||"匿名归档"} · 上次{archiveHealth(g.last_health)} · 原保护保留</li>)}</ul></>}
 </>}</section>
}
