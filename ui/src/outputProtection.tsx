import {UserBackup,UserBackupHistory} from "./userBackup";
import {RecoverySource} from "./recoverySource";
import {CleanupAdvice} from "./cleanupAdvice";
import React,{useState} from "react";
import {rpc,Json,JsonObject} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const list=(v:Json|undefined):JsonObject[]=>Array.isArray(v)?v.map(obj):[];
const s=(v:Json|undefined)=>typeof v==="string"?v:"";
const n=(v:Json|undefined)=>typeof v==="number"?v:0;
export function OutputProtection({taskId,expected,inventory,sourceVolume,onChanged}:{taskId:string;expected:number;inventory:JsonObject;sourceVolume:string;onChanged:()=>void}){
 const [selected,setSelected]=useState<string[]>([]),[draft,setDraft]=useState<JsonObject>({}),[result,setResult]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[error,setError]=useState(""),[finished,setFinished]=useState(false);
 function change(path:string,checked:boolean){setDraft({});setSelected(v=>checked&&v.length<10?[...v,path]:v.filter(x=>x!==path))}
 const request={task_id:taskId,paths:selected,inventory_digest:s(inventory.inventory_digest),expected_revision:expected};
 async function preview(){if(!selected.length||busy||finished)return;setError("");setBusy(true);setDraft({});try{setDraft(obj(await rpc("space.protection_preview",request)))}catch(e){setError(String(e))}finally{setBusy(false)}}
 async function apply(){if(!s(draft.digest)||busy||finished)return;setError("");setBusy(true);try{const v=obj(await rpc("space.protection_apply",{...request,digest:s(draft.digest),confirm:true}));setResult(v);setDraft({});setFinished(true);if(n(v.changed_path_rows)>0)onChanged()}catch(e){setError(String(e));setDraft({})}finally{setBusy(false)}}
 async function undo(){if(!s(result.batch_id)||busy||!window.confirm("仅撤回刚才的台账保护记录；文件不变。保护范围或台账变化时将安全拒绝。继续？"))return;setBusy(true);setError("");try{const v=obj(await rpc("space.protection_undo",{batch_id:s(result.batch_id),expected_revision:n(result.global_revision),confirm:true}));setResult(v);onChanged()}catch(e){setError("未撤回原保护："+String(e))}finally{setBusy(false)}}
 return <section aria-label="个人成果保护" style={{marginTop:12,paddingTop:10,borderTop:"1px solid #b4c9c5"}}>
 <h5>个人成果保护</h5><p>从这次完整核验的普通文件中选择自己制作、保存的重要成果。不会根据扩展名自动判断。未知文件也不允许清理。</p>
 {inventory.page_withheld===true?<p role="alert">本页路径超出安全显示预算，请缩小筛选或每页条数。</p>:!finished&&<><p>当前筛选 {n(inventory.total_matching_paths)} 个路径。本页选择最多 10 个；同一物理文件的已观察内部硬链接会一起保护。</p>
 <ul style={{listStyle:"none",padding:0,maxHeight:230,overflow:"auto"}}>{list(inventory.items).map(x=><li key={s(x.relative_path)}><label><input type="checkbox" checked={selected.includes(s(x.relative_path))} disabled={busy||(!selected.includes(s(x.relative_path))&&selected.length>=10)} onChange={e=>change(s(x.relative_path),e.target.checked)}/> <span className="pl-path">{s(x.relative_path)}</span></label><br/><small>{x.protection==="protected_by_recorded_physical_identity"?"历史物理键有保护记录，仍需核实，不可清理":"保护状态未知"} · {n(x.alias_count)} 个本范围路径 / {n(x.link_count)} 个实际硬链接</small></li>)}</ul>
 <button type="button" disabled={busy||!selected.length} onClick={()=>void preview()}>预览保护所选文件（{selected.length}）</button></>}
 {!finished&&<UserBackup taskId={taskId} expected={expected} inventoryDigest={s(inventory.inventory_digest)} paths={selected} eligible={selected.length===1&&list(inventory.items).some(x=>x.relative_path===selected[0]&&x.protection==="protected_by_recorded_physical_identity")}/>}
 {!finished&&<RecoverySource key={taskId+":"+expected+":"+s(inventory.inventory_digest)} taskId={taskId} expected={expected} inventoryDigest={s(inventory.inventory_digest)} paths={selected}/>}
 {!finished&&<CleanupAdvice taskId={taskId} expected={expected} inventoryDigest={s(inventory.inventory_digest)} paths={selected} sourceVolume={sourceVolume}/>}
 {draft.digest&&<article aria-label="保护确认预览"><p>将保护 {list(draft.physical_groups).length} 个物理文件，变更 {n(draft.changed_path_rows)} 条路径台账记录。</p>{list(draft.physical_groups).map(g=><div key={s(g.file_index)}><ul>{(Array.isArray(g.paths)?g.paths:[]).map(x=><li key={s(x)} className="pl-path">{s(x)}</li>)}</ul>{g.other_links_outside_scope===true&&<p>范围之外仍有硬链接。不会追踪外部路径；相同历史物理键的记录仍按保护处理，不能据此证明当前归属。</p>}</div>)}<p>不移动、不删除、不读取文件内容；确认时只备份台账，不备份文件本体。</p><button type="button" disabled={busy} onClick={()=>setDraft({})}>取消保护预览</button><button type="button" disabled={busy} onClick={()=>void apply()}>确认标记为个人成果</button></article>}
 {finished&&<p role="status">{result.undone_batch?"已撤回本批台账保护，未确认文件仍是未知":"已处理个人成果保护："+n(result.changed_path_rows)+" 条台账记录。重新打开空间统计可看到当前保护。"}{s(result.batch_id)&&<><br/><button type="button" disabled={busy} onClick={()=>void undo()}>撤回本批保护</button></>}</p>}
 {busy&&<p role="status">正在重新核对完整范围及物理文件身份…</p>}{error&&<p role="alert">{error}</p>}
 </section>
}

