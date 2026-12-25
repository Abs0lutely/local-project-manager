import React,{useEffect,useRef,useState} from "react";
import {invoke} from "@tauri-apps/api/core";
import {rpc,Json,JsonObject} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const rows=(v:Json|undefined):JsonObject[]=>Array.isArray(v)?v.map(obj):[];
const s=(v:Json|undefined)=>typeof v==="string"?v:"";
const n=(v:Json|undefined)=>typeof v==="number"?v:0;
const active=(v:JsonObject)=>["queued","running","canceling"].includes(s(v.status));
function BackupResult({v}:{v:JsonObject}){
 const r=obj(v.result);
 return <article aria-label="成果备份任务结果"><p className="pl-path">目标：{s(v.destination)}</p>
 {v.actual_file_backup_verified===true?<><strong>本次已实际写入并读回核验成功</strong><p>已校验源与新文件的BLAKE3和全部字节一致。原文件保留。这是本次单文件核验证据，不是整个项目备份、异物理盘容灾或清理授权。</p><small className="pl-path">BLAKE3：{s(obj(obj(r.proof).target).blake3)}</small></>:active(v)?<p role="status">{s(v.status)==="canceling"?"已请求取消，正在等待安全终态…":"备份任务处理中"} · 已写 {n(v.bytes_progress)} / {n(v.total_bytes)} B；尚未校验完成</p>:<><strong>未确认备份成功</strong><p>{r.target_created===false?"没有创建目标文件。":"可能保留了未核验的新目标文件；不会覆盖、自动删除或重试。"} 原文件保留，不能据此清理。</p><small>状态：{s(v.status)} / {s(v.reason)} {s(r.phase)}</small></>}
 </article>
}
export function UserBackup({taskId,expected,inventoryDigest,paths,eligible}:{taskId:string;expected:number;inventoryDigest:string;paths:string[];eligible:boolean}){
 const [target,setTarget]=useState(""),[name,setName]=useState(""),[preview,setPreview]=useState<JsonObject>({}),[job,setJob]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[message,setMessage]=useState("");
 const mounted=useRef(true),jobRef=useRef<JsonObject>({}),seq=useRef(0),tokenRef=useRef("");
 const path=paths.length===1&&!/[\\/:]/.test(paths[0])?paths[0]:"";
 const usable=eligible&&!!path;
 useEffect(()=>{mounted.current=true;return()=>{mounted.current=false;seq.current++;if(tokenRef.current)void rpc("space.user_backup_discard",{confirm_token:tokenRef.current}).catch(()=>undefined);if(active(jobRef.current))void rpc("tasks.cancel",{task_id:s(jobRef.current.task_id)}).catch(()=>undefined)}},[]);
 const remember=(v:JsonObject)=>{jobRef.current=v;if(mounted.current)setJob(v)};
 function clear(){seq.current++;setPreview({});const tok=tokenRef.current;tokenRef.current="";if(tok)void rpc("space.user_backup_discard",{confirm_token:tok}).catch(()=>undefined)}
 useEffect(()=>{clear();setName(path?path+".backup":"");},[path,taskId,expected,inventoryDigest]);
 useEffect(()=>{if(!active(job)||!s(job.task_id))return;const id=s(job.task_id);const timer=window.setInterval(()=>{void rpc("tasks.get",{task_id:id}).then(x=>{const v=obj(x);if(mounted.current&&s(jobRef.current.task_id)===id&&active(jobRef.current))remember(v)}).catch(()=>undefined)},200);return()=>clearInterval(timer)},[job.task_id,job.status]);
 async function choose(){if(busy||active(job))return;clear();setMessage("");try{const v=obj(await invoke<Json>("choose_backup_parent"));if(!mounted.current)return;if(v.canceled!==true)setTarget(s(v.path))}catch(e){setMessage(String(e))}}
 async function inspect(){if(!usable||!target||!name||busy||active(job))return;if(!window.confirm("仅明确读取所选已保护文件（本版最多8MiB）计算BLAKE3/SHA256，核对目标不存在及容量。不复制、不写入目标文件。继续？"))return;
  clear();setBusy(true);setMessage("");const ticket=seq.current;
  try{const v=obj(await rpc("space.user_backup_preview",{task_id:taskId,expected_revision:expected,inventory_digest:inventoryDigest,path,target_parent:target,target_name:name,confirm_read:true}));const tok=s(v.confirm_token);if(!mounted.current||ticket!==seq.current){if(tok)void rpc("space.user_backup_discard",{confirm_token:tok}).catch(()=>undefined);return}tokenRef.current=tok;setPreview(v)}
  catch(e){if(mounted.current)setMessage("无法确认备份前提："+String(e))}finally{if(mounted.current)setBusy(false)}
 }
 async function apply(){const tok=tokenRef.current;if(!tok||busy||active(job))return;tokenRef.current="";setBusy(true);setMessage("");setPreview({});
  try{const ready=obj(await rpc("space.user_backup_apply",{confirm_token:tok}));if(!mounted.current){void rpc("tasks.cancel",{task_id:s(ready.task_id)}).catch(()=>undefined);return}remember(ready);
   const done=obj(await rpc("space.user_backup_run",{task_id:s(ready.task_id)}));remember(done)
  }catch(e){if(mounted.current)setMessage("备份未确认完成："+String(e))}finally{if(mounted.current)setBusy(false)}
 }
 async function cancel(){if(!active(job)||!s(job.task_id))return;try{remember(obj(await rpc("tasks.cancel",{task_id:s(job.task_id)})))}catch(e){setMessage(String(e))}}
 const plan=obj(preview.preview);const locked=busy||active(job);
 return <section aria-label="个人成果真实文件备份" style={{marginTop:12,borderTop:"1px solid #b4c9c5",paddingTop:8}}>
 <h5>真实文件备份（有限：一个已明确保护的普通顶层文件，最多8MiB）</h5><p>这与台账还原点不同。仅创建一个不存在的新文件，实际写入并逐字节读回校验；原件、旧备份绝不覆盖或删除。只复制文件内容，不复制权限、时间戳；目标目录权限决定可读范围，请选择私有位置。命名数据流、离线/加密文件或未知附加属性不支持。</p>
 {!usable&&<p>先从当前完整统计中选择一个已明确保护的文件。仅历史其他范围保护键不足，需当前本部署具体记录。</p>}
 <button disabled={!usable||locked} onClick={()=>void choose()}>选择已有独立备份目录</button>
 {target&&<p className="pl-path">备份目录：{target}</p>}
 <label>新备份文件名<input aria-label="新备份文件名" disabled={!usable||locked} value={name} onChange={e=>{clear();setName(e.target.value)}}/></label>
 <button type="button" disabled={!usable||!target||!name||locked} onClick={()=>void inspect()}>核对本次文件备份前提</button>
 {s(preview.confirm_token)&&<article aria-label="文件备份确认预览"><p className="pl-path">{s(obj(plan.request).path)} → {s(plan.destination)}</p><p>实际需写 {n(obj(obj(plan.source).proof).size_bytes)} B；此刻目标目录可用 {n(plan.available_at_preview)} B。容量仍须再次确认。</p><p>{plan.same_volume===true?"同卷：源和备份可能同时因磁盘故障丢失。":"不同卷不代表不同物理盘。"} 尚未验证独立物理盘、真正恢复或清理许可。源当前有 {n(obj(plan.protection).links)} 个物理硬链接，仍保留源及全部链接，本次新副本为独立物理文件。</p><small className="pl-path">BLAKE3：{s(obj(obj(plan.source).proof).blake3)}</small><br/>
 <button type="button" onClick={clear}>取消本次备份预览</button> <button type="button" disabled={locked} onClick={()=>void apply()}>确认创建新备份文件</button></article>}
 {s(job.task_id)&&<><BackupResult v={job}/>{active(job)&&<button type="button" onClick={()=>void cancel()}>取消备份任务</button>}</>}
 {busy&&<p role="status">正在核对或执行已明确选择的文件备份。</p>}{message&&<p role="alert">{message}</p>}
 </section>
}
export function UserBackupHistory(){
 const [items,setItems]=useState<JsonObject[]>([]),[selected,setSelected]=useState<JsonObject>({}),[message,setMessage]=useState("");
 async function load(){try{const v=obj(await rpc("space.user_backup_active",{}));setItems(rows(v.items));setMessage("最近20项，均是历史记录。不会自动重做。")}catch(e){setMessage(String(e))}}
 async function inspect(id:string){try{setSelected(obj(await rpc("tasks.get",{task_id:id})))}catch(e){setMessage(String(e))}}
 async function recover(){if(!window.confirm("仅在确认原监管租约已释放时标记旧备份结果未知，不停止任何进程、不重试、不删除文件。继续？"))return;try{setSelected(obj(await rpc("space.user_backup_recover",{task_id:s(selected.task_id),confirm:true})));await load()}catch(e){setMessage(String(e))}}
 return <div><button type="button" onClick={()=>void load()}>查看真实文件备份任务历史</button>{message&&<p role="status">{message}</p>}{items.map(i=><button type="button" key={s(i.task_id)} onClick={()=>void inspect(s(i.task_id))}>{s(i.status)} · {s(i.task_id).slice(0,8)}</button>)}{s(selected.task_id)&&<><BackupResult v={selected}/>{active(selected)&&<><button onClick={()=>void rpc("tasks.cancel",{task_id:s(selected.task_id)}).then(v=>setSelected(obj(v))).catch(e=>setMessage(String(e)))}>请求取消旧任务</button>{s(selected.status)!=="queued"&&<button onClick={()=>void recover()}>核对失联任务（只标未知）</button>}</>}</>}</div>
}

