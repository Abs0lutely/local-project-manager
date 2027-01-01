import {CopyPath} from "./CopyPath";
import {ResultCount} from "./ResultCount";
import {usePanelEntrance} from "./panelMotion";
import {ComponentRuleAdvice} from "./componentRuleAdvice";
import React,{useEffect,useLayoutEffect,useRef,useState} from "react";
import {rpc,Json,RpcError} from "./rpc";
import {invoke} from "@tauri-apps/api/core";
import {listen} from "@tauri-apps/api/event";
import {createPortal} from "react-dom";
import {scanPlan,scanOutcome,directoryOutcome,gapDescription,unconfirmedDescription,type Target,type SkippedDrive} from "./simpleScanOutcome";

const obj=(v:unknown):v is Record<string,unknown>=>v!==null&&typeof v==="object"&&!Array.isArray(v);
const count=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0;
const digest=(v:unknown):v is string=>typeof v==="string"&&/^[0-9a-f]{64}$/.test(v);
const identity=(x:unknown,y:unknown)=>obj(x)&&obj(y)&&typeof x.file_id==="string"&&!!x.file_id&&typeof x.volume_id==="string"&&!!x.volume_id&&x.file_id===y.file_id&&x.volume_id===y.volume_id;
const exact=(v:Record<string,unknown>,fields:string[])=>Object.keys(v).length===fields.length&&fields.every(k=>Object.hasOwn(v,k));
const malformed=()=>new Error("无法核对本机核心返回结果。");
const message=(e:unknown)=>e instanceof RpcError?e.message:e instanceof Error?e.message:"本机操作未完成，请重试。";
type Row={path:string; state:string; saved:boolean; added:number; revisited:number; automatic:number; installed:number; independent:number; portable:number; conda:number; archive:number; archiveUnverified:number; model:number; modelUnverified:number; resource:number; resourceUnverified:number; bundle:number; bundleUnverified:number; registryPartial:boolean; positionLimited:boolean; gaps:number|null;canceled?:boolean;dispatched?:boolean};
function confirmed(value:Json,target:Target):Row{
 if(!obj(value)||!count(value.gaps)||!obj(value.saved))throw malformed();
 const fields=["saved","gaps",...["gap_reasons","automatic_project_groups","automatic_installed_groups","automatic_independent_software","automatic_portable_groups","automatic_conda_tools","installation_coverage","automatic_archive_files","archive_unverified","automatic_model_files","model_unverified","automatic_resource_collections","resource_unverified","automatic_bundle_collections","bundle_unverified"].filter(key=>Object.hasOwn(value,key))];
 if(!exact(value,fields))throw malformed();
 const model=Object.hasOwn(value,"automatic_model_files")?value.automatic_model_files:0;
 const modelUnverified=Object.hasOwn(value,"model_unverified")?value.model_unverified:0;
 const resource=Object.hasOwn(value,"automatic_resource_collections")?value.automatic_resource_collections:0;
 const resourceUnverified=Object.hasOwn(value,"resource_unverified")?value.resource_unverified:0;
 const bundle=Object.hasOwn(value,"automatic_bundle_collections")?value.automatic_bundle_collections:0;
 const bundleUnverified=Object.hasOwn(value,"bundle_unverified")?value.bundle_unverified:0;
 const s=value.saved;
 const coverage=Object.hasOwn(value,"installation_coverage")?value.installation_coverage:{registry_partial:false,position_limited:false};
 if(!obj(coverage)||!exact(coverage,["registry_partial","position_limited"])||typeof coverage.registry_partial!=="boolean"||typeof coverage.position_limited!=="boolean")throw malformed();
 const automatic=Object.hasOwn(value,"automatic_project_groups")?value.automatic_project_groups:0;
 const installed=Object.hasOwn(value,"automatic_installed_groups")?value.automatic_installed_groups:0;
 const conda=Object.hasOwn(value,"automatic_conda_tools")?value.automatic_conda_tools:0;
 const independent=Object.hasOwn(value,"automatic_independent_software")?value.automatic_independent_software:0;
 const portable=Object.hasOwn(value,"automatic_portable_groups")?value.automatic_portable_groups:0;
 const archive=Object.hasOwn(value,"automatic_archive_files")?value.automatic_archive_files:0;
 const archiveUnverified=Object.hasOwn(value,"archive_unverified")?value.archive_unverified:0;
 if(!exact(s,["report_digest","root_identity","root_path","scope_complete","candidates_observed","inserted","revisited","category","global_revision","formal_assets_registered"])
   ||!digest(s.report_digest)||!obj(s.root_identity)||s.root_identity.volume_id!==target.volume_id||!identity(s.root_identity,s.root_identity)
   ||s.root_path!==target.path||(target.file_id!==undefined&&s.root_identity.file_id!==target.file_id)||s.scope_complete!==(value.gaps===0)||s.category!=="unclassified"||s.formal_assets_registered!==0
   ||!count(s.global_revision)||s.global_revision===0||!count(s.inserted)||!count(s.revisited)||!count(s.candidates_observed)
   ||s.inserted+s.revisited!==s.candidates_observed||!count(automatic)||!count(installed)||!count(independent)||independent>installed||!count(portable)||!count(conda)||!count(archive)||!count(archiveUnverified)||!count(model)||!count(modelUnverified)||!count(resource)||!count(resourceUnverified)||!count(bundle)||!count(bundleUnverified)||automatic+installed+portable+conda+archive+model+resource+bundle>s.candidates_observed)throw malformed();
 return {path:target.path,state:gapDescription(value.gaps,value.gap_reasons),saved:true,added:s.inserted,revisited:s.revisited,automatic,installed,independent,portable,conda,archive,archiveUnverified,model,modelUnverified,resource,resourceUnverified,bundle,bundleUnverified,registryPartial:coverage.registry_partial,positionLimited:coverage.position_limited,gaps:value.gaps};
}
export function SimpleHome({ready,canStart,status,checking,prepare,recheck,onBusy,onComplete,openLibrary}:{
 ready:boolean;canStart:boolean;status:string;checking:boolean;prepare:()=>Promise<void>;recheck:()=>void;onBusy:(v:boolean)=>void;onComplete:(summary:string,automatic:number,installed:number,preferred?:Category)=>void;openLibrary:()=>void
}){
 const selectedMode=useRef(false);
 const running=useRef(false),stopWanted=useRef(false),finishing=useRef(false),scanId=useRef<string|null>(null),stopSignal=useRef<Promise<boolean>|null>(null);
 const [busy,setBusy]=useState(false),[stopping,setStopping]=useState(false),[ending,setEnding]=useState(false),[progress,setProgress]=useState(""),[results,setResults]=useState<Row[]>([]),[skipped,setSkipped]=useState<SkippedDrive[]>([]);
 const closeIntent=useRef<"prompt"|"exit"|"closing"|null>(null),lastBatchSafe=useRef(true),unfinishedScan=useRef<string|null>(null);
 const [closeReady,setCloseReady]=useState(false),[closeListenerFailed,setCloseListenerFailed]=useState(false),[closeDialog,setCloseDialog]=useState<"prompt"|"waiting"|"error"|null>(null),[closeError,setCloseError]=useState("");
 const closeDialogRef=useRef<HTMLDivElement>(null);
 function showCloseFailure(text:string){
  closeIntent.current="prompt";setCloseError(text);setCloseDialog("error");
 }
 async function keepWindow(){
  // Clear the local intent before native releases pending; a new close event
  // arriving during the acknowledgement must not be hidden by an older reply.
  closeIntent.current=null;setCloseDialog(null);
  try{await invoke("ordinary_close_continue");}
  catch{showCloseFailure("关闭请求状态未能重置，请再次操作。");}
 }
 async function closeWhenIdle(){
  closeIntent.current="closing";
  if(unfinishedScan.current){
   try{const v=await rpc("scope.simple_finish",{scan_id:unfinishedScan.current});if(obj(v)&&v.finished===true)unfinishedScan.current=null;}
   catch(e){if(e instanceof RpcError&&e.kind==="ERR_STALE_REVISION")unfinishedScan.current=null;}
  }
  try{await invoke("ordinary_close_window");}
  catch(e){showCloseFailure(typeof e==="string"?e:message(e));}
 }
 async function retrySafeExit(){
  if(closeIntent.current!=="prompt"||running.current)return;
  closeIntent.current="closing";setCloseDialog("waiting");
  try{await invoke("ordinary_close_recover_window");}
  catch(e){showCloseFailure(typeof e==="string"?e:message(e));}
 }
 function onNativeClose(){
  if(closeIntent.current)return;
  if(running.current){closeIntent.current="prompt";setCloseDialog("prompt");}
  else void closeWhenIdle();
 }
 useEffect(()=>{
  let disposed=false;let unlisten:(()=>void)|undefined;
  void listen("pandian-ordinary-close-requested",()=>{if(!disposed)onNativeClose();}).then(async off=>{
   if(disposed){off();return;}unlisten=off;
   await invoke("ordinary_close_ready");
   if(!disposed)setCloseReady(true);
  }).catch(()=>{if(!disposed){setCloseReady(false);setCloseListenerFailed(true);}});
  return()=>{disposed=true;unlisten?.();};
 },[]);
 useEffect(()=>{if(closeDialog){const dialog=closeDialogRef.current;(dialog?.querySelector<HTMLElement>("button:not([disabled])")??dialog)?.focus();}},[closeDialog]);
 async function stopAndExit(){
  if(closeIntent.current!=="prompt")return;
  closeIntent.current="exit";
  if(running.current){setCloseDialog("waiting");requestStop();}
  else if(lastBatchSafe.current)await closeWhenIdle();
  else showCloseFailure("本轮已有未确认的保存或收尾结果，窗口未自动退出。请核对项目库后再决定是否退出。");
 }

 function signalStop(id:string):Promise<boolean>{
  if(!stopSignal.current){
   stopSignal.current=rpc("scope.simple_stop",{scan_id:id}).then(value=>{
    if(!obj(value)||value.stop_requested!==true||typeof value.commit_in_progress!=="boolean")throw malformed();
    return true;
   }).catch(()=>false);
  }
  return stopSignal.current;
 }
 function requestStop(){
  if(!running.current||stopWanted.current||finishing.current)return;
  stopWanted.current=true;setStopping(true);
  setProgress(selectedMode.current?"正在停止目录盘点… 等待读取或保存结束，已保存记录保留。":"正在停止盘点… 等待本盘读取或保存结束，不再启动其他盘，已保存记录保留。");
  if(scanId.current)void signalStop(scanId.current);
 }
 async function start(directory=false){
  if(!canStart||!closeReady||running.current||closeIntent.current||unfinishedScan.current)return;
  running.current=true;selectedMode.current=directory;stopWanted.current=false;finishing.current=false;scanId.current=null;stopSignal.current=null;
  setBusy(true);setStopping(false);setEnding(false);onBusy(true);setResults([]);setSkipped([]);setProgress(directory?"请选择要盘点的本机目录…":"正在准备本地项目库…");
  let completed:{summary:string;automatic:number;installed:number;preferred?:Category}|null=null;
  let closeSafe=true;lastBatchSafe.current=true;
  try{
   let selection: {token:string;target:Target}|null=null;
   if(directory){
    const picked=await invoke<Json>("choose_simple_scan_directory");
    if(!obj(picked))throw malformed();
    if(picked.canceled===true){setProgress("已取消目录选择，没有扫描或写入项目库。");return;}
    if(picked.canceled!==false||picked.scope!=="directory"||picked.depth!==3||
       typeof picked.selection_token!=="string"||!/^[0-9a-f]{16}$/.test(picked.selection_token)||
       typeof picked.path!=="string"||!/^[A-Z]:[\\/]/.test(picked.path)||!obj(picked.root_identity)||
       typeof picked.root_identity.volume_id!=="string"||!/^win-[0-9a-f]{8}$/.test(picked.root_identity.volume_id)||
       typeof picked.root_identity.file_id!=="string"||!picked.root_identity.file_id)throw malformed();
    selection={token:picked.selection_token,target:{letter:picked.path[0],path:picked.path,
      volume_id:picked.root_identity.volume_id,file_id:picked.root_identity.file_id}};
    if(stopWanted.current){setProgress("目录盘点已停止；没有开始读取或写入。");return;}
   }
   await prepare();
   if(stopWanted.current){setProgress(directory?"目录盘点已停止：尚未读取所选目录。":"盘点已停止：还没有开始读取任何盘，原有记录保留。");return;}
   setProgress(directory?"正在核对所选目录…":"正在读取可用固定盘…");
   const begin=selection?await rpc("scope.simple_begin_directory",{selection_token:selection.token}):await rpc("scope.simple_begin",{});
   if(!obj(begin)||typeof begin.scan_id!=="string"||!/^[0-9a-f]{16}$/.test(begin.scan_id))throw malformed();
   const id=begin.scan_id;scanId.current=id;
   if(selection&&(begin.scope!=="directory"||begin.depth!==3||begin.path!==selection.target.path||
      !obj(begin.root_identity)||begin.root_identity.volume_id!==selection.target.volume_id||
      begin.root_identity.file_id!==selection.target.file_id))throw malformed();
   const plan=selection?{targets:[selection.target],skipped:[],historyNotes:[],historyUnknown:false}:scanPlan(begin);
   const list=plan.targets;setSkipped(plan.skipped);
   if(stopWanted.current)await signalStop(id);
   const done:Row[]=[];let inserted=0,revisited=0,automatic=0,installed=0;
   for(const target of list){
    if(stopWanted.current)break;
    if(directory)setProgress("正在盘点所选目录 "+target.path+"（相对深度 3）…");
    else setProgress(`正在盘点 ${target.path}（已处理 ${done.length}/${list.length}，已保存 ${inserted+revisited} 组）…`);
    let row:Row;let dispatched=false;
    try{
     if(!target.volume_id)throw new Error("卷身份无法核对。");
     dispatched=true;
     row=confirmed(selection?await rpc("scope.simple_import_directory",{scan_id:id}):
        await rpc("scope.simple_import",{letter:target.letter,volume_id:target.volume_id,scan_id:id}),target);
     inserted+=row.added;revisited+=row.revisited;automatic+=row.automatic;installed+=row.installed;
    }catch(e){
     const kind=!target.volume_id?"identity_unknown":e instanceof RpcError?e.kind:"";
     const canceled=dispatched&&kind==="ERR_SCAN_CANCELED";
     if(dispatched&&!canceled)closeSafe=false;
     row={path:target.path,state:canceled?(directory?"已取消所选目录，未提交新观察":"本盘已取消，未提交本盘新观察"):!dispatched?"卷身份无法核对，未开始读取":unconfirmedDescription(kind)+"，未收到保存成功确认，请稍后重试。",saved:false,canceled,dispatched,added:0,revisited:0,automatic:0,installed:0,independent:0,portable:0,conda:0,archive:0,archiveUnverified:0,model:0,modelUnverified:0,resource:0,resourceUnverified:0,bundle:0,bundleUnverified:0,registryPartial:false,positionLimited:false,gaps:null};
     // The core can report cancellation independently; don't dispatch a later
     // disk once cancellation is confirmed by the worker.
     if(canceled){stopWanted.current=true;setStopping(true);}
    }
    done.push(row);setResults([...done]);
   }
   finishing.current=true;setEnding(true);
   const stopConfirmed=stopWanted.current?await signalStop(id):true;
   if(!stopConfirmed)closeSafe=false;
   const saved=done.filter(r=>r.saved).length;
   const registryPartial=done.some(r=>r.saved&&r.registryPartial),positionLimited=done.some(r=>r.saved&&r.positionLimited);
   const coverageNote=saved?((registryPartial?" 部分安装登记无法读取；已核实的条目仍已保存。":"")+(positionLimited?" 部分安装位置未能核对。":"")+" 安装登记只匹配本次范围；没有匹配不代表未安装。"):"";
   const total=(key:"automatic"|"installed"|"independent"|"portable"|"conda"|"archive"|"archiveUnverified"|"model"|"modelUnverified"|"resource"|"resourceUnverified"|"bundle"|"bundleUnverified")=>done.reduce((sum,row)=>sum+(row.saved?row[key]:0),0);
   const classTotals=saved?` 本次确认保存结果的自动分类：开发项目 ${total("automatic")} 组、安装登记匹配 ${total("installed")} 组（其中已核独立软件 ${total("independent")} 组，另有配套组件）${total("portable")?"、便携软件（本地声明） "+total("portable")+" 组":""}${total("conda")?"、独立 Conda 工具 "+total("conda")+" 组":""}、已核安装包及归档 ${total("archive")} 个（${total("archiveUnverified")} 个待核或身份未确认）、AI 模型文件 ${total("model")} 个（${total("modelUnverified")} 个待核或身份未确认）、Obsidian 资料集合 ${total("resource")} 组（${total("resourceUnverified")} 组待核或身份未确认）、AI 整合包 ${total("bundle")} 组（${total("bundleUnverified")} 组待核或身份未确认）。有可靠身份的待核文件可在未分类查看。`:"";
   const outcome=selection?directoryOutcome(selection.target.path,done[0],inserted,revisited,stopWanted.current,stopConfirmed):
      scanOutcome(plan,done,inserted,revisited,stopWanted.current,stopConfirmed);
   const summary=outcome+classTotals+coverageNote;
   setProgress(summary);
   if(saved){
    const preferred:Category|undefined=automatic===0&&installed===0&&total("portable")>0?"independent":selection&&automatic===0&&installed===0?
      (total("model")?"model":(total("conda")||total("portable"))?"independent":total("bundle")?"bundle":total("resource")?"resource":total("archive")?"archive":"unclassified"):undefined;
    completed={summary,automatic,installed,preferred};
   }
  }catch(e){closeSafe=false;setProgress(message(e));}
  finally{
   finishing.current=true;setEnding(true);
   let finishOk=true;
   if(scanId.current){
    const id=scanId.current;
    if(stopWanted.current&&!await signalStop(id))closeSafe=false;
    try{
     const result=await rpc("scope.simple_finish",{scan_id:id});
     if(!obj(result)||result.finished!==true)throw malformed();
     unfinishedScan.current=null;
    }catch{finishOk=false;closeSafe=false;unfinishedScan.current=id;setProgress(previous=>previous+" 本轮调用已结束，但批次收尾未确认，请核对后再退出。");}
   }
   scanId.current=null;stopSignal.current=null;running.current=false;stopWanted.current=false;finishing.current=false;
   lastBatchSafe.current=closeSafe&&finishOk;
   setBusy(false);setStopping(false);setEnding(false);onBusy(false);selectedMode.current=false;
   if(closeIntent.current==="exit"){
    if(lastBatchSafe.current)await closeWhenIdle();
    else showCloseFailure("停止、保存或批次收尾尚未确认。已等待当前调用结束，窗口没有自动退出；原有记录请在项目库核对后再关闭。");
   }else if(finishOk&&completed)onComplete(completed.summary,completed.automatic,completed.installed,completed.preferred);
  }
 }
 return <><section className="card simple-home" aria-busy={busy} aria-labelledby="simple-home-heading">
  <h2 id="simple-home-heading">盘点我的软件与项目</h2>
  {!busy&&<p>扫描全部可用固定盘，将候选保存到本地项目库。不会执行、移动或删除文件。</p>}
  <details hidden={busy}><summary>盘点范围与识别方式</summary><p>一键盘点所有可用固定盘，先浅查前三层目录名称，再有限核对项目依赖和源码结构。候选自动保存到项目库；符合证据要求的开发项目、已安装软件、已核主入口独立软件、已识别的配套组件、安装包及归档、AI 模型、整合包和资料集合自动分类，其余列入「未分类」，不会执行、移动或删除文件。</p>
    <p>也可只盘点一个目录：从所选目录相对浅查前三层，自动分类保存到普通项目库，不扫描其他盘符。</p>
    <button type="button" disabled={busy||!canStart||!closeReady||closeDialog!==null||!!unfinishedScan.current} onClick={()=>void start(true)}>选择目录盘点</button>
  </details>
  {!ready&&<p role="status">{status}</p>}
  {!closeReady&&<p role="status">{closeListenerFailed?"窗口关闭保护未能启用，请重新打开盘点。":"正在准备窗口关闭保护；未就绪时不会开始盘点。"}</p>}
  <div className="actions"><button type="button" className="primary simple-start" disabled={busy||!canStart||!closeReady||closeDialog!==null||!!unfinishedScan.current} onClick={()=>void start()}>{busy?"正在盘点…":"开始盘点"}</button>
   {busy&&<button type="button" disabled={stopping||ending} onClick={requestStop}>{stopping?"正在停止…":"停止盘点"}</button>}
   {ready&&<button disabled={busy} onClick={openLibrary}>打开项目库</button>}
   {!canStart&&!busy&&<button disabled={checking} onClick={recheck}>重新核对</button>}</div>
  {progress&&<p role="status" aria-live="polite">{progress}</p>}
  {(!!skipped.length||!!results.length)&&<details><summary>{results.some(r=>r.path.length>3)?"查看所选目录结果":"查看各盘结果"}</summary>
  {!!skipped.length&&<ul className="simple-results" aria-label="本次未参加的盘符">{skipped.map(r=><li key={r.path}><strong>{r.path}</strong>　未参加：{r.reason}</li>)}</ul>}
  {!!results.length&&<ul className="simple-results">{results.map(r=><li key={r.path}><strong>{r.path}</strong>　{r.state}{r.saved?` · 已保存，新增 ${r.added} 组，更新 ${r.revisited} 组，自动开发项目 ${r.automatic} 组，安装登记匹配 ${r.installed} 组（含配套组件；其中已核独立软件 ${r.independent} 组）${r.portable?"，便携软件（本地声明） "+r.portable+" 组":""}${r.conda?"，独立 Conda 工具 "+r.conda+" 组":""}，归档 ${r.archive} 个（待核或身份未确认 ${r.archiveUnverified} 个），AI 模型 ${r.model} 个（待核或身份未确认 ${r.modelUnverified} 个），资料集合 ${r.resource} 组（待核或身份未确认 ${r.resourceUnverified} 组），整合包 ${r.bundle} 组（待核或身份未确认 ${r.bundleUnverified} 组）`:""}</li>)}</ul>}
  </details>}
 </section>{closeDialog&&createPortal(<div className="ordinary-close-backdrop">
  <div className="ordinary-close-dialog card" ref={closeDialogRef} tabIndex={-1} role="dialog" aria-modal="true" aria-labelledby="ordinary-close-title"
   onKeyDown={e=>{
    if(e.key==="Escape"&&closeDialog==="prompt"){e.preventDefault();void keepWindow();}
    if(e.key==="Tab"){
     const buttons=Array.from(closeDialogRef.current?.querySelectorAll<HTMLElement>("button:not([disabled])")??[]);
     if(!buttons.length){e.preventDefault();return;}const first=buttons[0],last=buttons[buttons.length-1];
     if(e.shiftKey&&document.activeElement===first){e.preventDefault();last.focus();}
     else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first.focus();}
    }
   }}>
   <h2 id="ordinary-close-title">{closeDialog==="waiting"?"正在停止并退出":closeDialog==="error"?"窗口未退出":!busy?"本轮盘点已结束，确定要退出吗？":"盘点正在进行，确定要退出吗？"}</h2>
   {closeDialog==="prompt"&&<>
    <p>{!busy?"本轮盘点已经结束。可以留在窗口查看结果或退出；如果保存或收尾未确认，会先提示。":stopping?"本轮已经请求停止，不能恢复此次读取。你可以留在窗口等待收尾，或在安全完成后退出。":"继续扫描会保留当前进度；停止扫描并退出会等待读取或已开始的保存结束。已确认保存的盘保留，未完成的盘不会被当成完整结果。"}</p>
    <div className="actions"><button type="button" className="primary" onClick={()=>void keepWindow()}>{stopping||!busy?"留在窗口":"继续扫描"}</button><button type="button" onClick={()=>void stopAndExit()}>{!busy?"退出":"停止扫描并退出"}</button></div>
   </>}
   {closeDialog==="waiting"&&<p role="status">正在等待当前盘点和保存安全结束。不会启动其他盘，也不会隐藏窗口后继续扫描。</p>}
   {closeDialog==="error"&&<><p role="alert">{closeError}</p><p>如选择再次退出，程序只会在确认没有后台盘点后关闭，不会把未确认的结果当成已保存。</p><div className="actions"><button className="primary" type="button" onClick={()=>void keepWindow()}>留在窗口</button><button type="button" disabled={busy} onClick={()=>void retrySafeExit()}>核实无活动后退出</button></div></>}
  </div>
 </div>,document.body)}</>;
}
const manualLabels={independent:"独立软件",project:"开发项目",archive:"安装包及归档",model:"AI 模型",resource:"资料与资源",bundle:"整合包",unclassified:"未分类"} as const;
type ManualCategory=keyof typeof manualLabels;
type Category=ManualCategory|"installed"|"component"|"ignored";
const isManualCategory=(value:unknown):value is ManualCategory=>typeof value==="string"&&Object.hasOwn(manualLabels,value);
const categoryLabel=(category:Category)=>category==="ignored"?"已忽略":category==="installed"?"已安装软件（自动）":category==="component"?"配套组件":category==="project"?"开发项目（自动）":manualLabels[category];
type SourceClue={language:string;path:string;historical:boolean;packageName?:string};
type ProjectCheck={category:"project"|"unclassified";historical:boolean;source?:SourceClue;projectLanguage?:string;projectEntry?:string;projectBasis?:string};
type DetailEvidence=
 | {kind:"installation";name:string;publisher:string;version:string}
 | {kind:"project";sources:SourceClue[]}
 | {kind:"bundle";paths:{label:string;path:string}[]}
 | {kind:"resource";marker?:string;config?:string}
 | {kind:"file";format:string|null;sizeBytes:number;model:boolean;basis:string};