export function ProtectionHistory({deploymentId}:{deploymentId:string}){
 const [rows,setRows]=useState<JsonObject[]>([]),[shown,setShown]=useState(false),[message,setMessage]=useState(""),[busy,setBusy]=useState(false);
 async function load(){setBusy(true);try{const v=obj(await rpc("space.protection_history",{deployment_id:deploymentId}));setRows(list(v.items));setShown(true);setMessage(v.more===true?"只显示最近20批。":"以下是台账历史，未重新核验物理文件。")}catch(e){setMessage(String(e))}finally{setBusy(false)}}
 async function withdraw(v:JsonObject){if(!window.confirm("仅撤回这批台账保护记录；文件及其他保护不变。当前物理范围变化时将拒绝。继续？"))return;setBusy(true);try{await rpc("space.protection_undo",{batch_id:s(v.batch_id),expected_revision:n(v.after_revision),confirm:true});await load();setMessage("已撤回本批台账保护，未确认文件仍是未知。")}catch(e){setMessage("原保护未撤回："+String(e))}finally{setBusy(false)}}
 return <div><UserBackupHistory/><button type="button" disabled={busy||!deploymentId} onClick={()=>void load()}>查看个人成果保护历史</button>{message&&<p role="status">{message}</p>}{shown&&<ul>{rows.map(r=><li key={s(r.batch_id)}><p>{s(r.created_at)} · {n(r.changed_path_rows)} 条路径记录 · {r.undone===true?"已撤回":"历史保护决定"}</p>{(Array.isArray(r.example_paths)?r.example_paths:[]).map(x=><small key={s(x)} className="pl-path">{s(x)}<br/></small>)}<button type="button" disabled={busy||r.can_attempt_undo!==true} onClick={()=>void withdraw(r)}>尝试撤回此批保护</button>{r.undone!==true&&r.can_attempt_undo!==true&&<small> 台账已有新变化，不能用旧撤回覆盖。 </small>}</li>)}</ul>}</div>
}
