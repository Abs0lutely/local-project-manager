import React,{useEffect,useRef,useState} from "react";
import {rpc,Json,JsonObject} from "./rpc";
import {gbLabel} from "./sizeViews";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const list=(v:Json|undefined):JsonObject[]=>Array.isArray(v)?v.map(obj):[];
const s=(v:Json|undefined)=>typeof v==="string"?v:"";
const risks:Record<string,string>={historical_output_protection_key:"历史个人成果保护键：不可清理",historical_protected_resource_key:"历史训练或受保护资源键：不可清理",registered_resource_key:"已登记资源键，使用关系需核验",registered_external_attachment_path:"登记的外部知识库附件路径",registered_entrypoint_key:"登记入口物理键",registered_git_worktree_contents_not_verified_safe:"开发工作副本未核验个人内容安全",cache_label_not_rebuildability_evidence:"有缓存标签，但无法证明可重建",user_data_and_rebuildability_not_fully_verified:"未知是否含个人成果或能否重建",other_hardlinks_remain:"存在未选或无法区分的硬链接",selected_alias_count_inconsistent:"所选路径别名计数不一致"};
export function CleanupAdvice({taskId,expected,inventoryDigest,paths,sourceVolume}:{taskId:string;expected:number;inventoryDigest:string;paths:string[];sourceVolume:string}){
 const [open,setOpen]=useState(false),[volumes,setVolumes]=useState<JsonObject[]>([]),[target,setTarget]=useState(sourceVolume),[dest,setDest]=useState(sourceVolume),[mode,setMode]=useState<"recycle_bin"|"quarantine">("recycle_bin");
 const [result,setResult]=useState<JsonObject>({}),[error,setError]=useState(""),[busy,setBusy]=useState(false);
 const sequence=useRef(0);const pathKey=JSON.stringify(paths);
 useEffect(()=>{sequence.current++;setResult({});setError("")},[pathKey,target,dest,mode,taskId]);
 useEffect(()=>{if(!open)return;let alive=true;void rpc("space.cleanup_volumes",{}).then(r=>{if(alive){const v=obj(r);setVolumes(list(v.items));if(v.revision!==expected)setError("台账已变化，请重新打开空间统计。")}}).catch(e=>{if(alive)setError(String(e))});return()=>{alive=false}},[open,expected]);
 async function check(){
  if(busy||!paths.length||!target)return;
  const seq=++sequence.current;setBusy(true);setResult({});setError("");
  try{const v=obj(await rpc("space.cleanup_advice",{target_volume_id:target,mode,...(mode==="quarantine"?{quarantine_volume_id:dest}:{}),targets:[{task_id:taskId,inventory_digest:inventoryDigest,paths}],expected_revision:expected}));if(sequence.current===seq)setResult(v)}
  catch(e){if(sequence.current===seq)setError(String(e))}
  finally{setBusy(false)}
 }
 return <details onToggle={e=>setOpen(e.currentTarget.open)}><summary>所选文件的清理影响（只读，不执行）</summary>{open&&<section aria-label="只读清理建议">
 <p>仅回答假设操作对哪个登记卷有影响，不是正式清理方案。没有可执行令牌，不会移动、删除或备份文件。完整重新核验最多20秒。</p>
 <label>目标卷<select aria-label="目标卷" value={target} onChange={e=>setTarget(e.target.value)} disabled={busy}>{volumes.map(v=><option key={s(v.volume_id)} value={s(v.volume_id)}>{s(v.registered_example_path)} · {s(v.volume_id)}</option>)}</select></label>
 <label>假设处理方式<select aria-label="假设处理方式" value={mode} onChange={e=>setMode(e.target.value as "recycle_bin"|"quarantine")} disabled={busy}><option value="recycle_bin">原盘回收站</option><option value="quarantine">假设隔离（不创建目录）</option></select></label>
 {mode==="quarantine"&&<label>假设隔离目标卷<select aria-label="假设隔离目标卷" value={dest} onChange={e=>setDest(e.target.value)} disabled={busy}>{volumes.map(v=><option key={s(v.volume_id)} value={s(v.volume_id)}>{s(v.registered_example_path)} · {s(v.volume_id)}</option>)}</select></label>}
 <button type="button" disabled={busy||!paths.length||!target||!volumes.length} onClick={()=>void check()}>核对所选文件的净收益（{paths.length}）</button>
 {busy&&<p role="status">正在只读重新核对物理范围…</p>}{error&&<p role="alert">{error}</p>}
 {result.read_only_advice===true&&<article aria-label="净收益与保护原因">
 <h5>目标卷净收益：{typeof result.target_projected_net_bytes==="number"?gbLabel(result.target_projected_net_bytes)+"（仅结构条件）":"未知"}</h5>
 <p>当前可执行项目：0。没有清理授权；不能将0 B理解成文件可以处理。原盘回收站或同盘隔离在清空/跨盘前不会释放净空间；跨盘涉及目标卷时，容量、独占分配、目标目录与个人成果备份均未证明。</p>
 <p>目标卷关联逻辑大小（不是净收益）：{gbLabel(result.target_selected_linked_logical_bytes)}。其他卷关联大小（不计入目标）：{gbLabel(result.other_selected_linked_logical_bytes)}。</p>
 {list(result.volumes).map(v=><p key={s(v.volume_id)}>{s(v.volume_id)}{v.target_volume===true?"（目标）":"（其他卷）"}：逻辑 {gbLabel(v.linked_logical_bytes)}，观察到分配 {gbLabel(v.observed_allocated_bytes)}。</p>)}
 {list(result.items).map(v=><article key={s(v.volume_id)+":"+s(v.file_index)}><ul>{list(v.selected_paths).map(a=><li key={s(a.deployment_id)+":"+s(a.relative_path)} className="pl-path">{s(a.relative_path)}</li>)}</ul><strong>阻止执行</strong><ul>{Array.isArray(v.risk_reasons)&&v.risk_reasons.map(r=><li key={s(r)}>{risks[s(r)]||"仍需核验"}</li>)}</ul></article>)}
 </article>}
 </section>}</details>
}
