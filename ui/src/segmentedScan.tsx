import React,{useEffect,useRef,useState} from "react";
import {rpc,Json,JsonObject} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v!==null&&typeof v==="object"&&!Array.isArray(v)?v:{};
const rows=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const text=(v:Json|undefined)=>typeof v==="string"?v:"";
const num=(v:Json|undefined)=>typeof v==="number"?v:null;
const boundaryLabel:Record<string,string>={configured_depth:"到达设定的扫描深度",explicit_exclusion:"按你设置跳过",rule_or_protected_exclusion:"规则或受保护目录",link_not_followed:"链接或重解析点未跟随",cross_mount:"跨卷或挂载点未进入",permission_denied:"没有读取权限",other_skipped:"其他未进入区域"};
const detailLabel:Record<string,string>={
 identity_changed:"物理对象身份已变",write_time_changed:"写入时间已变",change_stamp_changed:"系统记录的修改标记已变",size_changed:"文件大小已变",attributes_changed:"文件属性已变",
 multiple_stamp_fields_changed:"多项文件信息已变（不代表已确认替换）",content_changed:"参与识别的内容已变",missing:"未找到原对象",permission_denied:"读取权限不足",
 link_or_reparse:"遇到链接或重解析点，未跟随",wrong_object_type:"文件或目录类型不匹配",device_unavailable:"设备暂不可用",volume_or_scope_changed:"扫描卷或范围已变",
 checkpoint_incomplete:"断点数据不完整",validation_budget_exhausted:"复核受本轮时间或资源上限限制",interrupted:"复核被中断",read_or_metadata_unavailable:"无法读到必要信息",unknown:"不能确定具体原因"};
const reason=(s:string)=>{
 if(!s)return "";
 if(s==="scoped_boundary_preview")return "已读分支可以查看；主动跳过与无法读取均保留边界，不判定未观察对象消失。";
 if(s==="permission_frontier_reopened")return "权限恢复的局部目录已加入队列，其他目录保持封存。";
 if(s==="changed_subtree_requeued")return "检测到局部变化，仅重新读取变化的文件夹，保留其他断点。旧结果不变。";
 if(s==="scoped_depth_preview")return "所选层级已读完；更深目录未知，可查看已核实对象或继续扫描。";
 if(s==="maximum_depth_boundary")return "已到允许的最大32层；未进入的目录仍未知。可将更深的文件夹单独选为扫描范围。";
 if(s==="depth_frontier_expanded")return "已保留核实过的目录，现在从深度边界继续。";
 if(s==="ready_to_revalidate")return "各段已读完，接下来还要复核，才能发布本轮结果。";
 if(s==="segment_committed")return "已写入断点，可关闭后继续。";
 if(s==="explicit_cancel")return "任务已取消，不会用这一轮替换旧结果。";
 if(s==="revalidation_time_budget_reached")return "复核时间已用完。可以缩小范围，或只延长复核时间再试。";
 if(s==="planned_boundary_prevents_complete_publication")return "达到扫描边界，不等于文件或目录已改变。";
 if(s==="scope_anchor_unverified")return "无法验证原扫描根；没有证据表明对象已替换。";
 if(/single_directory_exceeds|single_directory_checkpoint_byte/.test(s))return "单个目录太大，无法安全保存半个目录。可以改选其下一个子目录。";
 if(s==="directory_contains_unreadable_entry"||s==="directory_enumeration_unverified")return "目录内存在未核实条目，不能标为已完整读完。";
 if(/changed|mismatch/.test(s))return "本次检查与断点不一致，未用这轮替换旧结果。";
 if(/rule|revision|root_identity/.test(s))return "范围、身份或规则未能核对，不能继续沿用原断点。";
 if(/budget|large/.test(s))return "这一步达到读取或断点上限，未读完的目录不会作为完整结果保存。";
 if(/unavailable|offline/.test(s))return "这个范围暂时不可读取，保留已有记录。";
 return "此步未完成，未把这一轮作为完整结果。";
};
const desc=(s:string)=>({queued:"等待首次读取",running:"读取中",paused:"已保存进度",completed:"已结束",canceled:"已取消",canceling:"取消中",failed:"不能继续",blocked:"需要重新开始"} as Record<string,string>)[s]||"状态待核实";

