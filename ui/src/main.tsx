import "./shell.css";
import React,{useCallback,useEffect,useRef,useState} from "react";
import {createRoot} from "react-dom/client";
import {rpc,Json,RpcError} from "./rpc";
import "./style.css";
import Location from "./location";
import Discovery from "./discovery";
import LibraryView from "./libraryView";
import RuntimeReview from "./runtimeReview";
import RuntimeGroups from "./runtimeGroups";
import RulePacks from "./rulePacks";
import {ProjectFileBackupHistory} from "./userBackup";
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
 const path=id==="discovery"?<><circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 5 5"/></>:id==="rules"?<><rect x="5" y="3" width="14" height="18" rx="2"/><path d="M8 8h8M8 12h8m-8 4h5"/></>:id==="library"?<><path d="M4 4h4v16H4zM11 4h3v16h-3zM16 5l3-1 4 15-3 1z"/></>:<><path d="M4 7a8 8 0 1 1-1 9M4 3v5h5M12 7v5l3 2"/></>;
 return <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">{path}</svg>
}
function App(){
 const [tab,setTab]=useState<"discovery"|"library"|"rules"|"backup"|"run">("discovery");
 const [fold,setFold]=useState(()=>{try{return window.localStorage.getItem("pandian.navigation.compact")==="yes"}catch{return false}});
 const decided=useRef(false);
 const [ruleRevision,setRuleRevision]=useState(0);
 function navigate(target:"discovery"|"library"|"rules"|"backup"|"run"){decided.current=true;setTab(target);}
 useEffect(()=>{try{window.localStorage.setItem("pandian.navigation.compact",fold?"yes":"no")}catch{}},[fold]);
 const [focusedId,setFocusedId]=useState<string|null>(null);
 const [health,setHealth]=useState<Json>(null),[status,setStatus]=useState("正在核对原生核心…"),[ready,setReady]=useState(false);
 const [query,setQuery]=useState(""),[found,setFound]=useState<Json[]>([]),[detail,setDetail]=useState<Json|null>(null),[searchStatus,setSearchStatus]=useState("");
 const active=useRef(0),detailSeq=useRef(0);
 const check=useCallback(async()=>{try{const v=await rpc("system.health",{});setHealth(v);const h=obj(v);
  const ok=h.quick_check==="ok"&&h.native===true;setReady(ok);setStatus(ok?"独立原生台账可用":"尚未确认台账已初始化");}catch(e){setHealth(null);setReady(false);setStatus(reason(e));}},[]);
 useEffect(()=>{void check()},[check]);
 useEffect(()=>{if(!ready||decided.current)return;let active=true;void rpc("assets.search",{query:"",page:1,page_size:1}).then(v=>{if(active&&!decided.current&&Number(obj(v).total_assets)>0){decided.current=true;setTab("library")}}).catch(()=>{});return()=>{active=false}},[ready]);
 async function initialize(){if(!window.confirm("仅创建本地索引，不复制你的文件。创建我的项目库？"))return;
  try{await rpc("catalog.initialize",{confirm:true});await check();}catch(e){setStatus(reason(e));}}
 async function search(){const n=++active.current;detailSeq.current++;setDetail(null);setSearchStatus("搜索中…");
  try{const data=await rpc("assets.search",{query,page:1,page_size:50});if(n!==active.current)return;const list=rows(data);setFound(list);setSearchStatus(`已返回 ${list.length} 条（第一页，最多 50 条）`);}catch(e){if(n===active.current)setSearchStatus(reason(e));}}
 function select(id:string){setFocusedId(id);navigate("library");}
 return <main className={"app-frame"+(fold?" rail-fold":"")}>
 <aside className="app-rail"><div className="rail-brand"><span className="product-mark" aria-hidden="true"><svg viewBox="0 0 28 28" width="24" height="24" fill="none" stroke="currentColor" strokeWidth="1.8"><path d="M4 8h8l2 2h10v12H4z"/><path d="m8 5 6 1 2 2h5"/></svg></span><b className="rail-text">盘点</b><button className="fold-button" onClick={()=>setFold(!fold)} aria-label={fold?"展开导航":"收起导航"} title={fold?"展开导航":"收起导航"}>{fold?"›":"‹"}</button></div>
 <div className="rail-label rail-text">工作区</div><nav aria-label="主要功能">{([["discovery","发现","选择范围与审阅"],["library","项目库","查找与管理条目"],["rules","识别规则","预检与导入"],["run","运行中心","核对入口和环境"],["backup","备份与恢复","保护本地记录"]] as const).map(([id,label,hint])=><button key={id} aria-label={label} aria-current={tab===id?"page":undefined} title={label} onClick={()=>navigate(id)}><RailIcon id={id}/><span className="rail-text"><strong>{label}</strong><small>{hint}</small></span></button>)}</nav>
 <div className="rail-foot"><span className="rail-dot" aria-hidden="true"/><span className="rail-text">本地工作区</span></div></aside>
 <div className="app-space"><header className="app-titlebar"><div><small>个人工作区</small><h1>{tab==="discovery"?"发现中心":tab==="library"?"项目库":tab==="rules"?"识别规则":tab==="run"?"运行中心":"备份与恢复"}</h1></div>{ready&&<details className="ready-info"><summary>本地项目库已就绪</summary><p>{status}</p><button onClick={()=>void check()}>重新核对</button></details>}</header>
 {!ready&&<section className="card onboarding"><div className="onboard-number" aria-hidden="true">1</div><div><h2>创建我的项目库</h2><p>为软件和项目建一个本地索引。下一步可选盘符或目录；只有你点击扫描才开始读取。</p><div className="actions"><button className="primary" onClick={()=>void initialize()}>创建我的项目库</button><button onClick={()=>void check()}>重新核对</button></div></div></section>}
 <Location select={(id)=>void select(id)}/>
 <div hidden={tab!=="discovery"}><Discovery ready={ready} ruleRevision={ruleRevision} goLibrary={()=>navigate("library")}/></div>
 <div hidden={tab!=="library"}><LibraryView ready={ready} focusedId={focusedId} visible={tab==="library"}/></div>
 <div hidden={tab!=="rules"}><RulePacks ready={ready} visible={tab==="rules"} onChanged={()=>setRuleRevision(v=>v+1)}/></div>
 {tab==="run"&&ready&&<><RuntimeReview/><RuntimeGroups/></>}
 <div hidden={tab!=="backup"}><TrialRecovery ready={ready}/>{tab==="backup"&&<ProjectFileBackupHistory ready={ready}/>}</div><footer>原生技术预览 M1.1 · 部分功能仍在验证，不代表 v1.0 验收。不会访问网络或默认打开旧版数据目录。</footer></div></main>;
}
createRoot(document.getElementById("root")!).render(<App/>);
