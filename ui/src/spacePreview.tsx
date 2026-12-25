import {OutputProtection,ProtectionHistory} from "./outputProtection";
import React,{useEffect,useRef,useState} from "react";
import {rpc,Json,JsonObject} from "./rpc";
import {gbLabel} from "./sizeViews";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const n=(v:Json|undefined)=>typeof v==="number"?v:0;
const s=(v:Json|undefined)=>typeof v==="string"?v:"";
const terminal=(v:JsonObject)=>["completed","failed","canceled"].includes(s(v.status));
export function SpacePreview({id,path,visible=true}:{id:string;path:string;visible?:boolean}){
 const [fileQuery,setFileQuery]=useState(""),[pageSize,setPageSize]=useState(20),[protectionChanged,setProtectionChanged]=useState(false);
 const [active,setActive]=useState<JsonObject[]>([]),[recoverMessage,setRecoverMessage]=useState("");
 const [open,setOpen]=useState(false),[working,setWorking]=useState(false),[data,setData]=useState<JsonObject>({}),[error,setError]=useState("");
 const panel=useRef<HTMLDivElement>(null);const work=useRef<{id:string;closed:boolean;ended:boolean}|null>(null);
 function requestClose(w=work.current){
  if(!w||w.closed)return;w.closed=true;
  if(w.id&&!w.ended)void rpc("tasks.cancel",{task_id:w.id}).catch(e=>setError("取消请求未确认："+String(e)));
 }
 useEffect(()=>{const outer=panel.current?.closest("details");const handler=()=>{if(outer&&!outer.open){requestClose();setOpen(false)}};outer?.addEventListener("toggle",handler);return()=>{outer?.removeEventListener("toggle",handler);requestClose()}},[]);
 useEffect(()=>{if(!visible){requestClose();setOpen(false)}},[visible]);
 useEffect(()=>{
  if(!working||!open)return;
  const t=window.setInterval(()=>{const w=work.current;if(w?.id&&!w.closed&&!w.ended)void rpc("tasks.get",{task_id:w.id}).then(v=>{if(!w.closed&&work.current===w&&!w.ended)setData(obj(v))}).catch(()=>{})},150);
  return()=>window.clearInterval(t)
 },[working,open]);
 async function launch(query=fileQuery,page=1){
  if(working||!id||!path)return;
  const w={id:"",closed:false,ended:false};work.current=w;setData({});setError("");setProtectionChanged(false);setOpen(true);setWorking(true);
  try{
   const h=obj(await rpc("system.health",{}));if(w.closed)return;
   const p=obj(await rpc("space.analyze",{deployment_id:id,expected_path:path,expected_revision:n(h.global_revision),confirm:true,file_query:query,file_page:page,file_page_size:pageSize}));
   w.id=s(p.task_id);if(!w.id)throw Error("任务编号缺失");
   if(w.closed){await rpc("tasks.cancel",{task_id:w.id});return}
   setData(p);
   const done=obj(await rpc("space.run",{task_id:w.id}));w.ended=terminal(done);
   if(!w.closed)setData(done)
  }catch(e){if(!w.closed)setError(String(e));if(w.id&&!w.ended&&!w.closed){requestClose(w)}}
  finally{if(work.current===w)setWorking(false)}
 }
 async function checkActive(){try{const r=obj(await rpc("space.active",{}));const items=Array.isArray(r.items)?r.items.map(obj):[];setActive(items);setRecoverMessage(items.length?"先等待当前任务，或在系统确认独立工作锁空闲后标记失联。":"没有未结束的空间任务。")}catch(e){setRecoverMessage(String(e))}}
 async function recover(t:JsonObject){
  if(!window.confirm("只在本台账的已证工作锁已释放时标记任务失败、结果未知；不会终止任何进程，也不会删除文件。继续？"))return;
  try{const r=obj(await rpc("space.recover",{task_id:s(t.task_id),confirm:true}));if(r.status!=="failed")throw Error("未核实任务状态");setActive([]);setRecoverMessage("已标记失联、结果未知；未核实进程终态。可以重新统计。");}
  catch(e){setRecoverMessage("未标记失联：可能仍有工作锁、台账身份变动或不是受支持的任务。"+String(e))}
 }
 async function cancelPending(t:JsonObject){try{await rpc("tasks.cancel",{task_id:s(t.task_id)});await checkActive();}catch(e){setRecoverMessage(String(e))}}
 function close(){requestClose();setOpen(false)}
 const m=obj(data.result);
 return <div ref={panel} className="pl-space-preview">
  <button type="button" disabled={working||!id||!path} onClick={()=>void launch(fileQuery,1)}>打开空间统计预览</button>
  <button type="button" disabled={working} onClick={()=>void checkActive()}>检查未结束的空间任务</button><ProtectionHistory deploymentId={id}/>
  {recoverMessage&&<p role="status">{recoverMessage}</p>}{active.map(t=><article key={s(t.task_id)}><p className="pl-path">{s(t.path)}</p><p>未结束：{s(t.status)}，最后观察 {n(t.entries_enumerated)} 条。当前进程终态未核实。</p><button type="button" onClick={()=>void cancelPending(t)}>请求取消该任务</button>{t.has_lease_receipt===true&&["running","canceling"].includes(s(t.status))&&<button type="button" onClick={()=>void recover(t)}>尝试标记失联（不终止进程）</button>}</article>)}
  {open&&<section role="dialog" aria-label="空间统计预览" style={{border:"1px solid #b4c9c5",padding:"12px",margin:"8px 0",borderRadius:"8px"}}>
   <h5>空间统计预览</h5><p className="pl-path">{path}</p><p>仅核验这个已登记位置的文件元数据，不读文件内容、不清理文件。关闭预览立即请求停止后台任务。</p>
   <button type="button" onClick={close}>关闭空间统计预览</button>
   {working?<p role="status">正在核验；已枚举 {n(data.entries_enumerated)} 条（包括两轮观察，总量未知）</p>:data.status==="completed"&&data.stale!==true&&m.state==="complete"?<>
    <dl><dt>关联逻辑大小（同物理文件计一次）</dt><dd>{gbLabel(m.logical_bytes)}</dd><dt>观察到的分配量</dt><dd>{gbLabel(m.allocated_bytes)}</dd><dt>预计可释放空间</dt><dd>未知：尚未核验用户成果保护与独占分配</dd><dt>范围外仍有硬链接</dt><dd>{n(m.external_link_physical_files)} 个物理文件；其可释放贡献 0 B（不寻找外部链接）</dd><dt>物理文件 / 路径别名</dt><dd>{n(m.unique_physical_files)} / {n(m.observed_alias_paths)}</dd><dt>匹配历史保护键的物理文件</dt><dd>{n(m.known_protected_physical_files)} 个；保守可释放贡献 0 B，不证明当前归属。其他仍未知。</dd></dl>
    {protectionChanged&&<p role="status">保护记录已变化，以上为上次核验，不是当前统计。</p>}
    <label>筛选相对文件路径<input aria-label="筛选相对文件路径" value={fileQuery} onChange={e=>setFileQuery(e.target.value)}/></label>
    <label>每页最多<select aria-label="每页文件数" value={pageSize} onChange={e=>setPageSize(Number(e.target.value))}>{[5,10,20].map(v=><option key={v} value={v}>{v}</option>)}</select></label>
    <button type="button" disabled={working} onClick={()=>void launch(fileQuery,1)}>重新核验并筛选文件</button>
    <button type="button" disabled={n(obj(m.file_inventory).page)<=1} onClick={()=>void launch(s(obj(m.file_inventory).query),n(obj(m.file_inventory).page)-1)}>上一文件页</button>
    <button type="button" disabled={n(obj(m.file_inventory).page)*n(obj(m.file_inventory).page_size)>=n(obj(m.file_inventory).total_matching_paths)} onClick={()=>void launch(s(obj(m.file_inventory).query),n(obj(m.file_inventory).page)+1)}>下一文件页</button>
    <OutputProtection key={s(data.task_id)} taskId={s(data.task_id)} expected={n(data.confirmed_revision)} inventory={obj(m.file_inventory)} sourceVolume={s(obj(data.deployment).volume)} onChanged={()=>setProtectionChanged(true)}/>
   </>:<p role="status">{data.status==="canceled"?"已取消，未保存部分结果":data.stale===true?"台账已变化，原统计不可作为当前结果。请重新打开核验。":"统计未完整核验；整个所选位置暂不可判断，不会按 0 计算"}</p>}
   {error&&<p role="alert">{error}</p>}
  </section>}{!open&&working&&<p role="status">正在请求停止；等待后台确认。</p>}{!open&&error&&<p role="alert">{error}</p>}
 </div>
}