type Observation={state:"observed"|"not_seen"|"partial"|"not_covered"|"identity_unconfirmed";firstAt:string|null;lastAt:string|null;rootAt:string|null;rootPartial:boolean|null};
function observationOf(v:unknown):Observation|undefined{
 if(!obj(v)||!["observed","not_seen","partial","not_covered","identity_unconfirmed"].includes(String(v.state))||
    (v.first_observed_at!==null&&typeof v.first_observed_at!=="string")||
    (v.last_observed_at!==null&&typeof v.last_observed_at!=="string")||
    (v.root_last_saved_at!==null&&typeof v.root_last_saved_at!=="string")||
    (v.root_partial!==null&&typeof v.root_partial!=="boolean"))return undefined;
 return {state:v.state as Observation["state"],firstAt:v.first_observed_at as string|null,lastAt:v.last_observed_at as string|null,rootAt:v.root_last_saved_at as string|null,rootPartial:v.root_partial as boolean|null};
}
function observationShort(o?:Observation){
 switch(o?.state){
  case "observed":return (o.firstAt&&o.firstAt===o.lastAt?"本盘最近保存首次观察":"本盘最近保存已观察")+(o.rootPartial?"（该盘有未读取位置）":"");
  case "not_seen":return "本盘最近保存未再次识别";
  case "partial":return "本盘最近保存有读取缺口，未确认此记录";
  case "not_covered":return "本盘最近保存未覆盖该位置";
  default:return "旧记录的磁盘位置仍待核对";
 }
}
function observationStatus(o?:Observation){
 return observationShort(o)+(o?.state==="observed"?"":"（保留历史记录，不代表删除）");
}
function observationTime(v?:string|null){
 if(!v)return "未知";
 const date=new Date(v);return Number.isNaN(date.valueOf())?"未知":date.toLocaleString("zh-CN",{hour12:false});
}
type LaunchChoice={id:string;source:"manual"|"automatic";path:string;cwd:string;customCwd?:string};
function readLaunchChoices(raw:unknown):LaunchChoice[]{
 if(!Array.isArray(raw)||raw.length===0)throw malformed();
 const seen=new Set<string>();
 return raw.map(item=>{
  if(!obj(item)||!exact(item,item.custom_cwd===undefined?["entry_id","source","path","cwd"]:["entry_id","source","path","cwd","custom_cwd"])||
     (item.custom_cwd!==undefined&&(typeof item.custom_cwd!=="string"||!item.custom_cwd))||!digest(item.entry_id)||
     (item.source!=="manual"&&item.source!=="automatic")||typeof item.path!=="string"||typeof item.cwd!=="string"||
     !item.path||!item.cwd||seen.has(item.entry_id as string))throw malformed();
  const id=item.entry_id as string;seen.add(id);
  return {id,source:item.source,path:item.path,cwd:item.cwd,customCwd:item.custom_cwd as string|undefined};
 });
}
type ComponentEdge={revision:number;state:"active"|"conflict";childId:string;childPath:string;childReport:string|null;ownerId:string;ownerPath:string;ownerReport:string|null};
function componentEdge(v:unknown):ComponentEdge{
 if(!obj(v)||!exact(v,["revision","state","child_id","child_path","child_report","owner_id","owner_path","owner_report","basis","execution_verified"])||
    !count(v.revision)||v.revision===0||(v.state!=="active"&&v.state!=="conflict")||
    !digest(v.child_id)||!digest(v.owner_id)||v.child_id===v.owner_id||typeof v.child_path!=="string"||!v.child_path||
    typeof v.owner_path!=="string"||!v.owner_path||(v.child_report!==null&&!digest(v.child_report))||
    (v.owner_report!==null&&!digest(v.owner_report))||v.basis!=="user_confirmed_exclusive_component"||v.execution_verified!==false)throw malformed();
 return {revision:v.revision,state:v.state,childId:v.child_id as string,childPath:v.child_path,childReport:v.child_report as string|null,
   ownerId:v.owner_id as string,ownerPath:v.owner_path,ownerReport:v.owner_report as string|null};
}
type IndependentPin={revision:number;state:"active"|"conflict";reason:string;savedPath:string;currentPath:string|null};
type IndependentPinPast={path:string;category:ManualCategory|null;report:string;entries:string[]};
function readIndependentPins(raw:unknown,id:string):IndependentPin[]{
 if(raw===undefined)return [];
 if(!Array.isArray(raw))throw malformed();
 const seen=new Set<number>();let active=false;
 return raw.map(e=>{
  if(!obj(e)||!exact(e,["revision","state","reason","candidate_id","saved_candidate_id","saved_path","current_path","user_confirmed","category_changed","launch_preference_changed"])||
    !count(e.revision)||!e.revision||seen.has(e.revision)||e.candidate_id!==id||!digest(e.saved_candidate_id)||
    typeof e.saved_path!=="string"||!e.saved_path||e.current_path!==null&&(typeof e.current_path!=="string"||!e.current_path)||
    e.user_confirmed!==true||e.category_changed!==false||e.launch_preference_changed!==false||
    !["identity_changed","ambiguous_identity","not_currently_observed","category_or_visibility_changed","existing_relation","user_confirmed"].includes(String(e.reason))||
    (e.state!=="active"&&e.state!=="conflict")||(e.state==="active"&&(active||e.reason!=="user_confirmed"||!e.current_path))||e.state==="conflict"&&e.reason==="user_confirmed")throw malformed();
  seen.add(e.revision);if(e.state==="active")active=true;
  return {revision:e.revision,state:e.state,reason:String(e.reason),savedPath:e.saved_path,currentPath:e.current_path as string|null};
 });
}
function readIndependentPinHistory(raw:unknown):IndependentPinPast[]{
 if(raw===undefined)return [];
 if(!Array.isArray(raw))throw malformed();
 return raw.map(e=>{
  if(!obj(e)||!digest(e.candidate_id)||typeof e.path!=="string"||!e.path||!digest(e.report_digest)||
   e.manual_category!==null&&!isManualCategory(e.manual_category)||e.launch_choices!==null&&!Array.isArray(e.launch_choices))throw malformed();
  const entries=Array.isArray(e.launch_choices)?e.launch_choices.flatMap(x=>obj(x)&&typeof x.path==="string"?[x.path]:[]):[];
  return {path:e.path,category:e.manual_category as ManualCategory|null,report:e.report_digest as string,entries};
 });
}
const isPinned=(row:DisplayRow)=>row.independentPins?.some(e=>e.state==="active")===true;
type SoftwareMerge={revision:number;state:"active"|"conflict";side:"main"|"member";mainId:string;mainPath:string;mainVersion:string|null;memberId:string;memberPath:string;memberVersion:string|null};
function readSoftwareMerges(raw:unknown,id:string):SoftwareMerge[]{
 if(raw===undefined)return [];
 if(!Array.isArray(raw))throw malformed();
 const seen=new Set<string>();let active=false;
 const version=(v:unknown):v is string|null=>v===null||typeof v==="string"&&v.length>0&&v.length<=256;
 return raw.map(e=>{
  if(!obj(e)||!exact(e,["revision","state","side","main_id","main_path","main_version","member_id","member_path","member_version","user_confirmed","same_product_verified","launch_preference_changed"])||
     !count(e.revision)||!e.revision||seen.has(e.revision+":"+e.side)||!digest(e.main_id)||!digest(e.member_id)||e.main_id===e.member_id||
     typeof e.main_path!=="string"||!e.main_path||typeof e.member_path!=="string"||!e.member_path||!version(e.main_version)||!version(e.member_version)||
     e.user_confirmed!==true||e.same_product_verified!==false||e.launch_preference_changed!==false||
     (e.state!=="active"&&e.state!=="conflict")||(e.side!=="main"&&e.side!=="member")||
     (e.state==="active"&&((e.side==="main"?e.main_id:e.member_id)!==id||active)))throw malformed();
  seen.add(e.revision+":"+e.side);if(e.state==="active")active=true;
  return {revision:e.revision,state:e.state,side:e.side,mainId:e.main_id as string,mainPath:e.main_path,mainVersion:e.main_version,
   memberId:e.member_id as string,memberPath:e.member_path,memberVersion:e.member_version};
 });
}
type ProjectDelivery={revision:number;state:"active"|"conflict";side:"main"|"website";mainId:string;mainPath:string;websiteId:string;websitePath:string};
function projectDeliveries(raw:unknown,id:string):ProjectDelivery[]{
 if(raw===undefined)return [];
 if(!Array.isArray(raw))throw malformed();
 const seen=new Set<string>();let active=false;
 return raw.map(e=>{
  if(!obj(e)||!exact(e,["revision","state","side","main_id","main_path","website_id","website_path","user_confirmed","delivery_verified"])||
     !count(e.revision)||!e.revision||seen.has(e.revision+":"+e.side)||!digest(e.main_id)||!digest(e.website_id)||e.main_id===e.website_id||
     typeof e.main_path!=="string"||!e.main_path||typeof e.website_path!=="string"||!e.website_path||
     e.user_confirmed!==true||e.delivery_verified!==false||(e.state!=="active"&&e.state!=="conflict")||
     (e.side!=="main"&&e.side!=="website")||(e.state==="active"&&((e.side==="main"?e.main_id:e.website_id)!==id||active)))throw malformed();
  seen.add(e.revision+":"+e.side);if(e.state==="active")active=true;
  return {revision:e.revision,state:e.state,side:e.side,mainId:e.main_id as string,mainPath:e.main_path,websiteId:e.website_id as string,websitePath:e.website_path};
 });
}
type ModelLink={revision:number;state:"active"|"conflict";id:string;path:string};
function modelLinks(raw:unknown,side:"consumer"|"resource",id:string):ModelLink[]{
 if(raw===undefined)return [];
 if(!Array.isArray(raw))throw malformed();
 return raw.map(e=>{
  const other=side==="consumer"?"resource":"consumer";
  if(!obj(e)||!count(e.revision)||!e.revision||!digest(e.resource_id)||!digest(e.consumer_id)||e.resource_id===e.consumer_id||
    e.runtime_verified!==false||e.user_confirmed!==true||(e.state!=="active"&&e.state!=="conflict")||
    (e.state==="active"&&e[other+"_id"]!==id))throw malformed();
  const path=e[side+"_path"];
  if(typeof path!=="string"||!path)throw malformed();
  return {revision:e.revision,state:e.state,id:e[side+"_id"] as string,path};
 });
}
type ReferenceInfo={model:boolean;consumer:boolean;consumers:ModelLink[];models:ModelLink[]};
type DisplayRow={id:string;independentPinEligible?:boolean;independentPins?:IndependentPin[];independentPinHistory?:IndependentPinPast[];refs?:ReferenceInfo;softwareMergeEligible?:boolean;softwareMergeVersion?:string|null;softwareMerges?:SoftwareMerge[];projectDeliveryEligible?:boolean;projectDeliveries?:ProjectDelivery[];exclusiveChildEligible?:boolean;exclusiveOwnerEligible?:boolean;exclusiveComponent?:ComponentEdge;exclusiveComponents?:ComponentEdge[];condaTool?:boolean;portableStatement?:boolean;launchChoices?:LaunchChoice[];manualLaunchAvailable?:boolean;manualLaunchEntry?:{path:string;cwd:string};observation?:Observation;manualRecordedAt?:string;manualAdded?:boolean;manualFile?:boolean;automaticMatches?:DisplayRow[];manualIgnored?:boolean;automaticEffective?:ManualCategory;additionalCollection?:{category:ManualCategory;path:string;report:string;observation?:Observation};manualCategory?:ManualCategory;categoryEditable?:boolean;name:string;path:string;drive:string|null;family:string;members:number;category:Category;historical:boolean;projectLanguage?:string;projectEntry?:string;projectBasis?:string;installedBasis?:string;mainEntry?:string;componentReason?:string;componentSource?:string;archiveBasis?:string;aliasPaths?:string[];modelFormat?:string;modelQuantization?:string;crossScopeConflict?:boolean;crossScopeObservations?:{path:string;root:string;aliases:string[];report:string}[];modelVersions?:DisplayRow[];modelGroup?:{architecture:string;sizeLabel:string;baseRepo:string;shape:string;tensorCount:number};detailEvidence?:DetailEvidence};
function sameVolumeIdentity(v:unknown,root:Record<string,unknown>):boolean{
 return obj(v)&&v.volume_id===root.volume_id&&typeof v.file_id==="string"&&!!v.file_id;
}
function pythonWitness(v:unknown,root:Record<string,unknown>,limit:number):boolean {
 return obj(v)&&sameVolumeIdentity(v.identity,root)
   &&count(v.size)&&v.size>0&&v.size<=limit&&digest(v.sha256);
}
function verifiedAutomatic(i:Record<string,unknown>,reports:Map<string,Record<string,unknown>>):ProjectCheck{
 const base={category:"unclassified" as const,historical:false};
 if(i.source_family!=="project_names"||!obj(i.group_evidence)||!obj(i.root_identity))return base;
 const a=i.group_evidence.automatic_classification;
 if(!obj(a)||a.policy!=="python_project_structure_v1"||a.category!=="project"||a.relative_root!==i.relative_group_path||!digest(a.basis_report_digest)||!obj(a.proof))return base;
 const r=reports.get(a.basis_report_digest),p=a.proof;
 if(!r||!identity(r.root_identity,i.root_identity)||!sameVolumeIdentity(p.directory_identity,i.root_identity)||
    !sameVolumeIdentity(p.git_directory_identity,i.root_identity)||
    p.source_text_retained!==false||p.execution_verified!==false||p.git_repository_fully_verified!==false||
    !obj(p.git_head)||p.git_head.path!==".git/HEAD"||p.git_head.structure!=="head_reference_or_detached"||!pythonWitness(p.git_head.witness,i.root_identity,512)||
    !obj(p.readme)||p.readme.path!=="README.md"||!count(p.readme.size)||p.readme.size===0||!sameVolumeIdentity(p.readme.identity,i.root_identity))return base;
 const historical=a.basis_report_digest!==i.last_report_digest;
 if(a.reason==="verified_python_project_metadata"){
  const m=p.manifest;
  if(!obj(m)||m.path!=="pyproject.toml"||m.structure!=="pep621_project"||!pythonWitness(m.witness,i.root_identity,16384)
     ||typeof m.package_name!=="string"||!/^[A-Za-z0-9](?:[A-Za-z0-9._-]{0,126}[A-Za-z0-9])?$/.test(m.package_name))return base;
  return {category:"project",historical,source:{language:"Python",path:m.path,packageName:m.package_name,historical},
    projectBasis:(historical?"上次已核 ":"")+"Python 项目清单 · "+m.path};
 }
 if(a.reason!=="verified_python_source_structure"||
    !obj(p.requirements)||p.requirements.path!=="requirements.txt"||p.requirements.structure!=="direct_dependency_lines"||!pythonWitness(p.requirements.witness,i.root_identity,16384)||
    !obj(p.source_entry)||typeof p.source_entry.path!=="string"||!["main.py","app.py","server.py","web.py"].includes(p.source_entry.path)||
    p.source_entry.structure!=="import_and_function_definition"||!pythonWitness(p.source_entry.witness,i.root_identity,65536))return base;
 return {category:"project",historical,source:{language:"Python",path:p.source_entry.path,historical}};
}
function verifiedRust(i:Record<string,unknown>,reports:Map<string,Record<string,unknown>>):ProjectCheck{
 const base={category:"unclassified" as const,historical:false};
 if(i.source_family!=="project_names"||!obj(i.group_evidence)||!obj(i.root_identity))return base;
 const a=i.group_evidence.automatic_rust_classification,role=i.automatic_rust_role;
 if(!obj(a)||a.policy!=="rust_cargo_package_structure_v1"||a.relative_root!==i.relative_group_path||!digest(a.basis_report_digest))return base;
 const original=reports.get(a.basis_report_digest);
 if(!original||!identity(original.root_identity,i.root_identity))return base;
 if(a.category==="unclassified"){
  const reasons:Record<string,string>={cargo_virtual_workspace:"Cargo 虚拟工作区，成员归属待核",cargo_nested_package_unconfirmed:"发现嵌套 Cargo 清单，归属待核",cargo_target_unconfirmed:"Cargo 本地源码入口未能核实",cargo_manifest_invalid:"Cargo 清单无法核实",cargo_manifest_budget:"Cargo 清单大小超出本次核对范围",cargo_external_workspace_unconfirmed:"外部工作区归属待核",cargo_manifest_unconfirmed:"Cargo 清单无法读取或身份未核实",cargo_ambiguous_context:"Cargo 周边归属存在其他线索，待核",cargo_incomplete_or_embedded:"Cargo 所在目录读取范围不足或归属不明",cargo_probe_budget:"本次未完成 Cargo 结构核对",cargo_directory_unconfirmed:"Cargo 所在目录身份未核实"};
  return typeof a.reason==="string"&&Object.hasOwn(reasons,a.reason)?{...base,historical:a.basis_report_digest!==i.last_report_digest,projectBasis:(a.basis_report_digest!==i.last_report_digest?"上次观察：":"")+reasons[a.reason]}:base;
 }
 if(a.category!=="project"||a.reason!=="verified_rust_cargo_source_root"||!obj(a.proof)||!obj(role)||role.policy!==a.policy||
    role.basis_report_digest!==a.basis_report_digest||role.source_contents_read!==false||role.execution_verified!==false)return base;
 const p=a.proof,m=p.manifest,t=p.source_target;
 if(typeof p.package_name!=="string"||role.package_name!==p.package_name||!obj(m)||!obj(t)||!obj(role.source_target)||
    !identity(t.identity,role.source_target.identity)||role.source_target.relative_path!==t.relative_path||
    !sameVolumeIdentity(p.directory_identity,i.root_identity)||!sameVolumeIdentity(m.identity,i.root_identity)||!sameVolumeIdentity(t.identity,i.root_identity)||
    m.path!=="Cargo.toml"||!digest(m.sha256)||!count(m.size_bytes)||m.size_bytes===0||m.size_bytes>65536||
    !relative(t.relative_path)||t.relative_path==="."||!t.relative_path.endsWith(".rs")||!count(t.size_bytes)||t.size_bytes===0||
    p.source_contents_read!==false||p.manifest_text_retained!==false||p.workspace_members_verified!==false||p.execution_verified!==false)return base;
 const historical=a.basis_report_digest!==i.last_report_digest;
 return {category:"project",historical,projectLanguage:"Rust",
    source:{language:"Rust",packageName:p.package_name,path:t.relative_path,historical},
    projectEntry:t.relative_path,projectBasis:(historical?"上次已核 ":"")+"Rust Cargo 清单与本地源码文件 · "+p.package_name+" · "+t.relative_path+"（未读取源码）"};
}
function verifiedNode(i:Record<string,unknown>,reports:Map<string,Record<string,unknown>>):ProjectCheck{
 const base={category:"unclassified" as const,historical:false};
 if(i.source_family!=="project_names"||!obj(i.group_evidence)||!obj(i.root_identity))return base;
 const a=i.group_evidence.automatic_node_classification,role=i.automatic_node_role;
 if(!obj(a)||a.policy!=="node_package_source_structure_v1"||a.relative_root!==i.relative_group_path||!digest(a.basis_report_digest))return base;
 const original=reports.get(a.basis_report_digest);
 if(!original||!identity(original.root_identity,i.root_identity))return base;
 if(a.category==="unclassified"){
  const reasons:Record<string,string>={node_workspace_unconfirmed:"Node 工作区，成员归属待核",node_nested_package_unconfirmed:"发现嵌套 package.json，归属待核",node_target_unconfirmed:"Node 本地源码入口未能核实",node_manifest_invalid:"package.json 清单无法核实",node_manifest_budget:"package.json 大小超出本次核对范围",node_exports_unconfirmed:"复杂 exports 入口待核",node_metadata_unconfirmed:"Node 项目元数据不足",node_manifest_unconfirmed:"package.json 无法读取或身份未核实",node_ambiguous_context:"Node 周边安装或资源归属不明，待核",node_incomplete_or_embedded:"Node 所在目录读取范围不足或归属不明",node_probe_budget:"本次未完成 Node 结构核对",node_directory_unconfirmed:"Node 所在目录身份未核实"};
  return typeof a.reason==="string"&&Object.hasOwn(reasons,a.reason)?{...base,historical:a.basis_report_digest!==i.last_report_digest,projectBasis:(a.basis_report_digest!==i.last_report_digest?"上次观察：":"")+reasons[a.reason]}:base;
 }
 if(a.category!=="project"||a.reason!=="verified_node_package_source_root"||!obj(a.proof)||!obj(role)||role.policy!==a.policy||
    role.basis_report_digest!==a.basis_report_digest||role.source_contents_read!==false||role.execution_verified!==false)return base;
 const p=a.proof,m=p.manifest,t=p.source_target;
 if(typeof p.package_name!=="string"||role.package_name!==p.package_name||!obj(m)||!obj(t)||!obj(role.source_target)||
    !identity(t.identity,role.source_target.identity)||role.source_target.relative_path!==t.relative_path||
    !sameVolumeIdentity(p.directory_identity,i.root_identity)||!sameVolumeIdentity(m.identity,i.root_identity)||!sameVolumeIdentity(t.identity,i.root_identity)||
    m.path!=="package.json"||!digest(m.sha256)||!count(m.size_bytes)||m.size_bytes===0||m.size_bytes>65536||
    !relative(t.relative_path)||t.relative_path==="."||!count(t.size_bytes)||t.size_bytes===0||
    p.source_contents_read!==false||p.manifest_text_retained!==false||p.execution_verified!==false)return base;
 const historical=a.basis_report_digest!==i.last_report_digest;
 return {category:"project",historical,projectLanguage:"Node/JS/TS",
    source:{language:"Node/JS/TS",packageName:p.package_name,path:t.relative_path,historical},
    projectEntry:t.relative_path,projectBasis:(historical?"上次已核 ":"")+(t.basis==="vite_layout"?"Node/Vite 配置、package.json 与本地源码文件":t.basis==="script_start"||t.basis==="script_dev"?"Node package.json 与静态入口源码":"Node package.json 与本地源码文件")+" · "+p.package_name+" · "+t.relative_path+"（未读取源码）"};
}
function verifiedInstallation(i:Record<string,unknown>,reports:Map<string,Record<string,unknown>>) {
 if(i.source_family!=="software_names"||!obj(i.group_evidence)||!obj(i.root_identity))return;
 const a=i.group_evidence.automatic_installed_classification;
 if(!obj(a)||a.policy!=="windows_installed_directory_v1"||a.category!=="installed"||
    a.reason!=="verified_install_registration_and_directory"||a.relative_root!==i.relative_group_path||
    !digest(a.basis_report_digest)||!obj(a.proof))return;
 const p=a.proof,r=reports.get(a.basis_report_digest);
 const registration=[p.display_name,p.publisher,p.version];
 if(!r||!identity(r.root_identity,i.root_identity)||!obj(p.directory_identity)||!sameVolumeIdentity(p.directory_identity,i.root_identity)
    ||p.directory_identity.file_id===i.root_identity.file_id||
    typeof p.directory_identity.volume_instance!=="string"||!/^[0-9a-f-]{36}$/i.test(p.directory_identity.volume_instance)||
    !Array.isArray(p.registration_digests)||!p.registration_digests.length||!p.registration_digests.every(digest)||
    !registration.every((value):value is string=>typeof value==="string"&&value.length>0&&value.length<=256))return;
 const role=i.automatic_component_role;
 const component=obj(role)&&exact(role,["policy","rule_id","role","reason","source_url","basis_report_digest","owner_verified","execution_verified"])
  &&role.policy==="registered_component_role_v1"&&role.basis_report_digest===a.basis_report_digest
  &&role.owner_verified===false&&role.execution_verified===false
  &&typeof role.rule_id==="string"&&typeof role.role==="string"&&typeof role.reason==="string"&&typeof role.source_url==="string"
  &&[["apple_bonjour","network_discovery_service","网络发现服务","https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/NetServices/Articles/faq.html"],
     ["microsoft_silverlight","browser_plugin","浏览器插件","https://www.microsoft.com/en-us/download/details.aspx?id=3873"],
     ["pawnio_driver","hardware_access_driver","硬件访问驱动","https://pawnio.eu/"],
     ["nvidia_frameview_sdk","verification_sdk","验证测试 SDK","https://developer.nvidia.com/rtx/streamline/get-started"]].some(([id,kind,reason,url])=>role.rule_id===id&&role.role===kind&&role.reason===reason&&role.source_url===url);
 const independentRole=i.automatic_independent_role,independentProof=p.independent_entry;
 const entry=obj(independentProof)?independentProof.entry:undefined,appPaths=obj(independentProof)?independentProof.app_paths:undefined;
 const independent=!component&&obj(independentRole)&&exact(independentRole,["policy","basis_report_digest","entry_basename","entry_identity","owner_verified","execution_verified"])&&
  independentRole.policy==="installed_literal_app_paths_entry_v1"&&independentRole.basis_report_digest===a.basis_report_digest&&independentRole.owner_verified===false&&independentRole.execution_verified===false&&
  obj(independentProof)&&independentProof.policy===independentRole.policy&&independentProof.execution_verified===false&&independentProof.owner_verified===false&&
  obj(entry)&&entry.execution_verified===false&&entry.basename===independentRole.entry_basename&&typeof entry.basename==="string"&&!entry.basename.includes("/")&&!entry.basename.includes("\\")&&
  identity(entry.file_identity,independentRole.entry_identity)&&sameVolumeIdentity(entry.file_identity,i.root_identity)&&identity(entry.directory_identity,p.directory_identity)&&
  obj(entry.pe)&&(entry.pe.subsystem===2||entry.pe.subsystem===3)&&entry.pe.bytes_checked===158&&
  obj(appPaths)&&appPaths.policy==="literal_app_paths_four_views_v1"&&appPaths.exact_target===true&&appPaths.physical_match===true&&appPaths.scope_conflict===false;
 const [name,publisher,version]=registration;
 return {category:component?"component" as const:independent?"independent" as const:"installed" as const,historical:a.basis_report_digest!==i.last_report_digest,
    detailEvidence:{kind:"installation" as const,name,publisher,version},
    ...(independent?{mainEntry:entry.basename as string}:{}),
    ...(component?{componentReason:role.reason as string,componentSource:role.source_url as string}:{}),
    installedBasis:`${p.display_name} · ${p.publisher} · ${p.version}`};
}
// A local statement is not installation registration or a launch authorization.
function verifiedPortable(row:Record<string,unknown>,reports:Map<string,Record<string,unknown>>){
 const alias=row.portable_scope_source;
 if(alias!==undefined&&(!obj(alias)||!Array.isArray(row.other_scope_observations)||!row.other_scope_observations.some(o=>obj(o)&&o.candidate_id===alias.provisional_id&&o.report_digest===alias.last_report_digest)))return;
 const i=obj(alias)?alias:row;
 if(i.source_family!=="software_names"||!obj(i.group_evidence)||!obj(i.automatic_portable_role))return;
 const a=i.group_evidence.automatic_portable_classification,role=i.automatic_portable_role;
 if(!obj(a)||!obj(a.proof)||a.policy!=="ordinary_portable_local_statement_v1"||role.policy!==a.policy||
    typeof role.historical!=="boolean"||role.historical!==(a.basis_report_digest!==i.last_report_digest)||role.basis_report_digest!==a.basis_report_digest||
    a.relative_root!==i.relative_group_path||a.kind!=="app"||a.delivery_form!=="portable"||a.primary_purpose!=="application"||
    a.source_declaration_state!=="local_statement"||role.category!=="independent"||role.delivery_form!=="portable"||
    role.source_declaration_state!=="local_statement"||role.publisher_authenticated!==false||role.execution_verified!==false||
    typeof a.basis_report_digest!=="string")return;
 const p=a.proof,e=p.entry,r=reports.get(a.basis_report_digest);
 if(!r||!identity(r.root_identity,i.root_identity)||p.fact!=="portable_official"||p.publisher_authenticated!==false||
    p.execution_verified!==false||!sameVolumeIdentity(p.directory_identity,i.root_identity as Record<string,unknown>)||
    !obj(e)||!obj(e.stamp)||!sameVolumeIdentity(e.stamp.identity,i.root_identity as Record<string,unknown>)||
    !obj(e.pe)||e.pe.bytes_checked!==158||!(e.pe.subsystem===2||e.pe.subsystem===3)||
    typeof e.basename!=="string"||e.basename!==role.entry_basename||!relative(e.basename)||e.basename.includes("/")||
    typeof p.document!=="string"||!relative(p.document)||p.document.includes("/")||role.document!==p.document||
    !Array.isArray(p.documents)||!p.documents.some(d=>obj(d)&&d.name===p.document&&digest(d.sha256)))return;
 const historical=role.historical||row.portable_scope_historical===true;
 return {category:"independent" as const,historical,portableStatement:true,
         archiveBasis:(historical?"上次来源声明（本轮未重新核实） · ":"")+"本地说明 "+p.document+" 声明为官方便携版；对应入口 "+e.basename+"（文件头已核对，未验证发布方或运行）"};
}
function relative(v:unknown):v is string{return typeof v==="string"&&(v==="."||v.length>0&&!v.includes("\\")&&!v.includes(":")&&v.split("/").every(p=>p!==""&&p!=="."&&p!==".."));}
type LibraryListing={rows:DisplayRow[];drives:string[];revision:number};
// Read the recorded drive from the catalog report's absolute Windows root.
function savedDrive(root:string):string|null{
 return /^(?:\\\\\?\\)?([a-z]):[\\/]/i.exec(root)?.[1].toUpperCase()??null;
}
function displayRows(value:Json):LibraryListing{
 if(!obj(value)||!exact(value,["items","reports","global_revision",...(Object.hasOwn(value,"model_variant_groups")?["model_variant_groups"]:[])])||!Array.isArray(value.items)||!Array.isArray(value.reports)||!count(value.global_revision))throw malformed();
 const reports=new Map<string,Record<string,unknown>&{root_path:string;drive:string|null}>();
 const drives=new Set<string>();
 for(const r of value.reports){
  if(!obj(r)||!digest(r.report_digest)||reports.has(r.report_digest)||typeof r.root_path!=="string"||!r.root_path.length||!identity(r.root_identity,r.root_identity))throw malformed();
  const drive=savedDrive(r.root_path);
  if(drive)drives.add(drive);
  reports.set(r.report_digest,{...r,root_path:r.root_path,drive});
 }
 const ids=new Set<string>(),rows:DisplayRow[]=[];
 const observations=new Map<string,Observation>();
 const references=new Map<string,ReferenceInfo>();
 const deliveries=new Map<string,Pick<DisplayRow,"projectDeliveryEligible"|"projectDeliveries">>();
 const independentPins=new Map<string,Pick<DisplayRow,"independentPinEligible"|"independentPins"|"independentPinHistory">>();
 const softwareMerges=new Map<string,Pick<DisplayRow,"softwareMergeEligible"|"softwareMergeVersion"|"softwareMerges">>();
 const exclusive=new Map<string,Pick<DisplayRow,"exclusiveChildEligible"|"exclusiveOwnerEligible"|"exclusiveComponent"|"exclusiveComponents">>();
 const launchChoices=new Map<string,Pick<DisplayRow,"manualLaunchAvailable"|"manualLaunchEntry"|"launchChoices">>();
 const otherScopes=new Map<string,Pick<DisplayRow,"crossScopeConflict"|"crossScopeObservations">>();
 const manual=new Map<string,{manualIgnored?:boolean;automaticEffective?:ManualCategory;manualCategory?:ManualCategory;categoryEditable?:boolean;additionalCollection?:DisplayRow["additionalCollection"]}>();
 for(const i of value.items){
   if(obj(i)&&typeof i.provisional_id==="string"){
    if(i.independent_pin_eligible!==undefined&&i.independent_pin_eligible!==true)throw malformed();
    independentPins.set(i.provisional_id,{independentPinEligible:i.independent_pin_eligible===true,independentPins:readIndependentPins(i.independent_pins,i.provisional_id),independentPinHistory:readIndependentPinHistory(i.independent_pin_prior_names)});
    if(i.software_merge_eligible!==undefined&&i.software_merge_eligible!==true||i.software_merge_version!==undefined&&i.software_merge_version!==null&&(typeof i.software_merge_version!=="string"||!i.software_merge_version||i.software_merge_version.length>256))throw malformed();
    softwareMerges.set(i.provisional_id,{softwareMergeEligible:i.software_merge_eligible===true,softwareMergeVersion:i.software_merge_version as string|null|undefined,softwareMerges:readSoftwareMerges(i.software_merges,i.provisional_id)});
    if(i.project_delivery_eligible!==undefined&&i.project_delivery_eligible!==true)throw malformed();
    deliveries.set(i.provisional_id,{projectDeliveryEligible:i.project_delivery_eligible===true,projectDeliveries:projectDeliveries(i.project_deliveries,i.provisional_id)});
    references.set(i.provisional_id,{model:i.model_reference_eligible===true,consumer:i.model_consumer_eligible===true,
     consumers:modelLinks(i.model_consumers,"consumer",i.provisional_id),models:modelLinks(i.referenced_models,"resource",i.provisional_id)});
    if(i.exclusive_child_eligible!==undefined||i.exclusive_owner_eligible!==undefined||i.exclusive_component!==undefined||i.exclusive_components!==undefined){
     if((i.exclusive_child_eligible!==undefined&&i.exclusive_child_eligible!==true)||(i.exclusive_owner_eligible!==undefined&&i.exclusive_owner_eligible!==true)||
        (i.exclusive_components!==undefined&&!Array.isArray(i.exclusive_components)))throw malformed();
     const attached=i.exclusive_component===undefined?undefined:componentEdge(i.exclusive_component);
     const children=Array.isArray(i.exclusive_components)?i.exclusive_components.map(componentEdge):undefined;
     if(attached?.state==="active"&&attached.childId!==i.provisional_id||children?.some(e=>e.state==="active"&&e.ownerId!==i.provisional_id))throw malformed();
     exclusive.set(i.provisional_id,{exclusiveChildEligible:i.exclusive_child_eligible===true,exclusiveOwnerEligible:i.exclusive_owner_eligible===true,exclusiveComponent:attached,exclusiveComponents:children});
    }
    if(i.other_scope_observations!==undefined){
     if(!Array.isArray(i.other_scope_observations)||i.cross_scope_conflict!==undefined&&i.cross_scope_conflict!==true)throw malformed();
     const refs=i.other_scope_observations.map(v=>{
      if(!obj(v)||!digest(v.candidate_id)||typeof v.path!=="string"||typeof v.root_path!=="string"||
         !digest(v.report_digest)||!Array.isArray(v.aliases)||!v.aliases.every(a=>typeof a==="string"))throw malformed();
      return {path:v.path,root:v.root_path,aliases:v.aliases as string[],report:v.report_digest};
     });
     otherScopes.set(i.provisional_id,{crossScopeConflict:i.cross_scope_conflict===true,crossScopeObservations:refs});
    }
    const entry=i.manual_launch_entry;
   if(i.manual_launch_available===true||i.launch_choices!==undefined){
    if(entry!==undefined&&(!obj(entry)||typeof entry.path!=="string"||typeof entry.cwd!=="string"))throw malformed();
    launchChoices.set(i.provisional_id,{manualLaunchAvailable:i.manual_launch_available===true,
     launchChoices:i.launch_choices===undefined?undefined:readLaunchChoices(i.launch_choices),...(obj(entry)?{manualLaunchEntry:{path:entry.path as string,cwd:entry.cwd as string}}:{})});
   }
   const observation=observationOf(i.normal_observation);if(observation)observations.set(i.provisional_id,observation);
   if(i.manual_category!==undefined&&!isManualCategory(i.manual_category))throw malformed();
   if(i.manual_ignored!==undefined&&typeof i.manual_ignored!=="boolean")throw malformed();
   const collection=i.manual_category_current_collection;
   const additionalCollection=obj(collection)&&collection.root_identity&&
      (collection.category==="independent"||collection.category==="resource"||collection.category==="bundle"||collection.category==="unclassified")&&
      typeof collection.relative_group_path==="string"&&digest(collection.last_report_digest)?
      {category:collection.category as ManualCategory,path:collection.relative_group_path,report:collection.last_report_digest,observation:observationOf(collection.normal_observation)}:undefined;
   const automaticEffective=additionalCollection&&isManualCategory(i.normal_effective_collection_category)&&
      i.normal_effective_collection_category===additionalCollection.category?i.normal_effective_collection_category:undefined;
   manual.set(i.provisional_id,{manualIgnored:i.manual_ignored,automaticEffective,manualCategory:i.manual_category,categoryEditable:i.manual_category_available===true,additionalCollection});
  }
  if(obj(i)&&i.source_family==="manual_items"){
   if(!digest(i.provisional_id)||ids.has(i.provisional_id)||typeof i.manual_name!=="string"||!i.manual_name||
      typeof i.manual_path!=="string"||!savedDrive(i.manual_path)||typeof i.manual_is_file!=="boolean"||
      !isManualCategory(i.manual_category)||i.category!=="unclassified"||i.manual_category_available!==true)throw malformed();
   const auto=i.manual_automatic_matches;
   if(auto!==undefined&&(!Array.isArray(auto)||auto.some(x=>!obj(x)||x.source_family==="manual_items")))throw malformed();
   const automaticMatches=Array.isArray(auto)?displayRows({items:auto as Json[],reports:value.reports as Json[],global_revision:value.global_revision}).rows:[];
   ids.add(i.provisional_id);
   const drive=savedDrive(i.manual_path);if(drive)drives.add(drive);
   rows.push({id:i.provisional_id,manualAdded:true,manualFile:i.manual_is_file,manualRecordedAt:typeof i.manual_created_at==="string"?i.manual_created_at:undefined,name:i.manual_name,path:i.manual_path.replaceAll("\\","/"),
     drive,family:"人工补录",members:1,category:"unclassified",historical:false,manualCategory:i.manual_category,
     categoryEditable:true,manualIgnored:i.manual_ignored===true,automaticMatches});
   continue;
  }
  if(obj(i)&&i.source_family==="bundle_collections"){
   const r=typeof i.last_report_digest==="string"?reports.get(i.last_report_digest):undefined;
   const e=i.bundle_evidence,p=obj(e)?e.proof:undefined;
   const files=obj(p)&&Array.isArray(p.conda_files)?p.conda_files:[];
   const conda=obj(p)&&p.status==="independent"&&p.reason==="conda_base_tool_v1"&&obj(i.root_identity)&&
      files.length===5&&["_conda.exe","python.exe","Scripts/conda.exe","condabin/conda.bat","conda-meta/history"].every((path,n)=>{
       const f=files[n];
       return obj(f)&&f.relative_path===path&&sameVolumeIdentity(f.identity,i.root_identity as Record<string,unknown>)&&
         count(f.size_bytes)&&f.size_bytes>0&&(n>=3||(obj(f.pe)&&f.pe.bytes_checked===158&&(f.pe.subsystem===2||f.pe.subsystem===3)));
      });
   const verified=obj(p)&&p.status==="verified"&&p.reason==="ai_python_bundle_structure_v1";
   const pending=obj(p)&&p.status==="pending"&&["ai_bundle_static_binding_unconfirmed","ai_bundle_resource_unconfirmed"].includes(String(p.reason));
   if(!digest(i.provisional_id)||ids.has(i.provisional_id)||!((conda&&i.category==="independent")||(verified&&i.category==="bundle")||(pending&&i.category==="unclassified"))||
       !relative(i.relative_group_path)||!r||!identity(r.root_identity,i.root_identity)||!obj(i.root_identity)||
       !obj(e)||e.relative_root!==i.relative_group_path||!obj(p)||!sameVolumeIdentity(p.directory_identity,i.root_identity)||
       p.launcher_text_retained!==false||p.resource_contents_read!==false||p.execution_verified!==false||
       (verified&&![p.launcher,p.runtime,p.application,p.resource].every(v=>obj(v)&&relative(v.relative_path)&&sameVolumeIdentity(v.identity,i.root_identity as Record<string,unknown>))))throw malformed();
   ids.add(i.provisional_id);
   const root=r.root_path,rel=i.relative_group_path;
   if(conda){
    rows.push({id:i.provisional_id,name:rel.split("/").at(-1)!,path:root.replace(/[\\/]$/,"")+"/"+rel,drive:r.drive,
       family:"Conda 环境管理工具",members:1,category:"independent",condaTool:true,historical:false,
       archiveBasis:"同一目录核对了 _conda.exe、Scripts/conda.exe、python.exe 文件头及 condabin/conda.bat、conda-meta/history 文件信息，未执行。"});
    continue;
   }
   const references=[["启动脚本引用",p.launcher],["本地运行组件",p.runtime],["应用源码",p.application],["模型资源",p.resource]] as const;
   const paths=verified?references.flatMap(([label,ref])=>obj(ref)&&relative(ref.relative_path)&&ref.relative_path!=="."?[{label,path:ref.relative_path}]:[]):[];
   rows.push({id:i.provisional_id,name:rel==="."?root:rel.split("/").at(-1)!,path:rel==="."?root:root.replace(/[\\/]$/,"")+"/"+rel,drive:r.drive,
      family:"AI 整合包",members:1,category:verified?"bundle":"unclassified",historical:false,
      detailEvidence:{kind:"bundle",paths},
      archiveBasis:verified?"本地启动脚本引用、Python 运行组件、应用与模型资源；未执行":p.reason==="ai_bundle_resource_unconfirmed"?"已有本地启动结构，整合资源线索不足":"启动脚本与本地运行结构未能核对"});
   continue;
  }
  if(obj(i)&&i.source_family==="resource_collections"){
   const r=typeof i.last_report_digest==="string"?reports.get(i.last_report_digest):undefined;
   const e=i.resource_evidence,p=obj(e)?e.proof:undefined;
   const verified=obj(p)&&p.status==="verified"&&p.reason==="obsidian_vault_structure_v1";
   const pending=obj(p)&&p.status==="pending"&&["obsidian_marker_unconfirmed","obsidian_config_unconfirmed","obsidian_note_unconfirmed"].includes(String(p.reason));
   if(!digest(i.provisional_id)||ids.has(i.provisional_id)||!((verified&&i.category==="resource")||(pending&&i.category==="unclassified"))||
       !relative(i.relative_group_path)||!r||!identity(r.root_identity,i.root_identity)||!obj(i.root_identity)||
       !obj(e)||e.relative_root!==i.relative_group_path||!obj(p)||!sameVolumeIdentity(p.directory_identity,i.root_identity)||p.contents_read!==false||
       (verified&&![p.marker_identity,p.config_identity,p.note_identity].every(value=>sameVolumeIdentity(value,i.root_identity as Record<string,unknown>))))throw malformed();
   ids.add(i.provisional_id);
   const root=r.root_path,rel=i.relative_group_path;
   const marker=verified&&typeof p.marker_name==="string"&&p.marker_name.toLowerCase()===".obsidian"?p.marker_name:undefined;
   const config=verified&&marker&&typeof p.config_name==="string"&&["app.json","appearance.json","core-plugins.json","workspace.json"].includes(p.config_name)?marker+"/"+p.config_name:undefined;
   rows.push({id:i.provisional_id,name:rel==="."?root:rel.split("/").at(-1)!,path:rel==="."?root:root.replace(/[\\/]$/,"")+"/"+rel,drive:r.drive,
      family:"Obsidian 资料集合",members:1,category:verified?"resource":"unclassified",historical:false,
      detailEvidence:{kind:"resource",marker,config},
      archiveBasis:verified?"Obsidian 配置名称与 Markdown 笔记结构；未读取正文":p.reason==="obsidian_marker_unconfirmed"?"Obsidian 配置目录未能核对":p.reason==="obsidian_config_unconfirmed"?"Obsidian 配置文件线索不足":"本次浅查未确认笔记结构"});
   continue;
  }
  if(obj(i)&&(i.source_family==="archive_files"||i.source_family==="model_files")){
   const model=i.source_family==="model_files";
   const r=typeof i.last_report_digest==="string"?reports.get(i.last_report_digest):undefined;
   const e=i.file_evidence,p=obj(e)?e.proof:undefined;
   const zip=obj(p)&&p.status==="verified"&&p.format==="zip"&&p.reason==="zip_header_and_directory_bounds_v1";
   const msi=obj(p)&&p.status==="verified"&&p.format==="msi"&&p.reason==="msi_installer_database_structure_v1";
   const gguf=obj(p)&&p.status==="verified"&&p.format==="gguf"&&p.reason==="gguf_model_structure_v1";
   const safetensors=obj(p)&&p.status==="verified"&&p.format==="safetensors"&&p.reason==="safetensors_model_header_v1";
   const verified=model?gguf||safetensors:zip||msi;
   const pending=obj(p)&&p.status==="pending"&&p.format==="unknown"&&
        (p.reason==="content_unavailable"||(model
     ?["gguf_structure_unconfirmed","gguf_structure_unsupported","gguf_metadata_budget","safetensors_structure_unconfirmed","safetensors_structure_unsupported","safetensors_metadata_budget"]
     :["zip_structure_unconfirmed","zip_structure_unsupported","msi_database_unconfirmed","msi_metadata_budget"]
    ).some(reason=>reason===p.reason));
   if(!digest(i.provisional_id)||ids.has(i.provisional_id)||!((verified&&i.category===(model?"model":"archive"))||(pending&&i.category==="unclassified"))||!relative(i.relative_file_path)||i.relative_file_path==="."||
      !r||!identity(r.root_identity,i.root_identity)||!obj(e)||e.relative_path!==i.relative_file_path||!obj(p)||!count(p.size_bytes)||!obj(i.root_identity)||!sameVolumeIdentity(p.file_identity,i.root_identity)||
      p.payload_verified!==false||p.installer_verified!==false||!Array.isArray(e.aliases)||!e.aliases.length)throw malformed();
   ids.add(i.provisional_id);
   const format=gguf?"GGUF":safetensors?"Safetensors":msi?"MSI":zip?"ZIP":null;
   const fileBasis=model?(gguf?"GGUF 模型结构线索":safetensors?"Safetensors 模型头结构线索":p.reason==="safetensors_metadata_budget"?"Safetensors 元数据超出核对限额":p.reason==="safetensors_structure_unsupported"?"此 Safetensors 结构超出本次支持范围":p.reason==="safetensors_structure_unconfirmed"?"Safetensors 模型结构未能核实":p.reason==="content_unavailable"?"文件内容无法读取":p.reason==="gguf_metadata_budget"?"GGUF 元数据超出核对限额":p.reason==="gguf_structure_unsupported"?"此 GGUF 结构超出本次支持范围":"GGUF 模型结构未能核实")
      :(msi?"Windows MSI 安装包数据库结构":zip?"ZIP 容器结构线索":p.reason==="content_unavailable"?"文件内容无法读取，格式待核":p.reason==="msi_metadata_budget"?"MSI 元数据超出本次核对限额，格式待核":p.reason==="msi_database_unconfirmed"?"MSI 安装数据库未能核实，格式待核":p.reason==="zip_structure_unsupported"?"超出本次支持范围，格式待核":"ZIP 结构未能核实，格式待核");
   const archiveLimitation=model?"":" · "+(msi?"载荷、可信度与可安装性未验证":"内容、用途与是否安装器未确认");
   const path=r.root_path.replace(/[\\/]$/,"")+"/"+i.relative_file_path;
    const quantization=gguf&&obj(p.gguf_identity)&&typeof p.gguf_identity.quantization==="string"?p.gguf_identity.quantization:undefined;
   rows.push({id:i.provisional_id,name:i.relative_file_path.split("/").at(-1)!,path,drive:r.drive,family:model?(safetensors?"Safetensors 模型文件":gguf?"GGUF 模型文件":"模型文件"):"归档文件",members:e.aliases.length,category:verified?(model?"model":"archive"):"unclassified",historical:false,
       modelFormat:safetensors?"Safetensors":gguf?"GGUF":undefined,modelQuantization:quantization,
       aliasPaths:model?e.aliases.flatMap(alias=>obj(alias)&&relative(alias.relative_path)?[r.root_path.replace(/[\\/]$/,"")+"/"+alias.relative_path]:[]):undefined,
       detailEvidence:{kind:"file",format,sizeBytes:p.size_bytes,model,basis:fileBasis+archiveLimitation},
       archiveBasis:fileBasis+" · "+p.size_bytes.toLocaleString("zh-CN")+" 字节"+archiveLimitation});
   continue;
  }
  if(!obj(i)||!digest(i.provisional_id)||ids.has(i.provisional_id)||!digest(i.last_report_digest)||i.category!=="unclassified"||!relative(i.relative_group_path)
     ||(i.source_family!=="project_names"&&i.source_family!=="software_names")||!obj(i.group_evidence)||!obj(i.group_evidence.group)
     ||i.group_evidence.group.relative_root!==i.relative_group_path||!Array.isArray(i.group_evidence.observed_members)||!i.group_evidence.observed_members.length)throw malformed();
  const r=reports.get(i.last_report_digest);
  if(!r||!identity(r.root_identity,i.root_identity))throw malformed();
  ids.add(i.provisional_id);
  const root=r.root_path,rel=i.relative_group_path;
  const path=rel==="."?root:root.replace(/[\\/]$/,"")+"/"+rel;
  const python=verifiedAutomatic(i,reports);
  const rust=verifiedRust(i,reports),node=verifiedNode(i,reports);
  const rustOk=rust.category==="project",nodeOk=node.category==="project",pythonOk=python.category==="project";
  const langs=[...(pythonOk?["Python"]:[]),...(rustOk?["Rust"]:[]),...(nodeOk?["Node/JS/TS"]:[])];
  const sources=[python.source,rust.source,node.source].filter(source=>source!==undefined);
  const evidence=[...(pythonOk?[python.projectBasis??(python.historical?"上次已核 Python 结构":"Python 源码与依赖结构已验证")]:[]),...(rustOk?[rust.projectBasis]:[]),...(nodeOk?[node.projectBasis]:[])];
  const projectProof=langs.length?{category:"project" as const,historical:(pythonOk&&python.historical)||(rustOk&&rust.historical)||(nodeOk&&node.historical),
      detailEvidence:{kind:"project" as const,sources},
      projectLanguage:langs.join(" / "),projectEntry:[rustOk?rust.projectEntry:"",nodeOk?node.projectEntry:""].filter(Boolean).join(" "),
      projectBasis:evidence.join("；另有 ")}:node.projectBasis?node:rust;
  rows.push({id:i.provisional_id,name:python.source?.packageName??(rel==="."?root:rel.split("/").at(-1)!),path,drive:r.drive,family:i.source_family==="project_names"?"项目名称线索":"运行软件名称线索",members:i.group_evidence.observed_members.length,...(verifiedInstallation(i,reports)??verifiedPortable(i,reports)??(i.portable_scope_not_confirmed===true?{...projectProof,archiveBasis:i.portable_scope_historical===true?"另一范围上次有效复查未确认便携来源，之后未重核。":"另一范围最新复查未确认便携来源。"}:i.group_evidence.portable_observation==="unavailable"?{...projectProof,archiveBasis:"本轮本地来源或入口未完整核对，暂不确认便携类别。"}:projectProof))});
 }
 const physical=rows.map(row=>{
    const observation=observations.get(row.id);
    const staleObservation=!row.manualAdded&&observation?.state!=="observed";
    const historical=row.historical||staleObservation;
    const detailEvidence=row.detailEvidence?.kind==="project"?{...row.detailEvidence,sources:row.detailEvidence.sources.map(source=>({...source,historical:source.historical||staleObservation}))}:row.detailEvidence;
     const scopes=otherScopes.get(row.id);
     const supplemental=scopes?{...scopes,aliasPaths:[...new Set([...(row.aliasPaths??[]),...(scopes.crossScopeObservations??[]).flatMap(ref=>[ref.path,...ref.aliases])])]}:{};
     return {...row,...manual.get(row.id),...launchChoices.get(row.id),...exclusive.get(row.id),...deliveries.get(row.id),...softwareMerges.get(row.id),...independentPins.get(row.id),refs:references.get(row.id),...supplemental,observation,historical,detailEvidence};
  });
 const groupRows:DisplayRow[]=[],grouped=new Set<string>();
 const physicalById=new Map(physical.map(row=>[row.id,row]));
 for(const row of physical)for(const edge of row.softwareMerges??[]){
  if(edge.state!=="active")continue;
  const peer=physicalById.get(edge.side==="main"?edge.memberId:edge.mainId);
  if(!peer?.softwareMerges?.some(e=>e.state==="active"&&e.side!==edge.side&&e.revision===edge.revision&&e.mainId===edge.mainId&&e.memberId===edge.memberId&&e.mainPath===edge.mainPath&&e.memberPath===edge.memberPath&&e.mainVersion===edge.mainVersion&&e.memberVersion===edge.memberVersion))throw malformed();
 }
 for(const row of physical)for(const edge of row.projectDeliveries??[]){
  if(edge.state!=="active")continue;
  const peer=physicalById.get(edge.side==="main"?edge.websiteId:edge.mainId);
  if(!peer?.projectDeliveries?.some(e=>e.state==="active"&&e.side!==edge.side&&e.revision===edge.revision&&e.mainId===edge.mainId&&e.websiteId===edge.websiteId&&e.mainPath===edge.mainPath&&e.websitePath===edge.websitePath))throw malformed();
 }
 if(value.model_variant_groups!==undefined){
  if(!Array.isArray(value.model_variant_groups))throw malformed();
  for(const g of value.model_variant_groups){
   if(!obj(g)||!digest(g.group_id)||ids.has(g.group_id)||typeof g.name!=="string"||!g.name||
      typeof g.architecture!=="string"||typeof g.size_label!=="string"||typeof g.base_repo!=="string"||
      !digest(g.shape_sha256)||!count(g.tensor_count)||!Array.isArray(g.members)||g.members.length<2)throw malformed();
   ids.add(g.group_id);
   const members:DisplayRow[]=[],quants=new Set<string>();
   for(const m of g.members){
    if(!obj(m)||!digest(m.candidate_id)||typeof m.quantization!=="string"||quants.has(m.quantization)||grouped.has(m.candidate_id))throw malformed();
    const row=physicalById.get(m.candidate_id);
    if(!row||row.category!=="model"||row.manualCategory||row.manualIgnored||row.modelFormat!=="GGUF"||
       row.modelQuantization!==m.quantization||row.drive!== (members[0]?.drive??row.drive))throw malformed();
    grouped.add(row.id);quants.add(m.quantization);members.push(row);
   }
   groupRows.push({id:g.group_id,name:g.name,path:members.length+" 个量化版本",drive:members[0].drive,
    family:"GGUF 多量化版本",members:members.length,category:"model",historical:members.some(m=>m.historical),
    modelFormat:"GGUF",modelVersions:members,modelGroup:{architecture:g.architecture,sizeLabel:g.size_label,
      baseRepo:g.base_repo,shape:g.shape_sha256,tensorCount:g.tensor_count},
    aliasPaths:members.flatMap(m=>[m.path,...(m.aliasPaths??[])]),
    archiveBasis:"模型标识、来源、架构、规模与张量名称及维度一致；量化类型不同（未读取权重）"});
  }
 }
 return {rows:[...physical.filter(row=>!grouped.has(row.id)),...groupRows],drives:[...drives].sort(),revision:value.global_revision};
}
function CandidateFacts({row,label,basis}:{row:DisplayRow;label:string;basis:string}){
 const evidence=row.detailEvidence;
 const file=evidence?.kind==="file"?evidence:undefined;
 const registration=evidence?.kind==="installation"?evidence:undefined;
 const pending=row.category==="unclassified";
 const status=row.manualAdded?"人工添加（登记时核对过对象位置，当前状态未自动验证）":
    row.observation?.state!=="observed"?observationStatus(row.observation):
    (pending?"待核":row.historical?"含以前保存的识别证据":"已核对")+"（"+observationShort(row.observation)+"）";
 const detailBasis=file?.basis??(registration?"安装登记与保存的目录位置已核对；运行未验证。":
   pending&&!row.archiveBasis&&!row.projectBasis?"现有名称线索不足以核实类别。":basis);
 const size=file?(file.sizeBytes===0?"空文件（已记录的单文件长度）":
   file.sizeBytes.toLocaleString("zh-CN")+" 字节（"+(row.observation?.state==="observed"?"单文件长度":"上次记录的单文件长度")+"）"):"未知";
 const facts:[string,string][]=[
  ["类别",label],["盘符",row.drive?row.drive+":":"未知"],["位置",row.path],
  ["版本",registration?registration.version+(row.historical?"（保存的安装登记声明）":"（安装登记声明）"):"未知"],["大小",size],
  ["用途","未知"],["归属",row.exclusiveComponent?.state==="active"?"人工确认专属配套 · "+row.exclusiveComponent.ownerPath:row.exclusiveComponent?"旧归属待核（仍保留历史，未隐藏对象）":"未知"],["核对状态",status],
  ];
 if(!row.manualAdded)facts.push(["首次观察",observationTime(row.observation?.firstAt)],["本记录最后观察",observationTime(row.observation?.lastAt)],["本盘最近保存",observationTime(row.observation?.rootAt)]);
 if(row.manualAdded){
  facts.push(["人工登记时间",observationTime(row.manualRecordedAt)]);
  facts.push(["来源",row.manualFile?"人工添加 · 本机文件":"人工添加 · 本机目录"],["自动核实","人工记录不代表格式、版本、用途或启动能力已验证。"]);
  for(const [index,auto] of (row.automaticMatches??[]).entries()){
   const lead=auto.archiveBasis??auto.projectBasis??auto.installedBasis??auto.family;
   facts.push(["后来自动识别 "+(index+1),categoryLabel(auto.category)+" · "+auto.path],
     ["后来识别观察状态 "+(index+1),observationStatus(auto.observation)+" · "+observationTime(auto.observation?.lastAt)],
    ["后来识别证据 "+(index+1),lead+(auto.mainEntry?" · 入口线索 "+auto.mainEntry+"（未执行）":"")+(auto.componentReason?" · "+auto.componentReason:"")]);
  }
 }
  if(row.crossScopeConflict)facts.push(["跨范围核对","同一物理对象的范围证据或人工记录有冲突，暂分别保留，请核对。"]);
  for(const [index,ref] of (row.crossScopeObservations??[]).entries()){
   facts.push(["其他范围观察 "+(index+1),ref.path],["观察范围 "+(index+1),ref.root]);
   for(const [n,alias] of ref.aliases.entries())if(alias!==ref.path)facts.push(["其他文件路径 "+(index+1)+"."+n,alias]);
  }
  if(row.manualIgnored)facts.push(["显示状态","已忽略（仅从普通项目库隐藏，可恢复；文件和识别证据未删除）"]);
 if(row.manualCategory){
  if(!row.manualAdded)facts.push(["原自动分类",categoryLabel(row.category)]);
  facts.push(["人工分类说明","仅由用户指定类别，不代表其结构、归属或运行已验证。"]);
 }
 if(row.automaticEffective)facts.push([row.additionalCollection?.observation?.state==="observed"?"当前自动分类":"保存的自动分类",categoryLabel(row.automaticEffective)]);
 if(row.additionalCollection)facts.push([row.additionalCollection.observation?.state==="observed"?"新增自动核对":"保存的集合证据",categoryLabel(row.additionalCollection.category)+"（同一物理目录）"],
   ["集合证据观察状态",observationStatus(row.additionalCollection.observation)+" · "+observationTime(row.additionalCollection.observation?.lastAt)],
  ["新增自动证据位置",row.additionalCollection.path],["新增自动证据报告",row.additionalCollection.report]);
 if(pending){
  const clue=file?(file.model?"模型文件名线索":"归档文件名线索"):
    evidence?.kind==="resource"?"Obsidian 集合结构线索":evidence?.kind==="bundle"?"整合包静态结构线索":row.family;
  facts.push(["来源线索",clue]);
 }
 facts.push([pending?"待核原因":"识别线索",detailBasis]);
 if(registration)facts.push(["登记名称",registration.name+"（安装登记声明）"],["发布者",registration.publisher+"（安装登记声明）"]);
 if(registration||evidence?.kind==="project"||evidence?.kind==="bundle"){
  facts.push(["主入口",row.mainEntry?row.mainEntry+"（入口线索已核对，未执行）":"未知"]);
 }
 if(row.componentReason)facts.push(["组件角色",row.componentReason]);
 if(row.componentSource)facts.push(["角色依据",row.componentSource]);
 if(evidence?.kind==="project")for(const source of evidence.sources){
  if(source.packageName!==undefined)facts.push([source.language+" 包名（清单）",source.packageName||"未知"]);
  const when=source.historical?"以前保存的观察":"本盘最近保存的观察";
  facts.push([source.language+" 源码线索",source.path+"（"+when+"，未执行）"]);
 }
 if(evidence?.kind==="bundle"){
  facts.push(["静态结构线索",evidence.paths.length?"以下路径相对于整合包目录，未执行。":"未知"]);
  for(const {label,path} of evidence.paths)facts.push([label,path]);
 }
 if(evidence?.kind==="resource"){
  facts.push(["已观察的标记目录",evidence.marker??"未知"],["已观察的配置文件",evidence.config??"未知"]);
 }
 if(file){
  facts.push(["格式",file.format??"未知"],[file.model?"量化":"可安装性",row.modelQuantization??"未知"]);
  if(file.model)facts.push(["模型权重","未验证"]);
 }
 return <dl>{facts.map(([name,value])=><React.Fragment key={name}><dt>{name}</dt><dd>{value}</dd></React.Fragment>)}</dl>;
}
function OpenCandidateLocation({candidateId}:{candidateId:string}){
 const active=useRef(false);
 const [busy,setBusy]=useState(false);
 const [status,setStatus]=useState("");
 async function open(){
  if(active.current)return;
  active.current=true;
  setBusy(true);
  setStatus("");
  try{
   const result=await rpc("scope.simple_open_location",{candidate_id:candidateId});
   if(!obj(result)||result.opened!==true)throw malformed();
   setStatus("已请求在资源管理器中显示此位置。");
  }catch(error){
   setStatus(message(error));
  }finally{
   active.current=false;
   setBusy(false);
  }
 }
 return <div className="actions">
  <button type="button" disabled={busy} onClick={()=>void open()}>打开位置</button>
  <p role="status">{busy?"正在核对位置…":status}</p>
 </div>;
}
type CwdDraft={kind:"choose";entry:string;path:string;token:string;revision:number}
 | {kind:"reset";entry:string;revision:number};