function ProjectFileTrial({item,revision,onFinished}:{item:JsonObject;revision:number;onFinished:()=>void}){
 const [parent,setParent]=useState(""),[name,setName]=useState("trial-copy.data"),[plan,setPlan]=useState<JsonObject>({}),[job,setJob]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[message,setMessage]=useState("");
 const mounted=useRef(true),seq=useRef(0),tok=useRef(""),jr=useRef<JsonObject>({});
 const activeJob=active(job);const locked=busy||activeJob;
 function remember(v:JsonObject){jr.current=v;if(mounted.current)setJob(v)}
 function clear(){seq.current++;setPlan({});const t=tok.current;tok.current="";if(t)void rpc("backup.project_trial_discard",{confirm_token:t}).catch(()=>undefined)}
 useEffect(()=>{mounted.current=true;return()=>{mounted.current=false;seq.current++;const t=tok.current;tok.current="";if(t)void rpc("backup.project_trial_discard",{confirm_token:t}).catch(()=>undefined);if(active(jr.current))void rpc("tasks.cancel",{task_id:s(jr.current.task_id)}).catch(()=>undefined)}},[]);
 useEffect(()=>{clear()},[item.backup_id,item.receipt_digest,revision]);
 useEffect(()=>{if(!activeJob||!s(job.task_id))return;const id=s(job.task_id);const t=window.setInterval(()=>{void rpc("tasks.get",{task_id:id}).then(v=>{if(mounted.current&&s(jr.current.task_id)===id&&active(jr.current))remember(obj(v))}).catch(()=>undefined)},200);return()=>clearInterval(t)},[activeJob,job.task_id]);
 async function choose(){if(locked)return;clear();setMessage("");try{const v=obj(await invoke<Json>("choose_backup_parent"));if(mounted.current&&v.canceled!==true)setParent(s(v.path))}catch(e){setMessage(String(e))}}
 async function preview(){if(!parent||!name||locked||!revision)return;
  if(!window.confirm("将只读取正式备份副本，重新核验身份与BLAKE3/SHA256；原文件不读取。当前仅预览，不写目标。继续？"))return;
  clear();setBusy(true);setMessage("");const ticket=seq.current;
  try{const v=obj(await rpc("backup.project_trial_preview",{backup_id:s(item.backup_id),receipt_digest:s(item.receipt_digest),target_parent:parent,target_name:name,expected_revision:revision,confirm_read:true}));const t=s(v.confirm_token);if(!mounted.current||ticket!==seq.current){if(t)void rpc("backup.project_trial_discard",{confirm_token:t}).catch(()=>undefined);return}tok.current=t;setPlan(v)}catch(e){setMessage("试恢复前提未确认："+String(e))}finally{if(mounted.current)setBusy(false)}
 }
 async function apply(){const t=tok.current;if(!t||locked)return;tok.current="";setPlan({});setBusy(true);setMessage("");
  try{const pending=obj(await rpc("backup.project_trial_apply",{confirm_token:t}));if(!mounted.current){void rpc("tasks.cancel",{task_id:s(pending.task_id)}).catch(()=>undefined);return}remember(pending);const done=obj(await rpc("backup.project_trial_run",{task_id:s(pending.task_id)}));remember(done)}
  catch(e){if(mounted.current)setMessage("试恢复未确认成功："+String(e))}finally{if(mounted.current)setBusy(false)}
 }
 const p=obj(plan.preview);
 return <section aria-label="个人成果文件隔离试恢复" style={{marginTop:12,borderTop:"1px solid #b4c9c5",paddingTop:8}}>
  <h3>单文件隔离试恢复</h3><p>选择已存在、独立且空的目录，创建一个新文件，再独立读回完整校验。不会写回原项目，也不会改动备份副本。仅内容，不恢复权限、时间戳或其他数据流；不证明不同物理磁盘或完整项目恢复。</p>
  <button disabled={locked} onClick={()=>void choose()}>选择独立空试恢复目录</button>{parent&&<p className="pl-path">试恢复目录：{parent}</p>}
  <label>试恢复新文件名<input aria-label="试恢复新文件名" disabled={locked} value={name} onChange={e=>{clear();setName(e.target.value)}}/></label>
  <button disabled={locked||!parent||!name} onClick={()=>void preview()}>预览单文件试恢复</button>
  {s(plan.confirm_token)&&<aside aria-label="文件隔离试恢复确认"><p className="pl-path">备份副本 → {s(p.destination)}</p><p>同卷或异卷均未验证不同物理磁盘。确认只创建新试件，不恢复原文件、不覆盖任何旧文件。</p><button onClick={clear}>取消试恢复预览</button> <button disabled={locked} onClick={()=>void apply()}>确认创建隔离试恢复副本</button></aside>}
  {s(job.task_id)&&<article aria-label="文件试恢复结果"><p className="pl-path">{s(job.destination)}</p>
  {job.actual_trial_completed===true?<><strong>本次隔离试恢复成功，历史已签</strong><p>实际新试件与备份BLAKE3一致；原文件未被恢复或覆盖。之后仍可能变化，当前不自动复查。</p><button onClick={onFinished}>返回并刷新正式历史</button></>:activeJob?<><p role="status">正在处理：{n(job.bytes_progress)} / {n(job.total_bytes)} B（未核验完成）</p><button onClick={()=>void rpc("tasks.cancel",{task_id:s(job.task_id)}).then(v=>remember(obj(v))).catch(e=>setMessage(String(e)))}>取消本次试恢复</button></>:<p>未确认成功；可能存在未核试件，不删除、不覆盖。原文件及备份保持，若需再试请选择新的独立空目录。</p>}</article>}
 {message&&<p role="alert">{message}</p>}
 </section>
}
function TrialJobHistory(){
 const [items,setItems]=useState<JsonObject[]>([]),[selected,setSelected]=useState<JsonObject>({}),[message,setMessage]=useState("");
 async function load(){try{setItems(rows(obj(await rpc("backup.project_trial_list",{})).items))}catch(e){setMessage(String(e))}}
 async function get(id:string){try{setSelected(obj(await rpc("tasks.get",{task_id:id})))}catch(e){setMessage(String(e))}}
 async function recover(){if(!window.confirm("仅在自有任务的监管租约释放后记录结果未知，不确认试恢复，不终止进程、不删除、不自动重试。继续？"))return;try{setSelected(obj(await rpc("backup.project_trial_recover",{task_id:s(selected.task_id),confirm:true})));await load()}catch(e){setMessage(String(e))}}
 return <details><summary>隔离试恢复任务历史（仅最近20项）</summary><button onClick={()=>void load()}>查看文件试恢复任务</button>{items.map(i=><button key={s(i.task_id)} onClick={()=>void get(s(i.task_id))}>{s(i.status)} · {s(i.task_id).slice(0,8)}</button>)}
 {s(selected.task_id)&&<><p>{s(selected.status)} · {s(selected.reason)} · {selected.actual_trial_completed===true?"历史成功":"未确认成功"}</p><p className="pl-path">{s(selected.destination)}</p>{active(selected)&&<><button onClick={()=>void rpc("tasks.cancel",{task_id:s(selected.task_id)}).then(v=>setSelected(obj(v))).catch(e=>setMessage(String(e)))}>请求取消试恢复</button>{selected.status!=="queued"&&<button onClick={()=>void recover()}>核对失联试恢复（仅标未知）</button>}</>}</>}{message&&<p role="alert">{message}</p>}</details>
}
// Completed file-copy receipts are separate from catalog snapshots. This
// page never performs filesystem I/O on load; checking is explicit per row.
export function ProjectFileBackupHistory({ready}:{ready:boolean}){
 const [items,setItems]=useState<JsonObject[]>([]),[offset,setOffset]=useState(0),[more,setMore]=useState(false),[loaded,setLoaded]=useState(false),[revision,setRevision]=useState(0),[trialId,setTrialId]=useState(""),[busy,setBusy]=useState(false),[result,setResult]=useState<JsonObject>({}),[message,setMessage]=useState("");
 const seq=useRef(0);
 useEffect(()=>{if(!ready){seq.current++;setItems([]);setResult({});setTrialId("");setLoaded(false);setMessage("");setBusy(false)}return()=>{seq.current++}},[ready]);
 async function load(next=0){if(!ready||busy)return;const ticket=++seq.current;setResult({});setTrialId("");setBusy(true);setMessage("");
  try{const v=obj(await rpc("backup.project_files_list",{offset:next}));if(ticket!==seq.current)return;setItems(rows(v.items));setRevision(n(v.revision));setOffset(next);setMore(v.has_more===true&&typeof v.next_offset==="number");setLoaded(true);setMessage(v.has_more===true&&typeof v.next_offset!=="number"?"达到当前安全浏览上限。":"列表仅为历史写入记录，尚未读取备份文件。")}
  catch(e){if(ticket===seq.current)setMessage("无法读取正式历史："+String(e))}finally{if(ticket===seq.current)setBusy(false)}}
 async function verify(i:JsonObject){if(!ready||busy||!s(i.receipt_digest))return;setResult({});setMessage("");
  if(!window.confirm("只读取这一个已登记备份副本（最多8MiB），核对原记录身份与BLAKE3/SHA256，不读取原文件，不写入、不恢复、不清理。\n"+s(i.destination)))return;
  const ticket=++seq.current;setBusy(true);
  try{const v=obj(await rpc("backup.project_file_verify",{backup_id:s(i.backup_id),receipt_digest:s(i.receipt_digest),confirm_read:true}));if(ticket===seq.current)setResult(v)}
  catch(e){if(ticket===seq.current)setMessage("当前副本未核实："+String(e))}finally{if(ticket===seq.current)setBusy(false)}}
 const current=obj(result.current);
 return <section className="card trial" aria-label="正式成果文件备份历史"><h2>个人成果文件备份</h2><p>这不是台账快照。只有实际写入且读回校验成功的新副本才进入正式历史。早期任务记录和失败、取消的残留不会自动登记。历史写入成功不等于当前仍完整，更不等于试恢复。</p>
 <button type="button" disabled={!ready||busy||!!trialId} onClick={()=>void load()}>查看正式成果备份记录</button>{trialId&&<button onClick={()=>setTrialId("")}>关闭试恢复面板（若正在运行则请求取消）</button>}
 {loaded&&items.length===0&&<p>没有此页正式记录。</p>}
 {items.map(i=><article key={s(i.backup_id)} style={{borderTop:"1px solid #b4c9c5",padding:"10px 0"}}><strong>{s(i.created_at)} UTC</strong>{i.state==="written_verified_at_creation"?<><p className="pl-path">来源（历史）：{s(i.source)}</p><p className="pl-path">副本：{s(i.destination)}</p><p>{n(i.size_bytes)} B · 历史写入核验成功；当前未核验 · {i.trial_restore_ok===true?"历史隔离试恢复已通过":"尚未试恢复"} · 未加密</p><p>{i.same_volume===true?"同卷，存在共同磁盘故障风险。":"不同卷不等于不同物理磁盘。"}</p><button type="button" disabled={busy||!!trialId} onClick={()=>void verify(i)}>重新核验此文件副本</button>{i.trial_restore_ok===true?<p className="pl-path">历史试恢复：{s(obj(i.trial_history).trial_at_utc)} UTC · {s(obj(i.trial_history).destination)}（当前试件未核验）</p>:<button type="button" disabled={busy||!!trialId} onClick={()=>{setResult({});setTrialId(s(i.backup_id))}}>打开隔离试恢复</button>}</>:<p>历史证据无法确认，不允许读取或恢复任何路径。</p>}
 {trialId===s(i.backup_id)&&<ProjectFileTrial item={i} revision={revision} key={trialId} onFinished={()=>void load(offset)}/>}
 {s(result.backup_id)===s(i.backup_id)&&<aside role="status"><strong>{current.state==="matches"?"当前副本内容校验一致":current.state==="invalid"?"当前副本与历史身份或内容不符":"当前副本不可核验（可能离线、缺失或不可读）"}</strong><p>核查时间：{s(result.checked_at_utc)} UTC。不是试恢复，不授权清理；重新打开本页须再次核验。</p>{current.state==="matches"&&<p className="pl-path">BLAKE3：{s(obj(current.observed).blake3)}</p>}</aside>}</article>)}
 {loaded&&<div><button disabled={busy||!!trialId||offset===0} onClick={()=>void load(Math.max(0,offset-20))}>上一页</button> <span>第 {offset/20+1} 页</span> <button disabled={busy||!!trialId||!more} onClick={()=>void load(offset+20)}>下一页</button></div>}{message&&<p role="status">{message}</p>}<TrialJobHistory/>
 </section>
}
