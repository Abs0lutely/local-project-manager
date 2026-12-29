import {version as releaseVersion} from "../package.json";
import "./shell.css";
import React,{useCallback,useEffect,useRef,useState} from "react";
import {createRoot} from "react-dom/client";
import {rpc,Json,RpcError} from "./rpc";
import "./style.css";
import Location from "./location";
import Discovery from "./discovery";
import LibraryView from "./libraryView";
import {SimpleHome,UnclassifiedLibrary} from "./simpleInventory";
import RuntimeReview from "./runtimeReview";
import RuntimeGroups from "./runtimeGroups";
import RulePacks from "./rulePacks";
import {ProjectFileBackupHistory} from "./userBackup";
import "./glass.css";
import {preferences} from "./appearance";
const CURRENT_CATALOG_SCHEMA=20;
function text(x:unknown){return typeof x==="string"?x:"";}
function obj(v:Json):Record<string,Json>{return v!==null&&typeof v==="object"&&!Array.isArray(v)?v:{};}
function rows(v:Json):Json[]{if(Array.isArray(v))return v;const o=obj(v);for(const k of ["items","assets","rows"]){if(Array.isArray(o[k]))return o[k] as Json[];}return [];}
function reason(e:unknown){return e instanceof RpcError?`${e.kind||"核心错误"}：${e.message}`:e instanceof Error?e.message:String(e);}
type TrialPlan = {job:string;bytes:number;lifetime:number};
function TrialRecovery({ready}:{ready:boolean}){
 const [expanded,setExpanded]=useState(false),[backup,setBackup]=useState(""),[plan,setPlan]=useState<TrialPlan|null>(null);
 const [job,setJob]=useState(""),[notice,setNotice]=useState(""),[error,setError]=useState(""),[busy,setBusy]=useState(false);
 // Keep the bearer token out of rendered DOM, browser storage and diagnostic messages.
 const token=useRef<string|null>(null),running=useRef(false);
 const discard=()=>{token.current=null;setPlan(null);};
 function cancel(){discard();setError("");setNotice("已取消试恢复。快照仍保存在本机，可以重新预览。");}
 async function run(action:"create"|"preview"|"execute"){
  if(!ready||running.current|| (action==="preview"&&!backup) || (action==="execute"&&!token.current))return;
  running.current=true;setBusy(true);setError("");setNotice("");setJob("");
  try {
   if(action==="create"){
    discard();setBackup("");
    setNotice("正在创建台账快照…");
    const v=obj(await rpc("backup.create",{scope:"catalog"}));
    const id=text(v.backup_id);
    if(!/^[0-9a-f]{32}$/.test(id)||v.scope!=="catalog")throw new Error("核心未确认有效台账快照。");
    setBackup(id);setNotice("本机台账快照已创建。可以预览隔离试恢复。");
   }else if(action==="preview"){
    discard();setNotice("正在核对快照…");
    const v=obj(await rpc("backup.preview_restore",{backup_id:backup,mode:"isolated_trial"})),p=obj(v.preview);
    const tk=text(v.confirm_token),id=text(p.job_id),bytes=p.bytes,seconds=v.expires_in_seconds;
    if(!/^[0-9a-f]{64}$/.test(tk)||!/^[0-9a-f]{32}$/.test(id)||p.mode!=="isolated_trial"||p.backup_id!==backup||
       typeof bytes!=="number"||!Number.isSafeInteger(bytes)||bytes<1||
       typeof seconds!=="number"||!Number.isSafeInteger(seconds)||seconds<1||v.replaces_active_catalog!==false)
      throw new Error("核心未确认预览隔离、快照一致或有效；不会执行。");
    token.current=tk;setPlan({job:id,bytes,lifetime:seconds});setNotice("预览已准备好，尚未创建试恢复副本。");
   }else{
    const tk=token.current!, expected=plan?.job;
    discard();setNotice("正在将快照复制到隔离目录并检查 SQLite…");
    const v=obj(await rpc("backup.execute_restore",{confirm_token:tk}));
    if(v.mode!=="isolated_trial"||v.verified!==true||v.replaces_active_catalog!==false||!expected||v.job_id!==expected)
      throw new Error("核心未确认隔离副本通过检查。");
    setJob(expected);setNotice("试恢复通过：隔离副本已通过 SQLite 完整性检查。当前台账未被替换。");
   }
  }catch(e){
   discard();setNotice("");
   const safe=e instanceof RpcError && /^[A-Z_]+$/.test(e.kind);
   setError(safe ? reason(e).replace(/\b[0-9a-f]{64}\b/gi,"[已隐藏凭据]") :
      "桌面核心没有返回有效结果。请核对台账状态后重新预览或创建快照。");
  }finally{running.current=false;setBusy(false);}
 }
 useEffect(()=>{if(!ready&&token.current){token.current=null;setPlan(null)}return ()=>{if(!ready)token.current=null}},[ready]);
 return <section className="card trial">
   <h2><button className="disclose" aria-expanded={expanded} aria-controls="trial-panel" disabled={busy}
       onClick={()=>{if(expanded)discard();setExpanded(!expanded);}}>{expanded?"▾":"▸"} 检查我的台账能否恢复</button></h2>
   {expanded&&<div id="trial-panel">
    <p>先在本机给当前台账创建快照，再尝试恢复成一份隔离副本。<strong>不会覆盖当前台账，也不会恢复或改动项目文件。</strong></p>
    {!ready&&<p>请先创建或打开本地项目库。</p>}
    <div className="actions">
      <button className={backup?"":"primary"} disabled={!ready||busy||!!plan} onClick={()=>void run("create")}>{backup?"重新创建快照":"创建本机台账快照"}</button>
      {backup&&!plan&&<button className="primary" disabled={!ready||busy} onClick={()=>void run("preview")}>预览隔离试恢复</button>}
    </div>
    {backup&&<p className="trial-id">快照编号：<code>{backup}</code></p>}
    {plan&&<aside className="trial-preview" aria-label="试恢复预览">
      <h3>这次确认后会发生什么？</h3>
      <p>把约 <strong>{Intl.NumberFormat("zh-CN").format(plan.bytes)} 字节</strong> 的台账快照复制到独立试恢复目录，核验副本。现有台账不会被替换。</p>
      <p>本次预览约 {Math.ceil(plan.lifetime/60)} 分钟内有效。若台账或快照发生变化，须重新预览。</p>
      <div className="actions"><button className="primary" disabled={!ready||busy} onClick={()=>void run("execute")}>确认开始隔离试恢复</button>
      <button disabled={busy} onClick={cancel}>取消，不执行</button></div>
    </aside>}
    {notice&&<p role="status">{notice}</p>}
    {error&&<p className="trial-error" role="alert">{error}</p>}
    {job&&<p className="trial-id">试恢复编号：<code>{job}</code></p>}
   </div>}
 </section>
}
function RailIcon({id}:{id:string}){
 const path=id==="home"?<><path d="M3 10l9-7 9 7v11H3zM9 21v-8h6v8"/></>:id==="discovery"?<><circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 5 5"/></>:id==="rules"?<><rect x="5" y="3" width="14" height="18" rx="2"/><path d="M8 8h8M8 12h8m-8 4h5"/></>:id==="library"?<><path d="M4 4h4v16H4zM11 4h3v16h-3zM16 5l3-1 4 15-3 1z"/></>:<><path d="M4 7a8 8 0 1 1-1 9M4 3v5h5M12 7v5l3 2"/></>;
 return <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">{path}</svg>
}
type Page="home"|"discovery"|"library"|"rules"|"backup"|"run";
function App(){
 const [menu,setMenu]=useState(false);
 const capsule=useRef<HTMLDivElement>(null);
 useEffect(()=>{
  if(!menu)return;
  const close=(e:PointerEvent)=>{if(!capsule.current?.contains(e.target as Node))setMenu(false)};
  const escape=(e:KeyboardEvent)=>{if(e.key==="Escape"){setMenu(false);capsule.current?.querySelector<HTMLButtonElement>("[aria-label=更多]")?.focus()}};
  document.addEventListener("pointerdown",close);document.addEventListener("keydown",escape);
  return ()=>{document.removeEventListener("pointerdown",close);document.removeEventListener("keydown",escape)};
 },[menu]);
 function appearance(page:string){setMenu(false);preferences(page)}
 const [tab,setTab]=useState<Page>("home");
 const [fold,setFold]=useState(()=>{try{return window.localStorage.getItem("pandian.navigation.compact")==="yes"}catch{return false}});
 const [ruleRevision,setRuleRevision]=useState(0);
 const [busy,setBusy]=useState(false),[advancedVisited,setAdvancedVisited]=useState(false);
 const [libraryMode,setLibraryMode]=useState<"project"|"unclassified"|"independent"|"installed"|"component"|"archive"|"model"|"resource"|"bundle"|"ignored"|"registered">("unclassified");
 const [batchSummary,setBatchSummary]=useState("");
 function navigate(target:Page){if(busy)return;if(target==="discovery")setAdvancedVisited(true);setTab(target);}
 useEffect(()=>{try{window.localStorage.setItem("pandian.navigation.compact",fold?"yes":"no")}catch{}},[fold]);
 const [focusedId,setFocusedId]=useState<string|null>(null);
 const [status,setStatus]=useState("正在核对原生核心…"),[ready,setReady]=useState(false);
 const [checking,setChecking]=useState(true),[canInitialize,setCanInitialize]=useState(false);
 const check=useCallback(async()=>{
  setChecking(true);setReady(false);setCanInitialize(false);
  try{
   const state=obj(await rpc("scope.simple_status",{})).state;
   if(state==="needs_initialization"){setCanInitialize(true);setStatus("首次盘点将创建你的本地项目库。");return false;}
   if(state!=="ready")throw new Error("没有收到有效的本地台账状态。");
   const h=obj(await rpc("system.health",{}));
   if(h.quick_check!=="ok"||h.native!==true||h.schema_version!==CURRENT_CATALOG_SCHEMA)throw new Error("本地台账未通过当前版本的检查。");
   setReady(true);setStatus("本地项目库可用");return true;
  }catch(e){setStatus(e instanceof RpcError?e.message:"无法连接本机台账，请重新核对。");return false;}
  finally{setChecking(false);}
 },[]);
 useEffect(()=>{void check()},[check]);
 // The one visible Start click is the explicit creation decision for a new
 // safe catalogue. Existing/invalid/old locations are never initialized here.
 async function prepareCatalog(){
  const state=obj(await rpc("scope.simple_status",{})).state;
  if(state==="needs_initialization"){
   const created=obj(await rpc("catalog.initialize",{confirm:true}));
   if(created.created!==true||created.schema_version!==CURRENT_CATALOG_SCHEMA)throw new Error("未收到项目库创建成功确认。");
  }else if(state!=="ready")throw new Error("本地项目库尚未就绪。");
  if(!await check())throw new Error("本地项目库未通过检查，未开始盘点。");
 }
 async function initialize(){
  if(!canInitialize||busy||!window.confirm("仅创建本地索引，不复制你的文件。创建我的项目库？"))return;
  try{await prepareCatalog();}catch(e){setStatus(reason(e));}
 }
 function complete(summary:string,automatic:number,installed:number,preferred?:typeof libraryMode){setBatchSummary(summary);setLibraryMode(preferred??(automatic>0?"project":installed>0?"installed":"unclassified"));setTab("library");}
 function select(id:string){if(busy)return;setFocusedId(id);setLibraryMode("registered");navigate("library");}
 return <main className={"app-frame"+(fold?" rail-fold":"")}>
 <aside className="app-rail">
  <div className="capsule" ref={capsule}>
   <button aria-label="返回首页" disabled={busy||tab==="home"} onClick={()=>navigate("home")}>←</button>
   <b>盘点</b>
   <button aria-label="更多" aria-expanded={menu} onClick={()=>setMenu(!menu)}>•••</button>
   {menu&&<div className="pop">
    <button onClick={()=>appearance("personal")}>个性化</button>
    <button onClick={()=>appearance("settings")}>设置</button>
    <button onClick={()=>{setFold(!fold);setMenu(false)}}>{fold?"展开导航":"收起导航"}</button>
   </div>}
  </div>
  <nav aria-label="主要功能">{([["home","首页","开始或更新盘点"],["library","项目库","查找与管理条目"],["discovery","高级发现","选择范围与审阅"],["rules","识别规则","预检与导入"],["run","运行中心","核对入口和环境"],["backup","备份与恢复","保护本地记录"]] as const).map(([id,label,hint])=><button key={id} aria-label={label} aria-current={tab===id?"page":undefined} title={label} disabled={busy} onClick={()=>navigate(id)}><RailIcon id={id}/><span className="rail-text"><strong>{label}</strong><small>{hint}</small></span></button>)}</nav>
 <button className="theme" onClick={()=>appearance("personal")}>◉　个性化</button></aside>
 <div className="app-space"><header className="app-titlebar"><div><small>个人工作区</small><h1>{tab==="home"?"首页":tab==="discovery"?"高级发现":tab==="library"?"项目库":tab==="rules"?"识别规则":tab==="run"?"运行中心":"备份与恢复"}</h1></div>{ready&&<details className="ready-info"><summary>本地项目库已就绪</summary><p>{status}</p><button disabled={busy||checking} onClick={()=>void check()}>重新核对</button></details>}</header>
 {tab!=="home"&&!ready&&<section className="card onboarding"><div className="onboard-number" aria-hidden="true">1</div><div><h2>创建我的项目库</h2><p>为软件和项目建一个本地索引。下一步可选盘符或目录；只有你点击扫描才开始读取。</p><div className="actions"><button className="primary" disabled={!canInitialize||checking||busy} onClick={()=>void initialize()}>创建我的项目库</button><button disabled={checking||busy} onClick={()=>void check()}>重新核对</button></div><p role="status">{status}</p></div></section>}
 <Location select={(id)=>void select(id)}/>
 <div hidden={tab!=="home"}><SimpleHome ready={ready} canStart={(ready||canInitialize)&&!checking} status={status} checking={checking} prepare={prepareCatalog} recheck={()=>void check()} onBusy={setBusy} onComplete={complete} openLibrary={()=>navigate("library")}/></div>
 {advancedVisited&&<div hidden={tab!=="discovery"}><Discovery ready={ready} ruleRevision={ruleRevision} goLibrary={()=>{setLibraryMode("registered");navigate("library")}}/></div>}
 <div hidden={tab!=="library"}>
 {batchSummary&&<p className="simple-summary" role="status">{batchSummary}</p>}
 <div className="simple-library-tabs">
  <select aria-label="项目库分类" value={libraryMode} onChange={event=>setLibraryMode(event.target.value as typeof libraryMode)}>
   <optgroup label="类别">
    <option value="independent">独立软件</option><option value="project">开发项目</option>
    <option value="bundle">整合包</option><option value="model">AI 模型</option>
    <option value="resource">资料与资源</option><option value="archive">安装包及归档</option>
    <option value="unclassified">未分类</option>
   </optgroup>
   <optgroup label="其他视图">
    <option value="installed">已安装软件（自动）</option><option value="component">配套组件（辅助）</option>
    <option value="ignored">已忽略</option><option value="registered">已确认资产</option>
   </optgroup>
  </select>
 </div>
 <div hidden={libraryMode==="registered"}><UnclassifiedLibrary ready={ready} visible={tab==="library"&&libraryMode!=="registered"} category={libraryMode==="registered"?"unclassified":libraryMode} onCategoryChange={setLibraryMode}/></div>
 <div hidden={libraryMode!=="registered"}><LibraryView ready={ready} focusedId={focusedId} visible={tab==="library"&&libraryMode==="registered"}/></div>
 </div>
 <div hidden={tab!=="rules"}><RulePacks ready={ready} visible={tab==="rules"} onChanged={()=>setRuleRevision(v=>v+1)}/></div>
 {tab==="run"&&ready&&<><RuntimeReview/><RuntimeGroups/></>}
 <div hidden={tab!=="backup"}><TrialRecovery ready={ready}/>{tab==="backup"&&<ProjectFileBackupHistory ready={ready}/>}</div><footer>原生技术预览 {releaseVersion} · 部分功能仍在验证，不代表 v1.0 验收。不会访问网络或默认打开旧版数据目录。</footer></div></main>;
}
createRoot(document.getElementById("root")!).render(<App/>);