function LaunchCandidate({row,revision,onCwdSaved}:{row:DisplayRow;revision:number;onCwdSaved:(entry:string,path:string|null,revision:number)=>void}){
 const active=useRef(false),[busy,setBusy]=useState(false),[status,setStatus]=useState("");
 const [action,setAction]=useState<"launch"|"cwd">("launch"),[expanded,setExpanded]=useState(false);
 const [draft,setDraft]=useState<CwdDraft|null>(null);
 const choices=row.launchChoices??[];
 const [entryId,setEntryId]=useState("");
 const selected=choices.find(entry=>entry.id===entryId);
 // An option removed by a refresh must be picked again explicitly.
 const choice=selected??(!entryId?choices[0]:undefined);
 const choiceId=choice?.id;
 useEffect(()=>{
  if(draft&&(draft.entry!==choiceId||draft.revision!==revision)){
   setDraft(null);
   setStatus("入口或台账已变化，请重新选择工作目录。");
  }
 },[choiceId,draft,revision]);
 const parent=choice?.cwd??row.manualLaunchEntry?.cwd??row.path.replaceAll("/","\\").replace(/\\+$/,"");
 const entry=choice?.path??row.manualLaunchEntry?.path??(parent+"\\"+row.mainEntry);
 async function launch(){
  if(active.current||draft||(choices.length>0&&!choice))return;
  active.current=true;setBusy(true);setAction("launch");setStatus("");
  try{
   const result=await rpc("scope.simple_launch_candidate",choice?
    {candidate_id:row.id,entry_id:choice.id,expected_revision:revision}:{candidate_id:row.id});
   if(!obj(result)||result.started!==true||!count(result.pid)||result.pid===0)throw malformed();
   setStatus("已发出启动请求（进程已创建）。程序内部是否准备就绪，请在原程序查看。");
  }catch(error){setStatus(message(error));}
  finally{active.current=false;setBusy(false);}
 }
 async function chooseCwd(){
  if(active.current||!choice||draft)return;
  active.current=true;setBusy(true);setAction("cwd");setStatus("");
  try{
   const result=await invoke<Json>("choose_launch_directory",{selection:{
    candidateId:row.id,entryId:choice.id,expectedRevision:revision}});
   if(!obj(result))throw malformed();
   if(result.status==="canceled"){setStatus("已取消选择，工作目录未更改。");return;}
   if(result.status!=="ready"||result.candidate_id!==row.id||result.entry_id!==choice.id||
      !digest(result.selection_token)||typeof result.path!=="string"||!result.path||result.expected_revision!==revision)throw malformed();
   setDraft({kind:"choose",entry:choice.id,path:result.path,token:result.selection_token as string,revision});
  }catch(error){
   setStatus(typeof error==="string"&&error.length<=220?error:message(error));
  }finally{active.current=false;setBusy(false);}
 }
 async function finishCwd(confirm:boolean){
  if(active.current||!draft)return;
  if(confirm&&(draft.entry!==choice?.id||draft.revision!==revision)){
   setDraft(null);setStatus("入口或台账已变化，请重新选择工作目录。");return;
  }
  active.current=true;setBusy(true);setAction("cwd");setStatus("");
  try{
   if(!confirm){
    if(draft.kind==="choose"){
     const canceled=await rpc("scope.simple_cancel_cwd",{selection_token:draft.token});
     if(!obj(canceled)||canceled.canceled!==true)throw malformed();
    }
    setStatus("已取消，工作目录未更改。");return;
   }
   const params={candidate_id:row.id,entry_id:draft.entry,expected_revision:draft.revision,confirm:true as const};
   const result=draft.kind==="choose"?
    await rpc("scope.simple_confirm_cwd",{...params,selection_token:draft.token}):await rpc("scope.simple_reset_cwd",params);
   const path=draft.kind==="choose"?draft.path:null;
   if(!obj(result)||result.candidate_id!==row.id||result.entry_id!==draft.entry||
      result.custom_cwd!==path||result.global_revision!==draft.revision+1)throw malformed();
   onCwdSaved(draft.entry,path,result.global_revision as number);
   setStatus(path?"已保存此入口的工作目录。":"已为此入口恢复默认工作目录。");
  }catch(error){setStatus(message(error));}
  finally{setDraft(null);active.current=false;setBusy(false);}
 }
 return <div className="actions">
  {(choices.length>1||(choices.length===1&&!choice))&&<label style={{minWidth:0,maxWidth:"100%"}}>启动入口
   <select style={{maxWidth:"100%"}} value={choice?.id??""} disabled={busy||!!draft} onChange={e=>{setEntryId(e.target.value);setStatus("");}}>
    {!choice&&<option value="" disabled>请选择启动入口</option>}
    {choices.map((option,index)=><option key={option.id} value={option.id}>
     {option.path}（{option.source==="manual"?"人工确认":"自动核对"}{index===0?"，首选":""}）
    </option>)}
   </select>
  </label>}
  {(choice||choices.length===0)&&<div>
   {(choice||row.manualLaunchEntry)&&<p>启动入口来源：{choice?.source==="automatic"?"自动核对":"人工确认"}</p>}
   <p>启动入口：{entry}</p>
   <p>工作目录：{choice?.customCwd??parent}（{choice?.customCwd?"自定义，启动前重新核对":"默认：EXE 父目录"}）；无额外参数或环境变量。</p>
  </div>}
  <button type="button" disabled={busy||!!draft||(choices.length>0&&!choice)} onClick={()=>void launch()}>启动</button>
  {choice&&<button type="button" aria-expanded={expanded} disabled={busy||!!draft}
   onClick={()=>setExpanded(open=>!open)}>工作目录设置</button>}
  {choice&&expanded&&<div>
   <p>{row.manualFile?"单文件入口只可使用 EXE 的父目录。":"可选择此对象自身目录或其中的普通子目录。"}设置仅用于当前入口，保存或恢复默认不会启动程序。</p>
   {!draft?<div className="actions">
    <button type="button" disabled={busy} onClick={()=>void chooseCwd()}>选择工作目录</button>
    {choice.customCwd&&<button type="button" disabled={busy} onClick={()=>{
     setStatus("");setDraft({kind:"reset",entry:choice.id,revision});
    }}>恢复默认目录</button>}
   </div>:<div>
    <p>{draft.kind==="choose"?"确认工作目录："+draft.path:"恢复到 EXE 父目录："+choice.cwd}</p>
    <div className="actions">
     <button type="button" disabled={busy} onClick={()=>void finishCwd(true)}>
      {draft.kind==="choose"?"确认保存工作目录":"确认恢复默认目录"}
     </button>
     <button type="button" disabled={busy} onClick={()=>void finishCwd(false)}>取消工作目录更改</button>
    </div>
   </div>}
  </div>}
  <p role="status">{busy?(action==="launch"?"正在核对并启动…":"正在核对工作目录…"):status}</p>
 </div>;
}
function ChooseLaunchEntry({row,onSaved}:{row:DisplayRow;onSaved:(entries:LaunchChoice[],revision:number)=>void}){
 type Preview={token:string;path:string;cwd:string;revision:number};
 const active=useRef(false),[pending,setPending]=useState<Preview|null>(null),[busy,setBusy]=useState(false),[status,setStatus]=useState("");
 async function choose(){
  if(active.current)return;
  active.current=true;setBusy(true);setPending(null);setStatus("");
  try{
   const result=await invoke<Json>("choose_manual_entry",{candidateId:row.id});
   if(!obj(result))throw malformed();
   if(result.status==="canceled"){setStatus("已取消选择，没有修改入口。");return;}
   if(result.status!=="ready"||result.candidate_id!==row.id||!digest(result.selection_token)||typeof result.path!=="string"||typeof result.cwd!=="string"||!count(result.expected_revision))throw malformed();
   setPending({token:result.selection_token as string,path:result.path,cwd:result.cwd,revision:result.expected_revision as number});
  }catch(e){
   const nativeMessage=typeof e==="string"&&e.length<=180&&/^(没有当前|对象或入口已变化|当前暂不支持|请先打开普通|请先等待|当前盘点正在进行|候选标识无效|入口选择状态|请选择当前入口|入口选择异常终止|位置无法显示|选择凭证无效|路径无效|版本无效)/.test(e)?e:message(e);
   setStatus(nativeMessage);
  }finally{active.current=false;setBusy(false);}
 }
 async function finish(confirm:boolean){
  if(active.current||!pending)return;
  active.current=true;setBusy(true);setStatus("");
  try{
   if(confirm){
    const r=await rpc("scope.simple_confirm_entry",{candidate_id:row.id,selection_token:pending.token,expected_revision:pending.revision,confirm:true});
    if(!obj(r)||r.saved!==true||r.path!==pending.path||r.cwd!==pending.cwd||!count(r.global_revision))throw malformed();
    const entries=readLaunchChoices(r.launch_choices);
    if(!entries.some(entry=>entry.source==="manual"&&entry.path===pending.path&&entry.cwd===pending.cwd))throw malformed();
    onSaved(entries,r.global_revision);setStatus("已保存人工确认入口，尚未启动程序。");
   }else{
    const r=await rpc("scope.simple_cancel_entry",{selection_token:pending.token});if(!obj(r)||r.canceled!==true)throw malformed();
    setStatus("已取消确认，没有修改入口。");
   }
  }catch(e){setStatus(message(e));}finally{setPending(null);active.current=false;setBusy(false);}
 }
 return <div className="actions">
  {!pending?<button type="button" disabled={busy} onClick={()=>void choose()}>{row.launchChoices?.length||row.manualLaunchEntry||row.mainEntry?(row.manualFile?"重新确认启动入口":"添加另一个入口"):"选择启动入口"}</button>:
   <div><p>仅选择本对象自身目录内的日常启动 EXE，不是安装、卸载或更新工具。</p>
    <p>确认入口：{pending.path}</p><p>工作目录：{pending.cwd}；保存不会自动启动。</p>
    <button type="button" disabled={busy} onClick={()=>void finish(true)}>确认保存入口</button>
    <button type="button" disabled={busy} onClick={()=>void finish(false)}>取消选择</button>
   </div>}
  <p role="status">{busy?"正在核对入口…":status}</p>
 </div>;
}
function ChangeCandidateCategory({row,revision,onSaved}:{row:DisplayRow;revision:number;onSaved:(value:ManualCategory,revision:number)=>void}){
 const [target,setTarget]=useState<ManualCategory|"">(""),[busy,setBusy]=useState(false),[notice,setNotice]=useState("");
 const active=useRef(false);
 const controls=useRef<HTMLDivElement>(null);
 const [panelMode,setPanelMode]=useState<"expanded"|"compact">();
 usePanelEntrance(controls,panelMode,"controls");
 const editing=panelMode==="expanded";
 function changeLayout(expand:boolean){
  setPanelMode(expand?"expanded":"compact");
 }
 async function save(){
  if(!target||active.current)return;
  active.current=true;setBusy(true);setNotice("");
  try{
   const value=await rpc("scope.simple_change_category",{candidate_id:row.id,category:target,expected_revision:revision});
   if(!obj(value)||value.manual_category!==target||!count(value.global_revision)||value.global_revision<revision)throw malformed();
   onSaved(target,value.global_revision);changeLayout(false);setNotice("已保存人工类别。");
  }catch(error){setNotice(message(error));}
  finally{active.current=false;setBusy(false);}
 }
 return <div>
  <div ref={controls} className="category-controls" style={{transformOrigin:"top left"}}>
  {!editing?<button type="button" disabled={!row.categoryEditable} title={!row.categoryEditable?"请更新盘点以核对对象身份":undefined}
   onClick={()=>{const prior=row.manualCategory??row.category;setTarget(isManualCategory(prior)?prior:"");changeLayout(true);setNotice("");}}>改类别</button>:
   <div className="actions">
    <label>人工类别<select value={target} disabled={busy} onChange={event=>{const value=event.target.value;if(isManualCategory(value)||value==="")setTarget(value);}}>
     <option value="">选择类别</option>
     {Object.entries(manualLabels).map(([value,label])=><option key={value} value={value}>{label}</option>)}
    </select></label>
    <button type="button" disabled={!target||busy} onClick={()=>void save()}>确认改类别</button>
    <button type="button" disabled={busy} onClick={()=>changeLayout(false)}>取消</button>
    <p>仅更改此对象的类别，保留自动识别线索及已观察的角色。</p>
   </div>}
  </div>
  {!row.categoryEditable&&!editing&&<p>尚未核对该对象身份。请回首页更新盘点，再尝试改类别。</p>}
  {notice&&<p role="status">{notice}</p>}
 </div>;
}