export function SegmentedScan({ready,root,path,depth,revision,blocked,install,menu,onRead,onCompleted}:{ready:boolean;root:string;path:string;depth:number;revision:number;blocked:boolean;install:boolean;menu:boolean;onRead:(root:string,sid:string)=>void;onCompleted:()=>void}){
 const [verifyMs,setVerifyMs]=useState(""),[recent,setRecent]=useState<JsonObject[]>([]);
 const [tickets,setTickets]=useState<JsonObject[]>([]),[last,setLast]=useState<JsonObject|null>(null),[busy,setBusy]=useState(false),[message,setMessage]=useState(""),[error,setErr]=useState(""),[loaded,setLoaded]=useState(false);
 const [preview,setPreview]=useState<JsonObject|null>(null);
 const hold=useRef(false),alive=useRef(true),active=useRef("");
 async function list(){const r=obj(await rpc("discovery.pending_segments",{}));if(alive.current){setTickets(rows(r.items));setRecent(rows(r.recent_terminal));setLoaded(true)}}
 useEffect(()=>{
   if(!busy)return;
   let mounted=true;
   const h=window.setInterval(()=>{const id=active.current;if(!id)return;
     void rpc("discovery.status",{task_id:id}).then(raw=>{const v=obj(raw);
       if(mounted&&active.current===id&&["running","canceling"].includes(text(v.status)))setLast(v);
     }).catch(()=>{});
   },500);
   return ()=>{mounted=false;window.clearInterval(h)};
 },[busy]);
 useEffect(()=>{alive.current=true;if(ready)void list().catch(()=>{if(alive.current)setLoaded(false)});return()=>{alive.current=false;hold.current=true}},[ready]);
 async function process(id:string,auto:boolean){
   if(active.current)return;active.current=id;hold.current=false;setBusy(true);setErr("");
   try{
     let n=0;
     do{
       const r=obj(await rpc("discovery.step",{task_id:id}));if(!alive.current)return;
       setLast(r);n++;const s=text(r.status);
       if(obj(r.segmented_progress).awaiting_local_retry===true){setMessage("部分目录无法读取，其他已核实结果可查看。恢复权限后可仅重试这些目录。");break}
       if(obj(r.segmented_progress).awaiting_depth_consent===true){setMessage("已核实当前范围，更深目录仍未知。可查看本轮对象，或一键安全扫描更深层级。");break}
       if(["canceled","failed","completed","blocked"].includes(s)||r.resume_allowed===false){if(s==="completed")onCompleted();setMessage(s==="completed"?"任务已结束，请查看覆盖和候选。":s==="canceled"?"已取消，旧库和项目文件保持不变。":"此断点不能再继续；旧库不变。请检查原因后重新准备。");break}
       if(!auto||hold.current){setMessage("已停在段与段之间。关闭窗口后也可从下面的进度继续。");break}
       if(!["queued","paused","running"].includes(s)){setMessage("收到未识别的任务状态，已停止自动继续。");break}
       await new Promise(resolve=>window.setTimeout(resolve,100));
     }while(alive.current&&!hold.current&&n<4096);
     if(alive.current&&n>=4096)setMessage("本次连续读取已到界面上限；已保存的段仍可继续。");
   }catch(e){if(alive.current)setErr("读取未完成，先刷新已保存进度。"+String(e))}
   finally{active.current="";if(alive.current){setBusy(false);await list().catch(()=>setLoaded(false))}}
 }
 async function start(){
   if(!root||busy||blocked)return;setErr("");setBusy(true);
   try{const r=obj(await rpc("discovery.prepare",{root_ids:[root],confirm:true,expected_revision:revision,single_root:{id:root,path,depth},segmented:true,...(verifyMs?{revalidation_max_ms:Number(verifyMs)}:{}),windows_installation_evidence:install,windows_start_menu:install&&menu}));const id=text(r.task_id),single=obj(r.confirmed_single),identity=obj(single.identity);if(single.id!==root||single.path!==path||single.depth!==depth||single.bulk_configuration_changed!==false||!text(identity.volume_id)||!text(identity.file_id)||!id||r.scanned!==false||r.confirmed_revision!==revision||!Array.isArray(r.confirmed_root_ids)||r.confirmed_root_ids.length!==1||r.confirmed_root_ids[0]!==root){if(id&&r.scanned===false)await rpc("discovery.cancel",{task_id:id}).catch(()=>{});throw Error("任务回执不符合已选单根，没有开始读取。")}setLast(r);setMessage("只读读取第一段，完成后显示可恢复的检查点。");await process(id,false)}
   catch(e){setErr("没有开始分段扫描。"+String(e));setBusy(false)}
 }
 async function drop(id:string){
   if(!id||!window.confirm("取消本次分段任务？这个断点将不能再继续。原有项目库和磁盘文件不受影响。"))return;
   hold.current=true;setErr("");try{const r=obj(await rpc("discovery.cancel",{task_id:id}));setLast(r);setMessage("已请求取消；以后台任务的最终状态为准。");await list()}catch(e){setErr(String(e))}
 }
 async function refresh(){setErr("");try{await list();setMessage("已重新读取本机保存的断点。")}catch(e){setErr(String(e))}}
 async function deepen(id:string){if(active.current||busy)return;setBusy(true);setErr("");try{const r=obj(await rpc("discovery.deepen",{task_id:id}));setLast(r);setPreview(null);if(r.status==="paused")await process(id,true)}catch(e){setErr(String(e))}finally{setBusy(false);await list()}}
 async function retryLocal(id:string){if(active.current||busy)return;setBusy(true);setErr("");try{const r=obj(await rpc("discovery.retry_local",{task_id:id}));setLast(r);setPreview(null);if(r.status==="paused"&&obj(r.segmented_progress).awaiting_local_retry!==true)await process(id,true);else setMessage("仍无法读取的目录保持未知；未改写旧基线。")}catch(e){setErr(String(e))}finally{setBusy(false);await list()}}
 async function viewPreview(id:string){try{setPreview(obj(await rpc("discovery.scoped_preview",{task_id:id})))}catch(e){setErr(String(e))}}
 const all=tickets.map(v=>last&&v.task_id===last.task_id?last:v);
 if(last&&text(last.task_id)&&!all.some(v=>v.task_id===last.task_id))all.unshift(last);
 const previous=recent.find(v=>v.root_id===root&&!all.some(x=>x.task_id===v.task_id));
 if(previous)all.push({...previous,previous_result:true});
 return <section className="segscan" aria-label="可恢复分段扫描">
 <details><summary>大目录：分段扫描与续扫{tickets.length?"（"+tickets.length+" 个未完成任务）":""}</summary>
 <p>适合一次扫不完、或需要中途关窗的目录。每段只读一个有限范围；下次会先核对文件变化。已存进度不等于已登记，未完成的根不会替换旧结果。</p>
 <p>当前单根：<strong>{path||"请从上方选择一个已保存的目录"}</strong>。普通多根扫描仍由上方“开始只读扫描”发起。</p>
 <details><summary>高级：复核时间上限</summary><label>最终复核每次最多<select aria-label="复核时间上限" value={verifyMs} disabled={busy||blocked} onChange={e=>setVerifyMs(e.target.value)}>
 <option value="">默认：跟随每片时间（通常 15 秒）</option><option value="30000">30 秒</option><option value="60000">60 秒</option></select></label>
 <p>只影响新分段任务的两次复核，不增加每片扫描的时间或条目上限，也不会放宽文件、目录或来源检查。系统调用可能有延迟。</p></details>
 <div className="actions"><button disabled={!ready||!root||busy||blocked} onClick={()=>void start()}>读取第一段</button><button disabled={!ready||busy} onClick={()=>void refresh()}>刷新已保存进度</button></div>
 {loaded&&!tickets.length&&<p>没有待续扫的任务。</p>}{tickets.length===10&&<p>当前显示最近 10 个未完成任务。</p>}
 {all.map((t,i)=>{const id=text(t.task_id),p=obj(t.segmented_progress),s=text(t.status),again=t.resume_allowed===true||(["queued","paused","running"].includes(s)&&t.resume_allowed!==false),done=rows(t.results).find(v=>text(v.session_id));
 return <article key={id||i} className="root-outcomes"><strong>{t.previous_result===true?"上次未完成 · ":""}{s==="running"&&t.phase==="segmented_revalidation"?"正在复核":desc(s)}</strong> {id?"· 任务 "+id.slice(0,8):""}
 <p>已完成目录：{num(p.completed_directories)??"待记录"}；排队目录：{num(p.queued_directories)??"待记录"}；已枚举：{num(p.entries_enumerated)??"待记录"}；已保存步数：{num(p.step_count)??"待记录"}。不把未知总量写成百分比。</p>
 {typeof p.coverage_gaps==="number"&&p.coverage_gaps>0&&<p>有 {p.coverage_gaps} 个目录未能完整读取。{Object.entries(obj(p.coverage_gap_reasons)).map(([r,n])=><small key={r}> {reason(r)}（{String(n)} 处）</small>)}</p>}
 {(()=>{const limits=obj(p.budgets), enumeration=obj(limits.enumeration),verification=obj(limits.revalidation), passes=obj(p.revalidation_passes),receipt=obj(p.revalidation),attr=obj(receipt.attribution),why=text(attr.reason);
   return <>
    {num(enumeration.max_ms_per_step)!==null&&<p aria-label="分段预算">每片读取最多 {Number(enumeration.max_ms_per_step)/1000} 秒 / {num(enumeration.max_entries_per_step)} 条（合计最多 {num(enumeration.batch_max_entries)} 次枚举）；复核最多 {Number(verification.max_ms_per_pass)/1000} 秒 / 次，共 {num(verification.passes)} 次。</p>}
    {Object.entries(passes).sort(([a],[b])=>(a==="before_sources"?0:a==="after_sources"?1:2)-(b==="before_sources"?0:b==="after_sources"?1:2)).map(([phase,data])=>{const pass=obj(data);return <p key={phase} aria-label="复核计数">{phase==="before_sources"?"合并后复核":"获取来源后复核"}：{pass.complete===true?"完成":"未完成"}，耗时 {num(pass.elapsed_ms)??"未知"} 毫秒；复核目录 {num(pass.directories_checked)??"未知"}、文件 {num(pass.files_checked)??"未知"}。</p>})}
    {!!text(receipt.message)&&<p>{text(receipt.message)} 原有扫描结果未被替换。</p>}
    {!!text(obj(p.epoch_guard).message)&&<p aria-label="断点守卫">{text(obj(p.epoch_guard).message)} 旧结果没有被替换。</p>}
    {why&&<p aria-label="复核原因">具体原因：{detailLabel[why]||"不能确定具体原因"}。</p>}
    {Object.keys(obj(receipt.coverage_boundaries)).length>0&&<ul aria-label="未覆盖边界">{Object.entries(obj(receipt.coverage_boundaries)).map(([key,n])=><li key={key}>{boundaryLabel[key]||"其他边界"}：{num(n)} 处</li>)}</ul>}
   </>;
 })()}
 {num(p.partial_repair_count)!==null&&<p aria-label="局部续扫">已局部重扫 {num(p.partial_repair_count)} 次；上次保留 {num(obj(p.partial_repair_last).retained_directories)} 个已完目录，撤回 {num(obj(p.partial_repair_last).discarded_directories)} 个待重扫目录。仍需完整复核。</p>}
 {!!text(p.reason)&&<details><summary>{reason(text(p.reason))}</summary><small>记录代码：{text(p.reason)}</small></details>}
 <div className="actions">{typeof p.verified_object_count==="number"&&(p.awaiting_depth_consent===true||p.awaiting_local_retry===true||p.reason==="maximum_depth_boundary"||p.reason==="scoped_boundary_preview")&&<button disabled={busy} onClick={()=>void viewPreview(id)}>查看本轮已核实对象（不登记）</button>}
 {p.awaiting_depth_consent===true&&<button disabled={busy||blocked} onClick={()=>void deepen(id)}>扫描更深层级（仅本次，最多32层）</button>}
 {p.awaiting_local_retry===true&&<button disabled={busy||blocked} onClick={()=>void retryLocal(id)}>仅重试无法读取的目录</button>}
 {again&&p.awaiting_depth_consent!==true&&p.awaiting_local_retry!==true&&<><button disabled={busy||blocked} onClick={()=>void process(id,false)}>只读下一段</button><button disabled={busy||blocked} onClick={()=>void process(id,true)}>连续读取至结束</button></>}
 {busy&&active.current===id&&<button onClick={()=>{hold.current=true;setMessage("将在当前段安全结束后暂停。")}}>本段结束后暂停</button>}
 {again&&<button onClick={()=>void drop(id)}>取消这次分段扫描</button>}
 {done&&<button onClick={()=>onRead(text(done.root_id),text(done.session_id))}>查看本根扫描结果</button>}</div></article>})}
 {preview?.available===true&&<section aria-label="本轮范围预览"><p>扫描范围 {num(preview.scope_depth)} 层，已核实 {num(preview.verified_object_count)} 个对象，仅列前25个。不是正式登记结果。</p>{preview.partial_boundary===true&&<><p>边界以内的候选仅供核对，归属未知，不能登记或启动。若需登记，请先将健康分支单独选为扫描范围，完整扫描后人工确认。</p><ul aria-label="本地覆盖边界">{rows(preview.local_boundaries).map((r,i)=><li key={i}>{text(r.relative_path)}：{r.status==="excluded"?"明确排除":r.status==="failed"?"无权限":r.status==="skipped"?"链接或其他未跟随区域":"深度边界"}</li>)}</ul></>}<p>已观察对象不一定是软件。只读文件证据暂提名 {num(obj(preview.filesystem_only_candidate_preview).count)??"未知"} 项；不代表已确认入口或归属。</p><ul>{rows(obj(preview.filesystem_only_candidate_preview).sample).map(r=><li key={text(r.path)}>{text(r.path)}（{text(r.type)}）</li>)}</ul><ul>{rows(preview.objects).map(r=><li key={text(r.relative_path)}>{text(r.relative_path)}</li>)}</ul><button onClick={()=>setPreview(null)}>收起预览</button></section>}
 {message&&<p role="status">{message}</p>}{error&&<p role="alert">{error}</p>}
 </details></section>
}