function ModelReferences({row,rows,revision,onSaved}:{row:DisplayRow;rows:DisplayRow[];revision:number;onSaved:()=>void}){
 const [selection,setSelection]=useState<string|number|null>(null),[busy,setBusy]=useState(false),[notice,setNotice]=useState("");
 const refs=row.refs;
 if(!refs||(!refs.model&&!refs.models.length&&!refs.consumers.length))return null;
 const choices=rows.filter(r=>r.refs?.consumer&&!refs.consumers.some(e=>e.id===r.id));
 const selected=choices.find(r=>r.id===selection);
 const total=refs.consumers.filter(e=>e.state==="active").length;
 async function save(target?:number){
  if(busy||(!target&&!selected))return;
  setBusy(true);setNotice("");
  try{
   const r=target?await rpc("scope.simple_revoke_resource",{relation_revision:target,expected_revision:revision,confirm:true})
    :await rpc("scope.simple_assign_resource",{resource_id:row.id,consumer_id:selected!.id,expected_revision:revision,confirm:true});
   if(!obj(r)||!count(r.global_revision)||r.global_revision!==revision+1||(target?r.revoked!==true:r.saved!==true))throw malformed();
   setSelection(null);onSaved();
  }catch(e){setNotice(message(e));}finally{setBusy(false);}
 }
 function link(e:ModelLink){
  const peer=rows.find(r=>r.id===e.id)??rows.flatMap(r=>r.modelVersions??[]).find(m=>m.id===e.id);
  const shared=(peer?.refs?.consumers.filter(link=>link.state==="active").length??0)>=2;
  return <div key={e.revision}><p className="original-path">{e.state==="active"?(shared?"共享模型 · ":"")+(peer?.name??""):"身份或类别变化，原引用待核"}　{e.path}</p>
   {selection===e.revision?<><button disabled={busy} onClick={()=>void save(e.revision)}>确认只撤回这条引用</button>
   <button disabled={busy} onClick={()=>setSelection(null)}>取消</button></>:<button disabled={busy} onClick={()=>setSelection(e.revision)}>撤回引用</button>}</div>;
 }
 return <section aria-label="模型引用"><h3>模型引用</h3><p>由你确认，未验证实际运行。仅记录关系，不会移动文件或重复计数。</p>
  {(refs.model||refs.consumers.length>0)&&<p>{total>=2?"共享模型":total?"已关联":"独立模型"} · {total} 个程序引用</p>}
  {refs.consumers.map(link)}{refs.models.length>0&&<><h4>使用的模型文件</h4>{refs.models.map(link)}</>}
  {refs.model&&(typeof selection==="string"?<div><label>选择使用此文件的已有程序
   <select disabled={busy} value={selection} onChange={e=>setSelection(e.target.value)}><option value="">请选择程序</option>
    {choices.map(c=><option key={c.id} value={c.id}>{c.name} · {c.path}</option>)}</select></label>
    {!choices.length&&<p>当前没有可新增的程序。请先在项目库登记独立软件、项目或整合包。</p>}
    {selected&&<p className="original-path">确认 {selected.name}（{selected.path}）使用 {row.path}？</p>}
    <button disabled={busy||!selected} onClick={()=>void save()}>确认关联</button><button disabled={busy} onClick={()=>setSelection(null)}>取消</button></div>:
    <button disabled={busy} onClick={()=>{setNotice("");setSelection("");}}>关联使用此模型的程序</button>)}
  {notice&&<p role="alert">{notice}</p>}
 </section>;
}
function IndependentPinEditor({row,revision,onSaved}:{row:DisplayRow;revision:number;onSaved:()=>void}){
 const [selection,setSelection]=useState<"pin"|number|null>(null),[busy,setBusy]=useState(false),[notice,setNotice]=useState("");
 const saving=useRef(false);
 const pins=row.independentPins??[];
 if(!pins.length&&!row.independentPinEligible)return null;
 async function save(target:"pin"|number){
  if(saving.current)return;
  saving.current=true;setBusy(true);setNotice("");
  try{
   const result=target==="pin"?await rpc("scope.simple_pin_independent",{candidate_id:row.id,expected_revision:revision,confirm:true}):
     await rpc("scope.simple_release_independent",{relation_revision:target,expected_revision:revision,confirm:true});
   if(!obj(result)||!count(result.global_revision)||result.global_revision<=revision||
    (target==="pin"?(result.saved!==true||result.pin_revision!==result.global_revision):(result.released!==true||result.pin_revision!==target)))throw malformed();
   setSelection(null);onSaved();
  }catch(e){setNotice(message(e));}finally{saving.current=false;setBusy(false);}
 }
 const reasons:Record<string,string>={identity_changed:"原位置已不是同一物理对象；新对象不会继承设置。",ambiguous_identity:"同一物理身份的观察有冲突，暂不应用。",not_currently_observed:"最近观察未核实原对象，保留旧决定。",category_or_visibility_changed:"原类别或显示状态已变化，暂不应用。",existing_relation:"已有明确归属关系，未修改该关系。"};
 return <section aria-label="保持独立"><h3>保持独立</h3>
  {pins.map(e=><section key={e.revision} className="card" aria-label={e.state==="active"?"已保持独立":"独立锁待核"}>
    <p>{e.state==="active"?"已保持独立：不会被自动归为其他软件的附属，也不会未经解除设置而合并。":reasons[e.reason]??"原决定待核。"}</p>
    <p className="original-path">原确认位置：{e.savedPath}</p>
    {e.currentPath&&e.currentPath!==e.savedPath&&<p className="original-path">当前位置：{e.currentPath}</p>}
    {selection===e.revision?<><p>解除后恢复普通识别及归属判断，保留原类别、入口和记录。</p>
      <button type="button" disabled={busy} onClick={()=>void save(e.revision)}>确认解除独立锁</button>
      <button type="button" disabled={busy} onClick={()=>setSelection(null)}>取消解除</button></>:
     <button type="button" disabled={busy} onClick={()=>setSelection(e.revision)}>解除独立锁</button>}
   </section>)}
  {row.independentPinHistory?.map(h=><section key={h.report+h.path}><p className="original-path">原位置记录：{h.path}</p>
     {h.category&&<p>原人工类别：{manualLabels[h.category]}</p>}{h.entries.map(path=><p key={path} className="original-path">原入口：{path}</p>)}</section>)}
  {!pins.length&&(selection==="pin"?<><p>将此物理对象保持为独立软件：</p><p className="original-path">{row.path}</p>
      <p>原类别、识别依据、启动入口及磁盘文件不变。同一物理对象仍只计一项。</p>
      <button type="button" disabled={busy} onClick={()=>void save("pin")}>确认保持独立</button>
      <button type="button" disabled={busy} onClick={()=>setSelection(null)}>取消</button></>:
     <button type="button" disabled={busy} onClick={()=>setSelection("pin")}>保持为独立软件</button>)}
  {notice&&<p role="status">{notice}</p>}
 </section>;
}
function SoftwareMergeEditor({row,rows,revision,onSaved,onView}:{row:DisplayRow;rows:DisplayRow[];revision:number;onSaved:()=>void;onView:(id:string)=>void}){
 const [selection,setSelection]=useState<string|number|null>(null),[busy,setBusy]=useState(false),[notice,setNotice]=useState("");
 const saving=useRef(false);
 const choices=rows.filter(r=>r.id!==row.id&&r.softwareMergeEligible&&!r.manualIgnored);
 const selected=typeof selection==="string"?choices.find(r=>r.id===selection):undefined;
 const links=row.softwareMerges??[];
 const showVersion=(v:string|null|undefined)=>v??"未知（未核对版本）";
 function location(id:string,path:string,version:string|null,label:string,valid:boolean){
  const peer=rows.find(r=>r.id===id);
  const entries=valid&&peer?[...new Set([...(peer.launchChoices??[]).map(e=>e.path),...(peer.manualLaunchEntry?[peer.manualLaunchEntry.path]:[]),...(peer.mainEntry?[peer.path.replace(/[\\/]$/,"")+"\\"+peer.mainEntry]:[])])]:[];
  return <section aria-label={label}>
    <h4>{label}</h4><p className="original-path">{path}</p><p>版本：{showVersion(version)}</p>
    {valid&&<><p>原启动入口：{entries.length?entries.length+" 个（不修改）":"尚未核对"}</p>
      {entries.map(e=><p key={e} className="original-path">{e}</p>)}
      <OpenCandidateLocation candidateId={id}/>
      {peer&&peer.id!==row.id&&<button type="button" disabled={busy} onClick={()=>onView(peer.id)}>查看此位置的原信息</button>}
    </>}
  </section>;
 }
 async function save(target?:number){
  if(saving.current||target===undefined&&!selected)return;
  saving.current=true;setBusy(true);setNotice("");
  try{
   const result=target===undefined?
    await rpc("scope.simple_assign_same_software",{main_id:row.id,member_id:selected!.id,expected_revision:revision,confirm:true}):
    await rpc("scope.simple_revoke_same_software",{relation_revision:target,expected_revision:revision,confirm:true});
   if(!obj(result)||!count(result.global_revision)||result.global_revision<=revision||
      (target===undefined?(result.saved!==true||result.relation_revision!==result.global_revision):(result.revoked!==true||result.relation_revision!==target)))throw malformed();
   setSelection(null);onSaved();
  }catch(e){setNotice(message(e));}finally{saving.current=false;setBusy(false);}
 }
 if(!links.length&&(!row.softwareMergeEligible||row.manualIgnored))return null;
 return <section aria-label="同一软件的版本与位置"><h3>同一软件的版本与位置</h3>
  {links.map(link=><section key={link.revision+":"+link.side} className="card" aria-label={link.state==="active"?"一个软件，两个位置":"旧软件合并关系待核"}>
   <p>{link.state==="active"?"一个软件，两个位置（人工确认，未自动核实同款）。原类别、各自入口和记录保留，不改变任何首选启动位置。":"当前身份、类别或已有关系与原确认不符，保留记录，但不隐藏任何当前软件。"}</p>
   {location(link.mainId,link.mainPath,link.mainVersion,"主项位置",link.state==="active")}
   {location(link.memberId,link.memberPath,link.memberVersion,"另一版本或备用位置",link.state==="active")}
   {selection===link.revision?<><p>撤回后另一个位置恢复独立软件主项，两个原类别、原入口和原记录均保持。</p>
    <button type="button" disabled={busy} onClick={()=>void save(link.revision)}>确认撤回软件合并</button>
    <button type="button" disabled={busy} onClick={()=>setSelection(null)}>取消撤回</button></>:
    <button type="button" disabled={busy} onClick={()=>setSelection(link.revision)}>撤回软件合并</button>}
  </section>)}
  {!links.length&&(typeof selection==="string"?<div className="actions">
   <p>仅当确认为同一款软件的不同物理版本或安装位置时使用。当前软件保留为统一显示主项，不改启动设置，不自动运行。</p>
   <label>选择同款软件的另一个位置<select aria-label="选择软件的另一个位置" value={selection} disabled={busy} onChange={e=>setSelection(e.target.value)}>
    <option value="">请选择另一个已登记软件</option>{choices.map(r=><option key={r.id} value={r.id}>{r.name} · {r.path} · 版本 {showVersion(r.softwareMergeVersion)}</option>)}
   </select></label>
   {!choices.length&&<p>暂无可选的已登记软件。</p>}
   {selected&&<><p className="original-path">主项：{row.name} · {row.path} · 版本 {showVersion(row.softwareMergeVersion)}</p>
    <p className="original-path">另一位置：{selected.name} · {selected.path} · 版本 {showVersion(selected.softwareMergeVersion)}</p>
    <p>确认后两个软件位置作为一个主项显示（2 → 1），仍可分别查看原信息。不会改动磁盘或启动入口。</p></>}
   <button type="button" disabled={busy||!selected} onClick={()=>void save()}>确认是同一软件并合并</button>
   <button type="button" disabled={busy} onClick={()=>{setSelection(null);setNotice("");}}>取消合并</button>
  </div>:<button type="button" disabled={busy} onClick={()=>{setNotice("");setSelection("");}}>合并同一软件的另一个版本</button>)}
  {notice&&<p role="alert">{notice}</p>}
 </section>;
}

function DeliveryRelationEditor({row,rows,revision,onSaved}:{row:DisplayRow;rows:DisplayRow[];revision:number;onSaved:()=>void}){
 const [selection,setSelection]=useState<string|number|null>(null),[busy,setBusy]=useState(false),[notice,setNotice]=useState("");
 const saving=useRef(false);
 const choices=rows.filter(r=>r.id!==row.id&&r.projectDeliveryEligible&&!r.manualIgnored&&(r.manualCategory??r.automaticEffective??r.category)==="project");
 const selected=typeof selection==="string"?choices.find(r=>r.id===selection):undefined;
 async function save(target?:number){
  if(saving.current||target===undefined&&!selected)return;
  saving.current=true;setBusy(true);setNotice("");
  try{
   const result=target===undefined?
    await rpc("scope.simple_assign_project_delivery",{main_id:row.id,website_id:selected!.id,expected_revision:revision,confirm:true}):
    await rpc("scope.simple_revoke_project_delivery",{relation_revision:target,expected_revision:revision,confirm:true});
   if(!obj(result)||!count(result.global_revision)||result.global_revision<=revision||
      (target===undefined?(result.saved!==true||result.relation_revision!==result.global_revision):(result.revoked!==true||result.relation_revision!==target)))throw malformed();
   setSelection(null);onSaved();
  }catch(e){setNotice(message(e));}finally{saving.current=false;setBusy(false);}
 }
 const links=row.projectDeliveries??[];
 if(!links.length&&(!row.projectDeliveryEligible||row.manualIgnored||(row.manualCategory??row.automaticEffective??row.category)!=="project"))return null;
 return <section aria-label="项目交付物"><h3>项目交付物</h3>
  {links.map(link=><section key={link.revision+":"+link.side} className="card" aria-label={link.state==="active"?"一个项目，两个交付物":"旧交付关系待核"}>
   <p>{link.state==="active"?"一个项目，两个交付物（人工确认，未经运行验证）。网站不重复计入项目主项。":"身份、类别或其他关系发生变化；保留原关系记录，不隐藏当前独立项目。"}</p>
   <h4>软件交付位置（主项目）</h4><p className="original-path">{link.mainPath}</p>
   {link.state==="active"&&<OpenCandidateLocation candidateId={link.mainId}/>}
   <h4>网站交付位置</h4><p className="original-path">{link.websitePath}</p>
   {link.state==="active"&&<OpenCandidateLocation candidateId={link.websiteId}/>}
   {selection===link.revision?<><p>撤回后网站恢复原来的独立项目展示，原类别、入口和历史保留，不会修改文件。</p>
    <button type="button" disabled={busy} onClick={()=>void save(link.revision)}>确认撤回交付关系</button>
    <button type="button" disabled={busy} onClick={()=>setSelection(null)}>取消撤回</button></>:
    <button type="button" disabled={busy} onClick={()=>setSelection(link.revision)}>撤回项目交付关系</button>}
  </section>)}
  {!links.length&&(typeof selection==="string"?<div className="actions">
   <p>将当前项目作为主项目和软件交付位置，选择另一个已登记的开发项目作为网站交付物，不会移动、删除或启动任何文件。</p>
   <label>选择网站交付项目<select aria-label="选择网站交付项目" value={selection} disabled={busy} onChange={e=>setSelection(e.target.value)}>
     <option value="">选择已有开发项目</option>{choices.map(r=><option key={r.id} value={r.id}>{r.name} · {r.path}</option>)}
   </select></label>
   {!choices.length&&<p>没有其他可关联的已登记项目。</p>}
   {selected&&<><p className="original-path">软件交付位置：{row.path}</p><p className="original-path">网站交付位置：{selected.path}</p><p>确认后这两个项目显示为一个主项目（2 → 1），两个物理位置均保留。</p></>}
   <button type="button" disabled={busy||!selected} onClick={()=>void save()}>确认关联网站交付物</button>
   <button type="button" disabled={busy} onClick={()=>{setSelection(null);setNotice("");}}>取消关联</button>
  </div>:<button type="button" disabled={busy} onClick={()=>{setNotice("");setSelection("");}}>关联网站交付物</button>)}
  {notice&&<p role="alert">{notice}</p>}
 </section>;
}

function RevokeExclusiveRelation({edge,revision,onSaved}:{edge:ComponentEdge;revision:number;onSaved:()=>void}){
 const [confirming,setConfirming]=useState(false),[busy,setBusy]=useState(false),[notice,setNotice]=useState("");
 const active=useRef(false);
 async function revoke(){
  if(active.current)return;active.current=true;setBusy(true);setNotice("");
  try{
   const r=await rpc("scope.simple_revoke_component",{relation_revision:edge.revision,expected_revision:revision,confirm:true});
   if(!obj(r)||r.revoked!==true||r.relation_revision!==edge.revision||!count(r.global_revision)||r.global_revision<=revision)throw malformed();
   setConfirming(false);onSaved();
  }catch(e){setNotice(message(e));}finally{setBusy(false);active.current=false;}
 }
 return <div className="actions">{confirming?<><p>仅撤回这条专属关系，恢复原人工或自动类别的独立展示；不影响文件、类别、入口和其他历史。</p>
   <button type="button" disabled={busy} onClick={()=>void revoke()}>确认撤回关系</button><button type="button" disabled={busy} onClick={()=>setConfirming(false)}>取消撤回</button></>:
   <button type="button" disabled={busy} onClick={()=>setConfirming(true)}>撤回专属配套关系</button>}
  {notice&&<p role="status">{notice}</p>}</div>;
}
function ComponentRelationEditor({row,rows,revision,onSaved}:{row:DisplayRow;rows:DisplayRow[];revision:number;onSaved:()=>void}){
 const [open,setOpen]=useState(false),[owner,setOwner]=useState(""),[busy,setBusy]=useState(false),[notice,setNotice]=useState("");
 const active=useRef(false);
 const owners=rows.filter(r=>r.id!==row.id&&r.exclusiveOwnerEligible&&!r.manualIgnored&&!r.modelVersions);
 const selected=owners.find(r=>r.id===owner);
 async function save(){
  if(!selected||active.current)return;active.current=true;setBusy(true);setNotice("");
  try{
   const r=await rpc("scope.simple_assign_component",{candidate_id:row.id,owner_id:selected.id,expected_revision:revision,confirm:true});
   if(!obj(r)||r.saved!==true||!count(r.relation_revision)||r.relation_revision!==r.global_revision||!count(r.global_revision)||r.global_revision<=revision)throw malformed();
   setOpen(false);setOwner("");onSaved();
  }catch(e){setNotice(message(e));}finally{setBusy(false);active.current=false;}
 }
 if(row.exclusiveComponent){const e=row.exclusiveComponent;return <section aria-label="人工专属配套归属"><h3>专属配套归属</h3>
  <p>{e.state==="active"?"只服务下列主资源（人工确认，不代表已验证运行）：":"原专属归属与当前身份或人工决定不一致，保留旧关系且不隐藏对象。"}</p><p className="original-path">{e.ownerPath}</p>
  <RevokeExclusiveRelation edge={e} revision={revision} onSaved={onSaved}/></section>;}
 if(!row.exclusiveChildEligible||row.manualIgnored)return null;
 return <section aria-label="人工专属配套归属">
  {!open?<button type="button" disabled={busy} onClick={()=>{setOwner("");setOpen(true);setNotice("");}}>归为配套组件</button>:
   <div className="actions"><p>只服务一个主资源。选择现有条目，不需输入路径。保存后此对象仅从主资源详情及配套组件辅助入口查找，原类别和识别证据保留。</p>
   <label>选择主资源<select aria-label="选择主资源" value={owner} disabled={busy} onChange={e=>setOwner(e.target.value)}>
    <option value="">选择已有主资源</option>
    {owners.map(r=><option key={r.id} value={r.id}>{r.name} · {r.path}</option>)}
   </select></label>
   {selected&&<p>将 {row.name} 归到 {selected.name}：{selected.path}</p>}
   <button type="button" disabled={!selected||busy} onClick={()=>void save()}>确认专属归属</button><button type="button" disabled={busy} onClick={()=>{setOpen(false);setOwner("");setNotice("");}}>取消归属</button>
   {!owners.length&&<p>没有可选择的已核对主资源。请先在项目库补充主资源。</p>}</div>}
  {notice&&<p role="status">{notice}</p>}
 </section>;
}
function ComponentChildren({row,revision,onSaved}:{row:DisplayRow;revision:number;onSaved:()=>void}){
 if(!row.exclusiveComponents?.length)return null;
 return <section aria-label="专属配套组件"><h3>专属配套组件</h3><p>这里的人工专属组件不重复计入独立主项。</p>
  {row.exclusiveComponents.map(e=><section className="card" key={e.revision} aria-label={e.childPath.split(/[\\/]/).at(-1)||"配套组件"}>
   <h4>{e.childPath.split(/[\\/]/).at(-1)||"配套组件"}</h4><p className="original-path">{e.childPath}</p>
   <p>{e.state==="active"?"人工确认专属配套，未验证运行。":"归属待核：当前身份或人工决定变更，未隐藏原条目。"}</p>
   {e.childReport&&<p>原识别观察：{e.childReport}</p>}
   {e.state==="active"&&<OpenCandidateLocation candidateId={e.childId}/>}
   <RevokeExclusiveRelation edge={e} revision={revision} onSaved={onSaved}/>
  </section>)}
 </section>;
}

function CandidateVisibility({row,revision,onSaved}:{row:DisplayRow;revision:number;onSaved:(ignored:boolean,revision:number)=>void}){
 const [confirming,setConfirming]=useState(false),[busy,setBusy]=useState(false),[notice,setNotice]=useState("");
 const active=useRef(false),ignored=row.manualIgnored===true;
 async function save(){
  if(active.current)return;
  const target=!ignored;
  active.current=true;setBusy(true);setNotice("");
  try{
   const value=await rpc("scope.simple_set_ignored",{candidate_id:row.id,ignored:target,expected_revision:revision});
   if(!obj(value)||value.manual_ignored!==target||!count(value.global_revision)||value.global_revision<revision)throw malformed();
   onSaved(target,value.global_revision);setConfirming(false);
   setNotice(target?"已忽略。可在“已忽略”中找到并恢复。":"已恢复，将在此前类别中正常显示。");
  }catch(error){setNotice(message(error));}
  finally{active.current=false;setBusy(false);}
 }
 return <div className="actions">
  {!confirming?<button type="button" disabled={!row.categoryEditable} title={!row.categoryEditable?"请更新盘点以核对对象身份":undefined}
    onClick={()=>{setConfirming(true);setNotice("");}}>{ignored?"恢复显示":"忽略"}</button>:
   <><p>{ignored?"恢复后将回到此前人工或自动类别，不修改识别证据。":"仅从普通项目库隐藏此对象；不会删除文件、改变类别或停止以后扫描。可随时恢复。"}</p>
   <button type="button" disabled={busy} onClick={()=>void save()}>{ignored?"确认恢复":"确认忽略"}</button>
   <button type="button" disabled={busy} onClick={()=>setConfirming(false)}>取消</button></>}
  {!row.categoryEditable&&!confirming&&<p>尚未核对该对象身份。请回首页更新盘点，再尝试忽略或恢复。</p>}
  {notice&&<p role="status">{notice}</p>}
 </div>;
}

function AddMissingItem({ready,onLocate,onAdded}:{ready:boolean;onLocate:(id:string)=>void;onAdded:(id:string,category:ManualCategory)=>void}){
 const [open,setOpen]=useState(false),[busy,setBusy]=useState(false),[plan,setPlan]=useState<{path:string;revision:number;file:boolean}|null>(null);
 const [name,setName]=useState(""),[category,setCategory]=useState<ManualCategory>("unclassified");
 const [notice,setNotice]=useState(""),[existing,setExisting]=useState<{id:string;path:string;ignored:boolean}|null>(null);
 const token=useRef<string|null>(null),running=useRef(false);
 function showDuplicate(value:Record<string,unknown>){
  if(value.status==="existing"&&digest(value.existing_id)&&typeof value.existing_path==="string"){
   setExisting({id:value.existing_id,path:value.existing_path,ignored:value.existing_ignored===true});
   setNotice(value.existing_ignored===true?"此对象已经在项目库的“已忽略”中，不会重复添加；可查看原记录并恢复。":"此物理对象已经存在，不会重复添加。");
  }else if(value.status==="withdrawn"){
   setNotice("此物理对象曾撤销人工补录，历史仍保留。本版暂不支持再次人工补录；若后续自动识别，可直接使用已有候选。");
  }else if(value.status==="ambiguous"||value.status==="uncertain"){
   setNotice("已有同物或同位置的候选，尚不能可靠判断是否相同。请先核对现有记录或更新盘点，不重复添加。");
  }else throw malformed();
 }
 async function pick(kind:"file"|"directory"){
  if(running.current)return;
  running.current=true;setBusy(true);setNotice("");setExisting(null);setPlan(null);token.current=null;
  try{
   const value=await invoke<Json>("choose_manual_item",{kind});
   if(!obj(value))throw malformed();
   if(value.status==="canceled"){setNotice("已取消选择，未添加任何记录。");return}
   if(value.status!=="ready"){showDuplicate(value);return}
   if(!digest(value.selection_token)||typeof value.path!=="string"||typeof value.default_name!=="string"||
      !count(value.expected_revision)||typeof value.is_file!=="boolean")throw malformed();
   token.current=value.selection_token;setPlan({path:value.path,revision:value.expected_revision,file:value.is_file});
   setName(value.default_name.slice(0,120));setCategory("unclassified");
  }catch(e){setNotice(message(e))}
  finally{running.current=false;setBusy(false)}
 }
 async function cancel(){
  if(running.current)return;
  running.current=true;setBusy(true);
  try{if(token.current)await rpc("scope.simple_cancel_manual_add",{selection_token:token.current})}
  catch(e){setNotice(message(e));return}
  finally{running.current=false;setBusy(false)}
  token.current=null;setPlan(null);setExisting(null);setNotice("");setOpen(false);
 }
 async function save(){
  if(!token.current||!plan||!name.trim()||name.trim().length>120||running.current)return;
  running.current=true;setBusy(true);setNotice("");
  try{
   const value=await rpc("scope.simple_add_manual",{selection_token:token.current,display_name:name.trim(),category,expected_revision:plan.revision,confirm:true});
   if(!obj(value))throw malformed();
   token.current=null;setPlan(null);
   if(value.status!=="added"){showDuplicate(value);return}
   if(!digest(value.candidate_id)||value.category!==category||!count(value.global_revision))throw malformed();
   setOpen(false);onAdded(value.candidate_id,category);
  }catch(e){token.current=null;setPlan(null);setNotice(message(e)+" 请重新选择对象。")}
  finally{running.current=false;setBusy(false)}
 }
 if(!open)return <button type="button" disabled={!ready} onClick={()=>setOpen(true)}>手动添加漏识</button>;
 return <section className="card" aria-label="手动添加漏识向导">
  <h3>手动添加漏识</h3>
  <p>选择已有本机文件或目录，只登记位置和类别；不扫描内容、不执行、不复制移动或删除。</p>
  {!plan&&<div className="actions"><button type="button" disabled={busy} onClick={()=>void pick("file")}>选择文件</button>
   <button type="button" disabled={busy} onClick={()=>void pick("directory")}>选择目录</button></div>}
  {plan&&<><p>{plan.file?"文件":"目录"}：{plan.path}</p><div className="actions">
   <label>显示名称<input value={name} maxLength={120} onChange={e=>setName(e.target.value)} disabled={busy}/></label>
   <label>类别<select value={category} disabled={busy} onChange={e=>{if(isManualCategory(e.target.value))setCategory(e.target.value)}}>{Object.entries(manualLabels).map(([k,label])=><option key={k} value={k}>{label}</option>)}</select></label>
   <button type="button" disabled={busy||!name.trim()} onClick={()=>void save()}>确认添加</button></div></>}
  {notice&&<p role="status">{notice}</p>}
  {existing&&<div><p>已有位置：{existing.path}</p><button type="button" disabled={busy} onClick={()=>{setOpen(false);onLocate(existing.id)}}>查看已有条目</button></div>}
  <button type="button" disabled={busy} onClick={()=>void cancel()}>取消添加</button>
 </section>;
}


type UndoPlan={candidateId:string;target:number;revision:number;kind:string;name:string;path:string;before:string|null;after:string;automatic:string|null};
const undoKinds:Record<string,string>={category:"改类别",visibility:"忽略或恢复",manual_add:"手动添加漏识",manual_category:"改类别",manual_visibility:"忽略或恢复"};
function undoActionLabel(kind:string,after?:string){
 if((kind==="visibility"||kind==="manual_visibility")&&after!==undefined)return after==="1"?"忽略":"恢复显示";
 return undoKinds[kind]??"人工操作";
}
function undoValue(kind:string,value:string|null,automatic:string|null){
 if(kind==="manual_add"&&value===null)return "未人工补录";
 if(kind==="visibility"||kind==="manual_visibility")return value==="1"?"已忽略":"正常显示";
 if(value===null)return automatic?"按当前自动类别（"+(isManualCategory(automatic)?manualLabels[automatic]:categoryLabel(automatic as Category))+"）":"按自动识别显示";
 return isManualCategory(value)?manualLabels[value]:value;
}
function UndoRecentAction({ready,onUndone}:{ready:boolean;onUndone:()=>void}){
 const [plan,setPlan]=useState<UndoPlan|null>(null),[busy,setBusy]=useState(false),[notice,setNotice]=useState(""),[history,setHistory]=useState("");
 const active=useRef(false);
 async function preview(){
  if(active.current)return;active.current=true;setBusy(true);setPlan(null);setNotice("");
  try{
   const r=await rpc("scope.simple_undo_preview",{});
   if(!obj(r)||typeof r.available!=="boolean")throw malformed();
   const previous=r.last_undo;
   if(obj(previous)&&typeof previous.kind==="string"&&count(previous.target_revision)&&digest(previous.candidate_id)){
    const name=typeof previous.name==="string"?previous.name:"条目 "+previous.candidate_id.slice(0,8);
    setHistory("上次撤销："+undoActionLabel(previous.kind)+" · "+name+"（原操作 #"+previous.target_revision+"）。历史已保留。");
   }else setHistory("");
   if(!r.available){setNotice(typeof r.reason==="string"?r.reason:"没有可以撤销的人工操作。");return}
   if(!digest(r.candidate_id)||!count(r.target_revision)||!count(r.expected_revision)||r.target_revision===0||r.expected_revision<r.target_revision||
      typeof r.kind!=="string"||!Object.hasOwn(undoKinds,r.kind)||typeof r.name!=="string"||typeof r.path!=="string"||
      (r.before!==null&&typeof r.before!=="string")||typeof r.after!=="string"||
      (r.automatic_category!==null&&typeof r.automatic_category!=="string"))throw malformed();
   setPlan({candidateId:r.candidate_id,target:r.target_revision,revision:r.expected_revision,kind:r.kind,name:r.name,path:r.path,before:r.before,after:r.after,automatic:r.automatic_category});
  }catch(e){setNotice(message(e))}
  finally{active.current=false;setBusy(false)}
 }
 async function confirm(){
  if(!plan||active.current)return;active.current=true;setBusy(true);setNotice("");
  try{
   const r=await rpc("scope.simple_undo_recent",{candidate_id:plan.candidateId,target_revision:plan.target,expected_revision:plan.revision,confirm:true});
   if(!obj(r)||r.undone!==true||r.candidate_id!==plan.candidateId||r.target_revision!==plan.target||
      r.kind!==plan.kind||!count(r.global_revision)||r.global_revision!==plan.revision+1)throw malformed();
   setHistory("上次撤销："+undoActionLabel(plan.kind,plan.after)+" · "+plan.name+"（原操作 #"+plan.target+"）。历史已保留。");
   setNotice("已撤销最近操作。仅更新项目库，未删除本机文件。");setPlan(null);onUndone();
  }catch(e){setNotice(message(e));setPlan(null)}
  finally{active.current=false;setBusy(false)}
 }
 return <section aria-label="撤销人工操作">
  {!plan?<button type="button" disabled={!ready||busy} onClick={()=>void preview()}>撤销最近操作</button>:
   <div className="card" aria-label="确认撤销人工操作">
    <h3>撤销：{undoActionLabel(plan.kind,plan.after)}</h3>
    <p>对象：{plan.name}</p><p>位置：{plan.path}</p>
    {plan.kind==="manual_add"?<p>撤销人工补录将该人工条目移出项目库。已有自动识别证据仍保留；文件及原操作记录不删除。</p>:
     <p>从 {undoValue(plan.kind,plan.after,plan.automatic)} 恢复到 {undoValue(plan.kind,plan.before,plan.automatic)}。</p>}
    <p>只撤销最近这一条人工操作，确认前会核对当前对象与项目库。</p>
    <div className="actions"><button type="button" disabled={busy} onClick={()=>void confirm()}>确认撤销</button>
     <button type="button" disabled={busy} onClick={()=>{setPlan(null);setNotice("已取消撤销，未更改项目库。")}}>取消撤销</button></div>
   </div>}
  {history&&<p>{history}</p>}
  {notice&&<p role="status">{notice}</p>}
 </section>
}


type BatchFailure={id:string;name:string;error_code:string;message:string};
type BatchPlan={ids:string[];target:ManualCategory;revision:number;digest:string;eligible:number;failed:BatchFailure[]};
function batchFailures(v:unknown):BatchFailure[]{
 if(!Array.isArray(v))throw malformed();
 return v.map(f=>{
  if(!obj(f)||!digest(f.id)||typeof f.name!=="string"||typeof f.error_code!=="string"||typeof f.message!=="string")throw malformed();
  return {id:f.id,name:f.name,error_code:f.error_code,message:f.message};
 });
}
function checkBatchPartition(ids:string[],success:unknown,failed:BatchFailure[]){
 if(!Array.isArray(success)||success.some(i=>!obj(i)||!digest(i.id)||typeof i.name!=="string"))throw malformed();
 const found=[...success.map(i=>i.id),...failed.map(f=>f.id)];
 if(found.length!==ids.length||new Set(found).size!==ids.length||ids.some(id=>!found.includes(id)))throw malformed();
}
function BatchCategoryUndo({ready,onUndone}:{ready:boolean;onUndone:()=>void}){
 const [plan,setPlan]=useState<{id:string;revision:number;target:ManualCategory;count:number}|null>(null),[notice,setNotice]=useState(""),[busy,setBusy]=useState(false);
 const active=useRef(false);
 async function preview(){
  if(active.current)return;active.current=true;setBusy(true);setNotice("");setPlan(null);
  try{
   const r=await rpc("scope.simple_batch_category_undo_preview",{});
   if(!obj(r)||typeof r.available!=="boolean")throw malformed();
   if(!r.available){setNotice(typeof r.reason==="string"?r.reason:"没有可以撤销的批量改类别。");return}
   if(typeof r.batch_id!=="string"||!/^([0-9a-f]{32})$/.test(r.batch_id)||!count(r.expected_revision)||!isManualCategory(r.category)||!count(r.count)||r.count<1||r.count>500)throw malformed();
   setPlan({id:r.batch_id,revision:r.expected_revision,target:r.category,count:r.count});
  }catch(e){setNotice(message(e))}finally{active.current=false;setBusy(false)}
 }
 async function undo(){
  if(active.current||!plan)return;active.current=true;setBusy(true);setNotice("");
  try{
   const r=await rpc("scope.simple_batch_category_undo",{batch_id:plan.id,expected_revision:plan.revision,confirm:true});
   if(!obj(r)||r.undone_batch!==plan.id||r.restored_count!==plan.count||r.global_revision!==plan.revision+plan.count)throw malformed();
   setNotice("已整批撤销 "+plan.count+" 项类别更改，恢复更改前的人工决定。未改动文件。");setPlan(null);onUndone();
  }catch(e){setNotice(message(e));setPlan(null)}finally{active.current=false;setBusy(false)}
 }
 return <section aria-label="撤销批量改类别">
  {!plan?<button type="button" disabled={!ready||busy} onClick={()=>void preview()}>撤销最近批量改类别</button>:
   <div className="card" aria-label="确认整批撤销">
    <p>将最近一批改为「{manualLabels[plan.target]}」的 {plan.count} 项恢复到此前类别。若随后有新编辑或对象无法核对，整批不会撤销。</p>
    <div className="actions"><button disabled={busy} onClick={()=>void undo()}>确认整批撤销</button><button disabled={busy} onClick={()=>{setPlan(null);setNotice("已取消撤销，未修改项目库。")}}>取消整批撤销</button></div>
   </div>}
  {notice&&<p role="status">{notice}</p>}
 </section>
}

type VisibilityPlan={ids:string[];ignored:boolean;revision:number;digest:string;eligible:number;skipped:number;failed:BatchFailure[]};
function BatchVisibilityUndo({ready,onUndone}:{ready:boolean;onUndone:()=>void}){
 const [plan,setPlan]=useState<{id:string;revision:number;ignored:boolean;count:number}|null>(null),[notice,setNotice]=useState(""),[busy,setBusy]=useState(false);
 const active=useRef(false);
 async function preview(){
  if(active.current)return;active.current=true;setBusy(true);setNotice("");setPlan(null);
  try{
   const r=await rpc("scope.simple_batch_visibility_undo_preview",{});
   if(!obj(r)||typeof r.available!=="boolean")throw malformed();
   if(!r.available){setNotice(typeof r.reason==="string"?r.reason:"没有可以撤销的批量忽略或恢复。");return}
   if(typeof r.batch_id!=="string"||!/^([0-9a-f]{32})$/.test(r.batch_id)||!count(r.expected_revision)||typeof r.ignored!=="boolean"||!count(r.count)||r.count<1||r.count>500)throw malformed();
   setPlan({id:r.batch_id,revision:r.expected_revision,ignored:r.ignored,count:r.count});
  }catch(e){setNotice(message(e))}finally{active.current=false;setBusy(false)}
 }
 async function undo(){
  if(active.current||!plan)return;active.current=true;setBusy(true);setNotice("");
  try{
   const r=await rpc("scope.simple_batch_visibility_undo",{batch_id:plan.id,expected_revision:plan.revision,confirm:true});
   if(!obj(r)||r.undone_batch!==plan.id||r.restored_count!==plan.count||r.global_revision!==plan.revision+plan.count)throw malformed();
   setNotice("已整批撤销 "+plan.count+" 项"+(plan.ignored?"忽略":"恢复")+"，恢复此前显示决定。未改动文件。");setPlan(null);onUndone();
  }catch(e){setNotice(message(e));setPlan(null)}finally{active.current=false;setBusy(false)}
 }
 return <section aria-label="撤销批量忽略或恢复">
  {!plan?<button type="button" disabled={!ready||busy} onClick={()=>void preview()}>撤销最近批量忽略或恢复</button>:
   <div className="card" aria-label="确认整批撤销显示决定">
    <p>将最近一批{plan.ignored?"忽略":"恢复显示"}的 {plan.count} 项恢复到此前显示决定；此后有新编辑则不覆盖。</p>
    <div className="actions"><button disabled={busy} onClick={()=>void undo()}>确认整批撤销显示决定</button><button disabled={busy} onClick={()=>{setPlan(null);setNotice("已取消撤销，未修改项目库。")}}>取消整批撤销显示决定</button></div>
   </div>}
  {notice&&<p role="status">{notice}</p>}
 </section>
}

export function UnclassifiedLibrary({ready,visible,category="unclassified",onCategoryChange}:{ready:boolean;visible:boolean;category?:Category;onCategoryChange?:(category:Category)=>void}){
 const [{rows,drives,revision},setListing]=useState<LibraryListing>({rows:[],drives:[],revision:0});
 const [drive,setDrive]=useState("");
 const [batchOpen,setBatchOpen]=useState(false),[batchSelected,setBatchSelected]=useState<Set<string>>(()=>new Set());
 const [batchMode,setBatchMode]=useState<"category"|"visibility">("category");
 const [visibilityPlan,setVisibilityPlan]=useState<VisibilityPlan|null>(null);
 const [batchTarget,setBatchTarget]=useState<ManualCategory|"">(""),[batchPlan,setBatchPlan]=useState<BatchPlan|null>(null),[batchBusy,setBatchBusy]=useState(false);
 const [batchNotice,setBatchNotice]=useState(""),[batchFailed,setBatchFailed]=useState<BatchFailure[]>([]);
 const batchActive=useRef(false);
 const batchAnchor=useRef<string|null>(null);

 const [status,setStatus]=useState(""),[loading,setLoading]=useState(false),[refresh,setRefresh]=useState(0);
 const [entryRefreshing,setEntryRefreshing]=useState(false),entryRefreshSequence=useRef(0);
 const [selectedId,setSelectedId]=useState<string|null>(null);
 const [locate,setLocate]=useState<{id:string;category:Category}|null>(null);
 const [navigation,setNavigation]=useState<{id:string;category:Category;inDetail:boolean}|null>(null);
 const detailHeading=useRef<HTMLHeadingElement>(null),selectedButton=useRef<HTMLButtonElement>(null);
 const tableWrap=useRef<HTMLDivElement>(null);
 const listScroll=useRef({x:0,y:0,tableLeft:0}),restoreList=useRef(false);
 const [searches,setSearches]=useState<Partial<Record<Category,string>>>({});
 const searchInput=useRef<HTMLInputElement>(null);
 const search=searches[category]??"";
 const setSearch=(value:string)=>setSearches(previous=>({...previous,[category]:value}));
 // Re-read eligibility after a successful existing manual decision without
 // unmounting its detail/actions or losing the just-saved receipt.
 function refreshEntryEligibility(){
  const sequence=++entryRefreshSequence.current;setEntryRefreshing(true);
  void rpc("scope.simple_list",{}).then(value=>{
   const fresh=displayRows(value);
   setListing(current=>fresh.revision>=current.revision?fresh:current);
  }).catch(e=>setStatus(message(e))).finally(()=>{
   if(sequence===entryRefreshSequence.current)setEntryRefreshing(false);
  });
 }
 useEffect(()=>{
  if(!ready||!visible)return;
  let active=true;setListing(listing=>({...listing,rows:[]}));setLoading(true);setStatus("正在读取本地项目库…");
  void rpc("scope.simple_list",{}).then(value=>{
    const listing=displayRows(value);if(active){setListing(listing);setStatus(listing.rows.length?"":"暂无候选。回首页开始盘点。");}
  }).catch(e=>{if(active)setStatus(message(e));}).finally(()=>{if(active)setLoading(false);});
  return()=>{active=false;};
 },[ready,visible,refresh]);
 const project=category==="project",installed=category==="installed",component=category==="component",archive=category==="archive",model=category==="model",resource=category==="resource",bundle=category==="bundle",independent=category==="independent";
 const ignoredView=category==="ignored";
 const label=ignoredView?"已忽略":project?"开发项目":independent?"独立软件":installed?"已安装软件（自动）":component?"配套组件（辅助）":archive?"安装包及归档":model?"AI 模型":resource?"资料与资源":bundle?"整合包":"未分类";
 const effective=(row:DisplayRow):Category=>row.exclusiveComponent?.state==="active"?"component":isPinned(row)?"independent":row.manualCategory??row.automaticEffective??row.category;
 const hiddenCount=rows.filter(row=>row.manualIgnored===true).length;
 const websiteDelivery=(row:DisplayRow)=>row.projectDeliveries?.find(e=>e.state==="active"&&e.side==="website");
 const activeWebsites=rows.filter(row=>!row.manualIgnored&&websiteDelivery(row)).length;
 const mainWebsite=(row:DisplayRow)=>row.projectDeliveries?.find(e=>e.state==="active"&&e.side==="main");
 const deliveryPeer=(row:DisplayRow)=>{const e=mainWebsite(row);return e?rows.find(r=>r.id===e.websiteId):undefined;};
 const softwareMember=(row:DisplayRow)=>row.softwareMerges?.find(e=>e.state==="active"&&e.side==="member");
 const softwareMain=(row:DisplayRow)=>row.softwareMerges?.find(e=>e.state==="active"&&e.side==="main");
 const softwarePeer=(row:DisplayRow)=>{const edge=softwareMain(row);return edge?rows.find(r=>r.id===edge.memberId):undefined;};
 const mergedSoftware=rows.filter(r=>!r.manualIgnored&&softwareMember(r)).length;
 const totals=rows.reduce((counts,row)=>{if(row.manualIgnored===true||websiteDelivery(row)||softwareMember(row))return counts; const key=effective(row);counts[key]=(counts[key]??0)+1;return counts;},{} as Partial<Record<Category,number>>);
 const attachedCount=rows.filter(row=>row.manualIgnored!==true&&row.exclusiveComponent?.state==="active").length;
 const tally=rows.length?("已保存 "+(rows.length-hiddenCount-attachedCount-activeWebsites-mergedSoftware)+" 组可见主项及其他候选，另有 "+attachedCount+" 组专属配套（不重复计主项）"+(activeWebsites?"，另有 "+activeWebsites+" 个网站交付物（已计入主项目）":"")+(mergedSoftware?"，另有 "+mergedSoftware+" 个软件版本位置（已计入主项）":"")+"，分类统计： "+(["project","independent","installed","component","archive","model","resource","bundle","unclassified"] as const)
    .map(key=>(key==="project"?manualLabels.project:categoryLabel(key))+" "+(totals[key]??0)+" "+(key==="model"?"个主项":key==="archive"?"个":"组")).join("，")+"；已忽略 "+hiddenCount+" 组"):status;
 const rowLabel=(row:DisplayRow)=>row.exclusiveComponent?.state==="active"?"配套组件（人工归属）":isPinned(row)?"独立软件（已锁定）":row.manualAdded?manualLabels[row.manualCategory??"unclassified"]+"（人工添加）":row.manualCategory?manualLabels[row.manualCategory]+"（人工）":
    row.portableStatement?"独立软件 · "+(row.historical?"上次便携声明":"便携（本地声明）"):row.condaTool?"独立软件 · Conda 工具":row.category==="independent"?(row.historical?"独立软件 · 已保存安装线索":"独立软件 · 已安装"):categoryLabel(effective(row));
 const recognitionBasis=(r:DisplayRow)=>{
  if(r.manualAdded)return "人工添加（未自动核实）"+((r.automaticMatches?.length??0)>0?" · 已保留后来自动识别证据":"");
  const basis=r.archiveBasis??r.projectBasis;
  if(r.automaticEffective&&r.additionalCollection)
   return (r.additionalCollection.observation?.state==="observed"?"同一目录的当前自动集合证据：":"同一目录保存的自动集合证据：")+categoryLabel(r.automaticEffective)+" · 原线索："+(basis??r.family);
  if(basis!==undefined)return basis;
  if(r.category==="project")return r.historical?"上次已验证 Python 结构":"Python 源码与依赖结构已验证";
  if(!r.installedBasis)return r.family+" · "+r.members+" 条";
  return (r.historical?"以前核对":"本盘最近保存核对")+"安装注册位置 · "+r.installedBasis+
    (r.mainEntry?" · 主入口："+r.mainEntry+"（未执行）":"")+
    (r.category==="component"?" · "+r.componentReason+" · 规则来源："+r.componentSource:"");
 };
 const rowBasis=(r:DisplayRow)=>(isPinned(r)?"保持独立 · ":r.independentPins?.some(e=>e.state==="conflict")?"旧独立锁待核 · ":"")+(softwareMain(r)?"同一软件 · 两个位置（人工确认） · ":r.softwareMerges?.some(e=>e.state==="conflict")?"旧软件合并关系待核 · ":"")+(mainWebsite(r)?"一个项目 · 软件及网站交付物 · ":r.projectDeliveries?.some(e=>e.state==="conflict")?"旧项目交付关系待核 · ":"")+(r.exclusiveComponent?.state==="active"?"人工专属配套 · "+r.exclusiveComponent.ownerPath+" · ":r.exclusiveComponent?.state==="conflict"?"旧专属归属待核 · ":"")+(r.crossScopeConflict?"跨范围证据/人工记录需核对 · ":"")+(r.modelVersions?recognitionBasis(r):r.manualAdded?recognitionBasis(r):observationShort(r.observation)+" · "+recognitionBasis(r));
 const searchBasis=ignoredView||archive||installed||component||category==="unclassified";
 const query=search.trim().toLowerCase();
 const pathQuery=query.replaceAll("\\","/");
 const registered=(r:DisplayRow)=>r.category==="installed"||(r.category==="independent"&&!r.condaTool&&!r.portableStatement);
 const shown=rows.filter(r=>(ignoredView?r.manualIgnored===true:r.manualIgnored!==true&&!websiteDelivery(r)&&!softwareMember(r)&&(installed?(r.exclusiveComponent?.state!=="active"&&(registered(r)||r.automaticMatches?.some(registered)||(softwarePeer(r)&&registered(softwarePeer(r)!)))):component?(!isPinned(r)&&(r.exclusiveComponent?.state==="active"||r.category==="component"||r.automaticMatches?.some(a=>a.category==="component"))):effective(r)===category||(independent&&softwarePeer(r)&&effective(softwarePeer(r)!)==="independent")))&&
    (!drive||r.drive===drive||r.exclusiveComponents?.some(e=>e.state==="active"&&savedDrive(e.childPath)===drive)||(mainWebsite(r)&&savedDrive(mainWebsite(r)!.websitePath)===drive)||(softwareMain(r)&&savedDrive(softwareMain(r)!.memberPath)===drive))&&(!query||
    [r.path,...(r.aliasPaths??[]),...(r.independentPinHistory??[]).map(e=>e.path),...(softwareMain(r)?[softwareMain(r)!.memberPath,...(softwarePeer(r)?.aliasPaths??[])]:[]),...(mainWebsite(r)?[mainWebsite(r)!.websitePath,...(deliveryPeer(r)?.aliasPaths??[])]:[]),...(r.exclusiveComponents??[]).filter(e=>e.state==="active").map(e=>e.childPath)].some(path=>path.toLowerCase().replaceAll("\\","/").includes(pathQuery))||
    [r.name,softwarePeer(r)?.name,softwarePeer(r)?.softwareMergeVersion,softwareMain(r)?.memberVersion,deliveryPeer(r)?.name,r.modelFormat,r.modelQuantization,r.family,r.mainEntry,r.installedBasis,r.projectLanguage,r.projectEntry,r.projectBasis,...(r.modelVersions??[]).flatMap(m=>[m.name,m.modelQuantization]),...(r.automaticMatches??[]).map(a=>a.name),...(r.exclusiveComponents??[]).filter(e=>e.state==="active").map(e=>rows.find(x=>x.id===e.childId)?.name)].some(text=>text?.toLowerCase().includes(query))||
    searchBasis&&rowBasis(r).toLowerCase().includes(query)));
 const current=ready&&visible&&navigation?.category===category?navigation:null;
 const target=shown.find(row=>row.id===current?.id);
 const detail=current?.inDetail?rows.find(row=>row.id===current.id):undefined;
 const detailId=detail?.id;
 const intro=useRef<HTMLDivElement>(null);
 usePanelEntrance(intro,detailId);
 const selectionVisible=shown.some(row=>row.id===selectedId);
 const visibilityEligible=shown.filter(row=>row.categoryEditable===true&&!row.modelVersions);
 const eligibleBatch=batchMode==="visibility"?visibilityEligible:category==="unclassified"?shown.filter(row=>row.categoryEditable===true):[];
 const awaitingPlan=!!batchPlan||!!visibilityPlan;
 const visibilityIgnored=!ignoredView;
 const visibilityLabel=visibilityIgnored?"忽略":"恢复显示";
 const eligibleIds=new Set(eligibleBatch.map(row=>row.id));
 const batchIds=[...batchSelected].filter(id=>eligibleIds.has(id)).sort();
 const batchScope=JSON.stringify([category,drive,search,revision,ready,visible]);const batchScopeRef=useRef(batchScope);batchScopeRef.current=batchScope;
 // No hidden selections: changing the query, disk or listing revision clears
 // the proposal. Going into/out of details without a filter change retains it.
 useEffect(()=>{batchAnchor.current=null;setBatchSelected(new Set());setBatchPlan(null);setVisibilityPlan(null)},[drive,search,revision,category]);
 useEffect(()=>{setBatchOpen(false);setBatchMode("category");setBatchSelected(new Set());setBatchPlan(null);setVisibilityPlan(null);setBatchNotice("");setBatchFailed([])},[category,ready,visible]);
 function toggleBatch(row:DisplayRow,checked:boolean){
  if(batchBusy||awaitingPlan||!eligibleIds.has(row.id))return;
  if(batchMode==="visibility")batchAnchor.current=row.id;
  setBatchSelected(prior=>{
   const next=new Set([...prior].filter(id=>eligibleIds.has(id)));
   if(checked&&next.size<500)next.add(row.id);else if(!checked)next.delete(row.id);
   return next;
  });
 }
 function visibilityRange(row:DisplayRow){
  if(!batchOpen||batchMode!=="visibility"||batchBusy||awaitingPlan||!eligibleIds.has(row.id))return;
  const from=eligibleBatch.findIndex(r=>r.id===batchAnchor.current),to=eligibleBatch.findIndex(r=>r.id===row.id);
  if(from<0){toggleBatch(row,true);return}
  const interval=eligibleBatch.slice(Math.min(from,to),Math.max(from,to)+1).map(r=>r.id);
  const union=new Set([...batchIds,...interval]);
  if(union.size>500){setBatchNotice("每批最多 500 项，请缩小选择范围。");return}
  setBatchSelected(union);
 }
 function visibilityAll(){
  if(batchBusy||awaitingPlan)return;
  if(eligibleBatch.length>500){setBatchNotice("当前筛选超过 500 项，请缩小选择范围。");return}
  setBatchSelected(new Set(eligibleBatch.map(r=>r.id)));
 }
 function startBatch(mode:"category"|"visibility"){
  batchAnchor.current=null;
  setBatchMode(mode);setBatchOpen(true);setBatchSelected(new Set());setBatchPlan(null);setVisibilityPlan(null);setBatchNotice("");setBatchFailed([]);
 }
 function exitBatch(){
  setBatchOpen(false);setBatchSelected(new Set());setBatchPlan(null);setVisibilityPlan(null);setBatchNotice("已取消/退出批量选择。");setBatchFailed([]);
 }
 async function previewVisibility(override?:string[]){
  const ids=override??batchIds;
  if(batchMode!=="visibility"||!ids.length||ids.length>500||ids.some(id=>!eligibleIds.has(id))||batchActive.current||loading)return;
  batchActive.current=true;setBatchBusy(true);setBatchNotice("");setBatchFailed([]);
  const ignored=visibilityIgnored,expected=revision,scope=batchScope;
  try{
   const r=await rpc("scope.simple_batch_visibility_preview",{candidate_ids:ids,ignored,expected_revision:expected});
   if(!obj(r)||!digest(r.digest)||r.expected_revision!==expected||r.ignored!==ignored||!Array.isArray(r.candidate_ids)||JSON.stringify(r.candidate_ids)!==JSON.stringify(ids)||!Array.isArray(r.eligible)||!Array.isArray(r.skipped))throw malformed();
   const failed=batchFailures(r.failed);checkBatchPartition(ids,[...r.eligible,...r.skipped],failed);
   if(batchScopeRef.current===scope)setVisibilityPlan({ids,ignored,revision:expected,digest:r.digest,eligible:r.eligible.length,skipped:r.skipped.length,failed});
  }catch(e){setBatchNotice(message(e))}finally{batchActive.current=false;setBatchBusy(false)}
 }
 async function applyVisibility(){
  const plan=visibilityPlan;
  if(!plan||!plan.eligible||batchActive.current||loading)return;
  if(plan.revision!==revision||plan.ignored!==visibilityIgnored||JSON.stringify(plan.ids)!==JSON.stringify(batchIds)){setVisibilityPlan(null);setBatchNotice("选择或项目库已变化，请重新预览。");return}
  batchActive.current=true;setBatchBusy(true);setBatchNotice("");
  try{
   const r=await rpc("scope.simple_batch_visibility_apply",{candidate_ids:plan.ids,ignored:plan.ignored,expected_revision:plan.revision,digest:plan.digest,confirm:true});
   if(!obj(r)||r.ignored!==plan.ignored||!Array.isArray(r.succeeded)||!Array.isArray(r.skipped)||!count(r.global_revision)||r.global_revision!==plan.revision+r.succeeded.length||
      (r.succeeded.length>0&&(typeof r.batch_id!=="string"||!/^([0-9a-f]{32})$/.test(r.batch_id)||typeof r.restore_point_id!=="string"))||
      (!r.succeeded.length&&(r.batch_id!==null||r.restore_point_id!==null)))throw malformed();
   const failed=batchFailures(r.failed);checkBatchPartition(plan.ids,[...r.succeeded,...r.skipped],failed);
   setBatchFailed(failed);setBatchNotice("批量"+(plan.ignored?"忽略":"恢复显示")+"：成功 "+r.succeeded.length+" 项，已是目标状态 "+r.skipped.length+" 项，未更改 "+failed.length+" 项。"+(r.succeeded.length?"可整批撤销。":"没有保存新决定。")+" 未改动文件。");
   setBatchSelected(new Set());setVisibilityPlan(null);setRefresh(x=>x+1);
  }catch(e){setBatchNotice(message(e)+" 请刷新后核对结果。");setVisibilityPlan(null)}
  finally{batchActive.current=false;setBatchBusy(false)}
 }
 async function previewBatchCategory(){
  if(!batchTarget||batchTarget==="unclassified"||!batchIds.length||batchActive.current||loading)return;
  batchActive.current=true;setBatchBusy(true);setBatchNotice("");setBatchFailed([]);
  const ids=batchIds,target=batchTarget,expected=revision,scope=batchScope;
  try{
   const r=await rpc("scope.simple_batch_category_preview",{candidate_ids:ids,category:target,expected_revision:expected});
   if(!obj(r)||!digest(r.digest)||r.expected_revision!==expected||r.category!==target||!Array.isArray(r.candidate_ids)||JSON.stringify(r.candidate_ids)!==JSON.stringify(ids)||!Array.isArray(r.eligible))throw malformed();
   const failed=batchFailures(r.failed);checkBatchPartition(ids,r.eligible,failed);
   if(batchScopeRef.current===scope)setBatchPlan({ids,target,revision:expected,digest:r.digest,eligible:r.eligible.length,failed});
  }catch(e){setBatchNotice(message(e))}finally{batchActive.current=false;setBatchBusy(false)}
 }
 async function applyBatchCategory(){
  const plan=batchPlan;
  if(!plan||!plan.eligible||batchActive.current||loading)return;
  if(plan.revision!==revision||plan.target!==batchTarget||JSON.stringify(plan.ids)!==JSON.stringify(batchIds)){setBatchPlan(null);setBatchNotice("选择或项目库已变化，请重新预览。");return}
  batchActive.current=true;setBatchBusy(true);setBatchNotice("");
  try{
   const r=await rpc("scope.simple_batch_category_apply",{candidate_ids:plan.ids,category:plan.target,expected_revision:plan.revision,digest:plan.digest,confirm:true});
   if(!obj(r)||r.category!==plan.target||!Array.isArray(r.succeeded)||!count(r.global_revision)||r.global_revision!==plan.revision+r.succeeded.length||
      (r.succeeded.length>0&&(typeof r.batch_id!=="string"||!/^([0-9a-f]{32})$/.test(r.batch_id)||typeof r.restore_point_id!=="string"))||
      (!r.succeeded.length&&r.batch_id!==null))throw malformed();
   const failed=batchFailures(r.failed);checkBatchPartition(plan.ids,r.succeeded,failed);
   setBatchFailed(failed);setBatchNotice("批量改类别：成功 "+r.succeeded.length+" 项，未更改 "+failed.length+" 项。"+(r.succeeded.length?"已保存人工决定，可整批撤销。":"没有保存新的类别决定。")+" 未改动文件。");
   setBatchSelected(new Set());setBatchPlan(null);setRefresh(x=>x+1);
  }catch(e){setBatchNotice(message(e)+" 请刷新后核对结果。");setBatchPlan(null)}
  finally{batchActive.current=false;setBatchBusy(false)}
 }

 useEffect(()=>{setNavigation(null);setSelectedId(null);},[ready,visible,category]);
 useEffect(()=>{
  if(loading)return;
  if(current&&!target&&!detail)setNavigation(null);
  if(selectedId&&!selectionVisible)setSelectedId(null);
 },[loading,current,target,detail,selectedId,selectionVisible]);
 useEffect(()=>{
  if(!locate||loading||category!==locate.category)return;
  const located=rows.find(r=>r.id===locate.id||r.modelVersions?.some(m=>m.id===locate.id));
  if(located){
   setSelectedId(located.id);setNavigation({id:located.id,category,inDetail:true});setLocate(null);
  }
 },[locate,loading,category,rows]);
 function locateItem(id:string,cat?:Category){
  const row=rows.find(r=>r.id===id||r.modelVersions?.some(m=>m.id===id));
  const delivery=row&&websiteDelivery(row),merged=row&&softwareMember(row);
  const main=merged?rows.find(r=>r.id===merged.mainId):undefined;
  const target=delivery?"project":main?effective(main):cat??(row?.manualIgnored?"ignored":row?effective(row):"unclassified");
  setDrive("");setSearches(prior=>({...prior,[target]:""}));setLocate({id:delivery?.mainId??merged?.mainId??id,category:target});
  if(target!==category)onCategoryChange?.(target);
  setRefresh(x=>x+1);
 }
 useLayoutEffect(()=>{
  if(detailId){
   window.scrollTo(0,0);
   detailHeading.current?.focus({preventScroll:true});
  }else if(restoreList.current){
   restoreList.current=false;
   selectedButton.current?.focus({preventScroll:true});
   if(tableWrap.current)tableWrap.current.scrollLeft=listScroll.current.tableLeft;
   window.scrollTo(listScroll.current.x,listScroll.current.y);
  }
 },[detailId]);
 function openDetail(row:DisplayRow){
  if(!ready||!visible||loading)return;
  listScroll.current={x:window.scrollX,y:window.scrollY,tableLeft:tableWrap.current?.scrollLeft??0};
  setSelectedId(row.id);
  setNavigation({id:row.id,category,inDetail:true});
 }
 function returnToList(){
  if(!current||!detail)return;
  restoreList.current=true;
  setNavigation({...current,inDetail:false});
 }
 return <>
  <nav className="actions candidate-navigation" aria-label="项目库详情导航">
   <button type="button" disabled={!detail} onClick={returnToList}>后退</button>
   <button type="button" disabled={!!detail||!target||loading} onClick={()=>{if(target)openDetail(target);}}>前进</button>
  </nav>
  <div className="ordinary-undo-tools">
  <UndoRecentAction ready={ready&&visible&&!loading&&!entryRefreshing} onUndone={()=>{setNavigation(null);setSelectedId(null);setRefresh(x=>x+1)}}/>
  <BatchCategoryUndo ready={ready&&visible&&!loading&&!entryRefreshing&&!batchBusy&&!awaitingPlan} onUndone={()=>{setNavigation(null);setSelectedId(null);setRefresh(x=>x+1)}}/>
  <BatchVisibilityUndo ready={ready&&visible&&!loading&&!entryRefreshing&&!batchBusy&&!awaitingPlan} onUndone={()=>{setNavigation(null);setSelectedId(null);setRefresh(x=>x+1)}}/>
  </div>
  {detail?<section className="card candidate-detail" aria-label="候选详情">
   <div ref={intro} className="detail-intro">
   <h2 ref={detailHeading} tabIndex={-1}>{detail.name}</h2>
   {entryRefreshing&&<p role="status">正在更新此对象的入口资格，请稍候。</p>}
   <CopyPath key={detail.path} path={detail.path}/>
   </div>
   {detail.modelVersions&&detail.modelGroup?<section aria-label="模型量化版本">
    <p>作为一个模型主项显示；保留各文件的独立记录。模型身份根据 GGUF 声明及张量结构核对，不表示权重相同。</p>
    <dl><dt>架构</dt><dd>{detail.modelGroup.architecture}</dd><dt>规模</dt><dd>{detail.modelGroup.sizeLabel}</dd>
     <dt>基础模型来源声明</dt><dd>{detail.modelGroup.baseRepo}</dd>
     <dt>张量结构</dt><dd>{detail.modelGroup.tensorCount} 项名称及维度相同</dd></dl>
    {detail.modelVersions.map(member=><section key={member.id} className="card" aria-label={member.modelQuantization+" 量化版本"}>
     <h3>{member.modelQuantization}</h3><p className="original-path">{member.path}</p>
     {(member.aliasPaths??[]).filter(path=>path!==member.path).map(path=><p key={path}>其他文件路径：{path}</p>)}
     <fieldset disabled={entryRefreshing} style={{border:0,padding:0,margin:0,minWidth:0}}>
      <OpenCandidateLocation candidateId={member.id}/>
   <ModelReferences key={member.id+revision} row={member} rows={rows} revision={revision} onSaved={()=>refreshEntryEligibility()}/>
      <ChangeCandidateCategory row={member} revision={revision} onSaved={()=>refreshEntryEligibility()}/>
      <CandidateVisibility row={member} revision={revision} onSaved={()=>refreshEntryEligibility()}/>
     </fieldset>
     <CandidateFacts row={member} label={rowLabel(member)} basis={rowBasis(member)}/>
    </section>)}
   </section>:<>
   <fieldset disabled={entryRefreshing} style={{border:0,padding:0,margin:0,minWidth:0}}>
   <OpenCandidateLocation key={"location-"+detail.id} candidateId={detail.id}/>
   <ModelReferences key={detail.id+revision} row={detail} rows={rows} revision={revision} onSaved={()=>refreshEntryEligibility()}/>
   {!detail.manualIgnored&&detail.manualLaunchAvailable&&(effective(detail)==="independent"||effective(detail)==="project"||effective(detail)==="bundle"||(effective(detail)==="installed"&&!detail.manualCategory))&&
    <ChooseLaunchEntry key={"choose-entry-"+detail.id} row={detail} onSaved={(entries,next)=>setListing(current=>next<current.revision?current:{...current,revision:next,
      rows:current.rows.map(row=>row.id===detail.id?{...row,launchChoices:entries}:row)})}/>}
   {!detail.manualIgnored&&(
    (detail.manualLaunchAvailable&&(detail.launchChoices?.some(choice=>choice.source==="manual")||detail.manualLaunchEntry)&&(effective(detail)==="independent"||effective(detail)==="project"||effective(detail)==="bundle"||(effective(detail)==="installed"&&!detail.manualCategory)))
    ||(detail.category==="independent"&&effective(detail)==="independent"&&!detail.manualAdded&&!detail.additionalCollection
    &&!detail.historical&&detail.observation?.state==="observed"&&detail.mainEntry))
    &&<LaunchCandidate key={"launch-"+detail.id} row={detail} revision={revision} onCwdSaved={(entry,path,next)=>
      setListing(current=>next<current.revision?current:{...current,revision:next,rows:current.rows.map(row=>row.id===detail.id?
       {...row,launchChoices:row.launchChoices?.map(choice=>choice.id===entry?{...choice,customCwd:path??undefined}:choice)}:row)})
    }/>}
   {!detail.manualIgnored&&<ChangeCandidateCategory key={"category-"+detail.id} row={detail} revision={revision} onSaved={(value,next)=>{
    setListing(current=>next<current.revision?current:{...current,revision:next,rows:current.rows.map(row=>row.id===detail.id?{...row,manualCategory:value}:row)});
    refreshEntryEligibility();
   }}/> }
   <CandidateVisibility key={"visibility-"+detail.id} row={detail} revision={revision} onSaved={(value,next)=>{
    setListing(current=>next<current.revision?current:{...current,revision:next,rows:current.rows.map(row=>row.id===detail.id?{...row,manualIgnored:value}:row)});
    refreshEntryEligibility();
   }}/>
   </fieldset>
   <fieldset disabled={entryRefreshing} style={{border:0,padding:0,margin:0,minWidth:0}}>
    <IndependentPinEditor key={"independent-pin-"+detail.id+revision} row={detail} revision={revision} onSaved={()=>refreshEntryEligibility()}/>
    <SoftwareMergeEditor key={"software-merge-"+detail.id+revision} row={detail} rows={rows} revision={revision} onSaved={()=>refreshEntryEligibility()} onView={id=>{const peer=rows.find(r=>r.id===id);if(peer)openDetail(peer);}}/>
    <DeliveryRelationEditor key={"delivery-"+detail.id+revision} row={detail} rows={rows} revision={revision} onSaved={()=>refreshEntryEligibility()}/>
    <ComponentRelationEditor key={"component-"+detail.id} row={detail} rows={rows} revision={revision} onSaved={()=>refreshEntryEligibility()}/>
    <ComponentChildren row={detail} revision={revision} onSaved={()=>refreshEntryEligibility()}/>
   </fieldset>
   <CandidateFacts row={detail} label={rowLabel(detail)} basis={rowBasis(detail)}/>
   </>}
  </section>:<section className="card simple-library" aria-label={label+"项目库"}><header><div><details><summary>类别说明</summary><p>{ignoredView?"已忽略对象仅从普通项目库隐藏；原类别、识别证据及文件仍保留。可查看详情并恢复显示。":project?"包含自动核对及人工归入的开发项目。自动识别可依据 Python、Rust Cargo、Node 清单及源码文件元数据；人工分类不代表结构、归属、运行或活跃状态已验证。":independent?"包含自动核对及人工归入的独立软件。自动核对可依据安装登记与主入口，或 Conda 同根工具结构；人工分类不代表入口或运行已验证。":installed?"目录与安装注册位置已核对，含已核主入口的独立软件；同一候选不重复计数，配套组件另列。没有匹配不代表未安装。":component?"显示自动角色配套，以及你明确指定的专属组件；后者可在主资源详情查看，不重复计为主项。自动角色不自动推断专属关系。":archive?"包含自动核对及人工归入的安装包及归档。自动核对可依据 ZIP/MSI 容器结构；人工分类不代表格式、载荷或可安装性已验证。":model?"包含自动核对及人工归入的 AI 模型。自动核对可依据 GGUF 或 Safetensors 结构；人工分类不代表格式、权重、用途或运行已验证。":resource?"包含自动核对及人工归入的资料与资源。自动核对可依据 Obsidian 配置与笔记结构；人工分类不代表结构已验证，不读取笔记正文。":bundle?"包含自动核对及人工归入的整合包。自动核对可依据启动引用、运行组件、应用及资源结构；人工分类不代表结构、运行或权重已验证。":"包含尚缺可靠类别证据或人工归入未分类的对象，不把名称线索或人工决定冒充已验证资产。"}</p></details></div><button type="button" disabled={!ready||loading} onClick={()=>setRefresh(x=>x+1)}>刷新{label}</button></header>
  <AddMissingItem ready={ready&&!loading} onLocate={id=>locateItem(id)} onAdded={(id,cat)=>locateItem(id,cat)}/>
  <ComponentRuleAdvice revision={revision} ready={ready&&!loading&&visible} onSaved={refreshEntryEligibility}/>
  {!!rows.length&&<details><summary>{label} · 当前显示 <ResultCount value={shown.length}/> 项</summary><p>{tally}</p></details>}
  <p role="status">{ready?status:"先在首页开始盘点，创建本地项目库。"}</p>
  <div className="actions">
   <label className="simple-drive-filter"><span className="filter-name">盘符</span>
    <select value={drive} onChange={event=>setDrive(event.target.value)} disabled={!ready||loading||batchBusy||awaitingPlan}>
     <option value="">全部盘符</option>
     {drives.map(letter=><option key={letter} value={letter}>{letter}:</option>)}
     {drive&&!drives.includes(drive)&&<option value={drive}>{drive}:（暂无保存记录）</option>}
    </select>
   </label>
   <label><span className="filter-name">搜索 {label}</span><input ref={searchInput} type="search" value={search} disabled={batchBusy||awaitingPlan} onChange={event=>setSearch(event.target.value)} placeholder={"搜索"+label+" · 名称、位置或识别线索"} /></label>
   <button type="button" disabled={!search||batchBusy||awaitingPlan} onClick={()=>{setSearch("");searchInput.current?.focus();}}>清除搜索</button>
  </div>

  {category==="unclassified"&&(!batchOpen||batchMode==="category")&&<section className="ordinary-batch-category" aria-label="批量改类别">
   {!batchOpen?<button type="button" disabled={!ready||loading||!shown.some(r=>r.categoryEditable===true)} onClick={()=>startBatch("category")}>批量改类别</button>:
    <div className="card">
     <p>仅勾选当前筛选中的未分类条目。切换盘符、搜索或更新项目库时会清空选择；每批最多 500 项。</p>
     <p role="status">已勾选 {batchIds.length} 项 · 当前筛选有 {eligibleBatch.length} 项可编辑</p>
     <div className="actions">
      <button type="button" disabled={batchBusy||awaitingPlan||!eligibleBatch.length||eligibleBatch.length>500} onClick={()=>setBatchSelected(new Set(eligibleBatch.map(r=>r.id)))}>勾选当前筛选全部</button>
      <button type="button" disabled={batchBusy||awaitingPlan||!batchIds.length} onClick={()=>setBatchSelected(new Set())}>清空勾选</button>
      <label>批量目标类别<select aria-label="批量目标类别" value={batchTarget} disabled={batchBusy||awaitingPlan} onChange={e=>{if(isManualCategory(e.target.value)||e.target.value==="")setBatchTarget(e.target.value)}}>
       <option value="">请选择类别</option>
       {Object.entries(manualLabels).filter(([key])=>key!=="unclassified").map(([key,label])=><option key={key} value={key}>{label}</option>)}
      </select></label>
      {!batchPlan&&<button type="button" disabled={!batchIds.length||!batchTarget||batchBusy||loading} onClick={()=>void previewBatchCategory()}>预览批量改类别</button>}
      <button type="button" disabled={batchBusy} onClick={exitBatch}>退出批量选择</button>
     </div>
     {batchPlan&&<div aria-label="确认批量改类别">
      <p>所选 {batchPlan.ids.length} 项，预计改为「{manualLabels[batchPlan.target]}」{batchPlan.eligible} 项，当前无法修改 {batchPlan.failed.length} 项；确认时重新核对本机对象。只更新项目库类别。</p>
      {!!batchPlan.failed.length&&<ul>{batchPlan.failed.map(f=><li key={f.id}>{f.name}：{f.message}</li>)}</ul>}
      <div className="actions"><button type="button" disabled={batchBusy||!batchPlan.eligible} onClick={()=>void applyBatchCategory()}>确认批量改类别</button>
       <button type="button" disabled={batchBusy} onClick={()=>{setBatchPlan(null);setBatchNotice("已取消预览，未修改项目库。")}}>取消批量预览</button></div>
     </div>}
    </div>}
   {batchMode==="category"&&batchNotice&&<p role="status">{batchNotice}</p>}
   {batchMode==="category"&&!!batchFailed.length&&<ul aria-label="未更改条目">{batchFailed.map(f=><li key={f.id}>{f.name}：{f.message}</li>)}</ul>}
  </section>}
  {(!batchOpen||batchMode==="visibility")&&<section className="ordinary-batch-category" aria-label="批量忽略或恢复">
   {!batchOpen?<button type="button" disabled={!ready||loading||!visibilityEligible.length} onClick={()=>startBatch("visibility")}>批量{visibilityLabel}</button>:
    <div className="card">
     <p>仅修改所选条目的显示状态，不删除、不移动文件、不改变类别。筛选变化清空选择，每批最多 500 项；组合模型请在详情中选择单个版本。Ctrl 单独勾选、Shift 连续勾选、Ctrl+A 勾选当前筛选，右键预览本批操作。</p>
     <p role="status">已勾选 {batchIds.length} 项 · 当前筛选有 {eligibleBatch.length} 项可编辑</p>
     <div className="actions">
      <button type="button" disabled={batchBusy||awaitingPlan||!eligibleBatch.length||eligibleBatch.length>500} onClick={()=>setBatchSelected(new Set(eligibleBatch.map(r=>r.id)))}>勾选当前筛选全部</button>
      <button type="button" disabled={batchBusy||awaitingPlan||!batchIds.length} onClick={()=>setBatchSelected(new Set())}>清空勾选</button>
      {!visibilityPlan&&<button type="button" disabled={!batchIds.length||batchBusy||loading} onClick={()=>void previewVisibility()}>预览批量{visibilityLabel}</button>}
      <button type="button" disabled={batchBusy} onClick={exitBatch}>退出批量选择</button>
     </div>
     {visibilityPlan&&<div aria-label={"确认批量"+visibilityLabel}>
      <p>所选 {visibilityPlan.ids.length} 项，预计{visibilityLabel} {visibilityPlan.eligible} 项，已是目标状态 {visibilityPlan.skipped} 项，当前无法修改 {visibilityPlan.failed.length} 项。只修改项目库显示状态。</p>
      {!!visibilityPlan.failed.length&&<ul>{visibilityPlan.failed.map(f=><li key={f.id}>{f.name}：{f.message}</li>)}</ul>}
      <div className="actions"><button type="button" disabled={batchBusy||!visibilityPlan.eligible} onClick={()=>void applyVisibility()}>确认批量{visibilityLabel}</button>
       <button type="button" disabled={batchBusy} onClick={()=>{setVisibilityPlan(null);setBatchNotice("已取消预览，未修改项目库。")}}>取消批量预览</button></div>
     </div>}
    </div>}
   {batchMode==="visibility"&&batchNotice&&<p role="status">{batchNotice}</p>}
   {batchMode==="visibility"&&!!batchFailed.length&&<ul aria-label="未更改条目">{batchFailed.map(f=><li key={f.id}>{f.name}：{f.message}</li>)}</ul>}
  </section>}
  {!loading&&ready&&!!rows.length&&!shown.length&&<p>{(drive||query)?"没有匹配的 "+label+"。":"当前类别暂无候选。"}</p>}
  {!!shown.length&&<><p className="row-hint">单击选中，双击或按 Enter 查看详情。</p>
   <div className="simple-table-wrap" ref={tableWrap} onKeyDown={event=>{
    if(batchOpen&&batchMode==="visibility"&&(event.ctrlKey||event.metaKey)&&event.key.toLowerCase()==="a"){
     event.preventDefault();event.stopPropagation();visibilityAll();
    }
   }}><table><thead><tr><th scope="col">名称</th><th scope="col">类别</th><th scope="col">位置</th><th scope="col">识别线索</th></tr></thead>
   <tbody>{shown.map(r=><tr key={r.id} data-selected={r.id===selectedId} onClick={event=>{
    if(batchOpen&&batchMode==="visibility"&&(event.ctrlKey||event.metaKey||event.shiftKey)){
     event.preventDefault();if(event.shiftKey)visibilityRange(r);else toggleBatch(r,!batchIds.includes(r.id));return;
    }
    setSelectedId(r.id);
    event.currentTarget.querySelector("button")?.focus({preventScroll:true});
   }} onContextMenu={event=>{
    if(!batchOpen||batchMode!=="visibility"||batchBusy||awaitingPlan||!eligibleIds.has(r.id))return;
    event.preventDefault();event.stopPropagation();
    const ids=batchIds.includes(r.id)?batchIds:[r.id];setBatchSelected(new Set(ids));batchAnchor.current=r.id;void previewVisibility(ids);
   }} onDoubleClick={()=>openDetail(r)}>
    <td><div className={batchOpen?"batch-name-cell":undefined}>{batchOpen&&<input type="checkbox" aria-label={"勾选 "+r.name+" · "+r.path} checked={batchIds.includes(r.id)}
     disabled={!eligibleIds.has(r.id)||batchBusy||awaitingPlan||(!batchIds.includes(r.id)&&batchIds.length>=500)} onClick={e=>{e.stopPropagation();if(batchMode==="visibility"&&e.shiftKey){e.preventDefault();visibilityRange(r)}}} onDoubleClick={e=>e.stopPropagation()} onChange={e=>toggleBatch(r,e.target.checked)}/>}
     <button type="button" className="candidate-name" aria-pressed={r.id===selectedId} ref={r.id===selectedId?selectedButton:null}
     onKeyDown={event=>{if(event.key==="Enter"){event.preventDefault();openDetail(r);}}}>{r.name}</button></div></td>
    <td title={rowLabel(r)}>{rowLabel(r)}</td><td title={r.path}>{r.path}</td><td title={rowBasis(r)}>{rowBasis(r)}</td>
   </tr>)}</tbody></table></div></>}
 </section>}
 </>;
}
