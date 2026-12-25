import {EntryLeads} from "./entryLeads";
import {JavaRuntimeRefs} from "./javaRuntime";
import {CacheRefs} from "./cacheRefs";
import {Suites} from "./suites";
import React,{useEffect,useRef,useState} from "react";
import {invoke} from "@tauri-apps/api/core";
import {rpc,Json,JsonObject,undoError} from "./rpc";
import {Environments} from "./environments";
import {Resources} from "./resources";
import {ArchivePackages} from "./archivePackages";
import {ProductVersions} from "./productVersions";
import {GitWorkspaces} from "./gitWorkspaces";
import {ExclusionLog,RootExcludes,PinDecision,FindObserved} from "./historyDetails";
import {SegmentedScan} from "./segmentedScan";
import {RelationDetails} from "./relationDetails";
import {ReviewQuestions} from "./reviewQuestions";
import {PersonalAdvice} from "./personalAdvice";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const arr=(v:Json|undefined)=>Array.isArray(v)?v:[];
const txt=(v:Json|undefined)=>typeof v==="string"?v:"";
const num=(v:Json|undefined)=>typeof v==="number"?v:0;
const name=(k:string)=>({app:"软件",project:"项目",package:"软件包",cli_tool:"命令行工具",learning_collection:"学习资料",archive:"压缩包",script:"脚本",component:"组件",resource:"资源",environment:"运行环境",unknown:"未知",pending_review:"待人工判断",auto_recommended:"建议项",excluded_log:"排除记录",primary:"主入口",secondary:"辅助入口",maintenance:"维护入口",uninstall:"卸载入口",child:"可能属于其他项",independent_candidate:"独立候选（非已确认）"}[k]||k);
function GateReceipt({row}:{row:JsonObject}){
 const g=obj(row.recognition_gate),counts=obj(g.reason_counts);
 if(typeof row.filesystem_coverage_complete!=="boolean")return null;
 const observed=row.filesystem_coverage_complete?"所选目录已读完":"所选目录没有完整读完";
 const why=g.state==="limited"?"识别规则未能完成，不能用本轮推断更新旧结果。":g.state==="unavailable"?"识别结果不可用，原记录不变。":g.state==="no_rule_limits_reported"?"规则未报告超限。这不代表每个文件都已识别。":"尚无完整范围的识别结论。";
 const cause=Object.entries(counts).map(([k,v])=>({"condition_budget_exceeded":"条件判定超限","rule_extraction_incomplete":"规则提取不完整","recognition_projection_unavailable":"识别结果不可用"} as Record<string,string>)[k]+" "+String(v));
 return <p aria-label="读取和判断分别计量">{observed}；{why}{cause.length?" 原因计数："+cause.join("，")+"。":""}</p>;
}
function BudgetReceipt({value}:{value:Json|undefined}){
 const b=obj(value);
 if(typeof b.requested_max_entries!=="number")return null;
 const reason=({root_entry_budget_reached:"本范围条数上限",root_time_budget_reached:"本范围时间上限",batch_entry_budget_reached:"整批剩余条数上限",batch_entry_budget_not_observed:"整批条数已用完，本范围未开始",batch_snapshot_budget_not_observed:"整批保留观察数已满，本范围未开始",filesystem_not_observed:"文件系统未实际观察"} as Record<string,string>)[txt(b.stop_reason)];
 return <p aria-label="实际预算">本次最多枚举 {num(b.effective_max_entries).toLocaleString("zh-CN")} 条，用时 {num(b.elapsed_ms)} 毫秒（本范围时间预算 {num(b.max_ms)} 毫秒）。{reason?"停止原因："+reason+"。":""} {b.batch_clamped===true?"本范围条数已按整批剩余容量调小。":""}</p>
}
export default function Discovery({ready,goLibrary,ruleRevision=0}:{ready:boolean;goLibrary:()=>void;ruleRevision?:number}){
 const [roots,setRoots]=useState<Json[]>([]),[root,setRoot]=useState(""),[depth,setDepth]=useState(6),[sessions,setSessions]=useState<Json[]>([]);
 const [session,setSession]=useState(""),[overview,setOverview]=useState<JsonObject>({}),[list,setList]=useState<JsonObject>({});
 const [kind,setKind]=useState(""),[tier,setTier]=useState(""),[reviewState,setReviewState]=useState("open"),[page,setPage]=useState(1),[pageSize,setPageSize]=useState(10),[all,setAll]=useState(false),[recommendAll,setRecommendAll]=useState(false),[includedTiers,setIncludedTiers]=useState<Record<string,string>>({}),[excluded,setExcluded]=useState<string[]>([]),[included,setIncluded]=useState<string[]>([]),[preview,setPreview]=useState<JsonObject>({});
 const [selectionSummary,setSelectionSummary]=useState<{key:string;value:JsonObject;error:string}>({key:"",value:{},error:""});
 const [busy,setBusy]=useState(false),[status,setStatus]=useState("尚未选择扫描目录。"),[error,setError]=useState("");
 const [selected,setSelected]=useState<Json|null>(null);
 const [reviewPlan,setReviewPlan]=useState<JsonObject>({}),[reviewResult,setReviewResult]=useState<JsonObject>({});
 const [bulkKind,setBulkKind]=useState(""),[bulkPlan,setBulkPlan]=useState<JsonObject>({}),[bulkReceipt,setBulkReceipt]=useState<JsonObject>({});
 const [reviewAction,setReviewAction]=useState<"accept"|"reject">("accept");
 const [installEvidence,setInstallEvidence]=useState(true),[menuEvidence,setMenuEvidence]=useState(true);
 const [scopeLoaded,setScopeLoaded]=useState(false),[scanMode,setScanMode]=useState<"single"|"batch">("batch"),[rootsRevision,setRootsRevision]=useState(0);
 const [scopeView,setScopeView]=useState<JsonObject>({}),[scopeSelected,setScopeSelected]=useState<Json[]>([]),[scopePlan,setScopePlan]=useState<JsonObject>({}),[scopeDirty,setScopeDirty]=useState(false);
 const [checkedRoots,setCheckedRoots]=useState<string[]>([]),[runningTask,setRunningTask]=useState(""),[batchStatus,setBatchStatus]=useState<JsonObject>({});
 const [reload,setReload]=useState(0);
 const [budgetMode,setBudgetMode]=useState("default");


 const navigation=useRef(0),selectionRevision=useRef(0);
 const filter:JsonObject={include_local_labels:true,...(kind?{kind}:{}),...(tier?{tier}:{}),...(reviewState?{review_state:reviewState}:{})};
 const reviewSelection:JsonObject={session_id:session,root_id:root,filter,expected_revision:selectionRevision.current||num(list.revision),...(all?{exclude_ids:excluded}:recommendAll?{recommended_union:true,include_ids:included,exclude_ids:excluded,manual_across_filter:true}:{include_ids:included,manual_across_filter:true})};
 const selectionKey=JSON.stringify(reviewSelection);
 const currentSelection=useRef(selectionKey);currentSelection.current=selectionKey;
 const hasSelection=all||recommendAll||included.length>0;
 const selectionVerified=hasSelection&&selectionSummary.key===selectionKey&&!!selectionSummary.value.digest&&!selectionSummary.error;
 useEffect(()=>{if(!session||!root||!hasSelection||!num(list.revision))return;let active=true;
  void rpc("discovery.selection_preview",{session_id:session,root_id:root,filter,expected_revision:num(reviewSelection.expected_revision),...(all?{exclude_ids:excluded}:recommendAll?{recommended_union:true,include_ids:included,exclude_ids:excluded,manual_across_filter:true}:{include_ids:included,manual_across_filter:true})}).then(v=>{if(active)setSelectionSummary({key:selectionKey,value:obj(v),error:""})}).catch(e=>{if(active)setSelectionSummary({key:selectionKey,value:{},error:String(e)})});
  return()=>{active=false}
 },[selectionKey,num(list.revision),hasSelection]);
 const reset=()=>{setSession("");setOverview({});setList({});setSelected(null);setPage(1);setAll(false);setRecommendAll(false);setIncludedTiers({});setExcluded([]);setIncluded([]);setPreview({});selectionRevision.current=0;setSelectionSummary({key:"",value:{},error:""});};
 async function refreshRoots(){const result=obj(await rpc("roots.list",{}));setRoots(arr(result.items));setRootsRevision(num(result.revision));return result;}
 async function refreshScope(){
 const v=obj(await rpc("scope.view",{}));
 setScopeView(v);setScopeSelected(arr(v.selected));setScopeDirty(v.supported!==false&&v.configured!==true);
 if(v.supported!==false&&v.configured===true){const plan=obj(await rpc("scope.plan",{}));if(plan.revision!==v.revision)throw Error("扫描范围配置已变化，请刷新。");setScopePlan(plan);const ids=arr(plan.ready).map(v=>txt(obj(obj(v).root).id)).filter(Boolean);setCheckedRoots(ids);return {view:v,plan};}return {view:v,plan:{}};
 }
 useEffect(()=>{if(ready){setScopeLoaded(false);void Promise.all([refreshRoots(),refreshScope()]).then(()=>setScopeLoaded(true)).catch(e=>setError(String(e)));}},[ready,ruleRevision]);
 const hasWindowsScope=scopeView.supported===true;
 const normalize=(v:Json|undefined)=>txt(v).replaceAll("\\","/").toLowerCase();
 const customRoots=Array.from(new Map([...arr(scopeView.registered),...arr(scopeView.saved)].map(obj).map(r=>[txt(r.id),r])).values());
 function exactScope(draft:JsonObject[],actual:JsonObject[],requireIds:boolean){
   return actual.length===draft.length&&new Set(actual.map(r=>txt(r.id))).size===actual.length&&actual.every(r=>!!txt(r.id))&&draft.every(v=>actual.filter(r=>normalize(r.path)===normalize(v.path)&&num(r.depth)===num(v.depth)&&(!txt(v.id)||txt(v.id)===txt(r.id))).length===1)&&(!requireIds||draft.every(v=>!!txt(v.id)));
 }
 async function persistScope(draft:JsonObject[],rev:number){
   if(num(scopeView.catalog_revision)!==rev)throw Error("扫描范围已改变，请刷新后重新确认。");
   const result=obj(await rpc("scope.save",{expected_revision:num(scopeView.revision),expected_catalog_revision:rev,selected:draft}));
   const saved=arr(result.saved_roots).map(obj);
   if(result.scanned!==false||num(result.scope_revision)!==num(scopeView.revision)+1||num(result.global_revision)!==rev+1||!exactScope(draft,saved,false)||JSON.stringify(arr(result.saved_root_ids))!==JSON.stringify(saved.map(r=>r.id)))throw Error("范围保存回执与所选ID、目录或修订号不符；未开始读取。");
   const rootsNow=await refreshRoots();const fresh=await refreshScope();
   if(num(rootsNow.revision)!==num(result.global_revision)||num(fresh.view.catalog_revision)!==num(result.global_revision)||num(fresh.view.revision)!==num(result.scope_revision)||!exactScope(saved,arr(fresh.view.selected).map(obj),true))throw Error("保存后的实际范围已变化；未开始读取。");
   return {revision:num(result.global_revision),plan:fresh.plan,saved};
 }
 function toggleScope(path:string){
   const selected=scopeSelected.map(obj);const existing=customRoots.find(r=>normalize(r.path)===normalize(path));
   setScopeSelected(selected.some(r=>normalize(r.path)===normalize(path))?selected.filter(r=>normalize(r.path)!==normalize(path)):[...selected,{id:existing?txt(existing.id):null,path:existing?txt(existing.path):path,depth:existing?num(existing.depth):8}]);
   setScopeDirty(true);setScanMode("batch");
 }
 async function saveScope(){
   if(busy)return;setBusy(true);setError("");try{await persistScope(scopeSelected.map(obj),rootsRevision);setStatus("扫描范围已保存；尚未开始读取文件。");
   }catch(e){setError(String(e));}finally{setBusy(false)}
 }
 async function selectRoot(id:string){setScanMode("single");const sequence=++navigation.current;setRoot(id);reset();setSessions([]);setError("");if(!id){setStatus("尚未选择扫描目录。");return;}setStatus("已选范围，尚未开始新的扫描。");try{const v=obj(await rpc("discovery.overview",{root_id:id,page_size:50}));if(sequence===navigation.current)setSessions(arr(v.sessions));}catch(e){if(sequence===navigation.current)setError(String(e));}}
 async function pick(){
   setBusy(true);setError("");try{
    const v=obj(await invoke<Json>("choose_scan_root",{depth}));
    if(v.canceled===true){setStatus("已取消目录选择，没有登记或扫描。");return;}
    const id=txt(v.root_id);if(!id||v.scanned!==false)throw Error("核心没有确认仅保存范围");
    await refreshRoots();await refreshScope();await selectRoot(id);setStatus("已保存目录。只有点击开始，才会读取目录中的文件。");
   }catch(e){setError(String(e));}finally{setBusy(false);}
 }
 async function loadSession(s:string,r=root){const sequence=++navigation.current;setOverview({});setSession(s);setPage(1);setPreview({});selectionRevision.current=0;setSelectionSummary({key:"",value:{},error:""});setExcluded([]);setIncluded([]);setAll(false);setRecommendAll(false);setIncludedTiers({});setSelected(null);setList({});setReload(n=>n+1);if(!s)return;try{const v=obj(await rpc("discovery.overview",{root_id:r,session_id:s}));if(sequence===navigation.current)setOverview(obj(v.selected_session));}catch(e){if(sequence===navigation.current)setError(String(e));}}
 async function scan(){
   if(busy||!scopeLoaded)return;
   // The browse dropdown and multi-root configuration are intentionally separate.
   // A single explicit selection must never persist or consume suggested drives.
   const single=scanMode==="single";
   const draft=scopeSelected.map(obj);
   let ids=single?(root?[root]:[]):[...checkedRoots];
   let expectedRevision=rootsRevision;
   const rootRows=roots.map(obj);
   const shown=single?rootRows.filter(v=>v.id===root):hasWindowsScope?draft:rootRows.filter(v=>ids.includes(txt(v.id)));
   if(!shown.length||single&&(!root||shown[0].enabled!==true))return;
   if(!single&&!window.confirm("确认仅扫描下列 "+shown.length+" 个明确列出的范围？\n"+shown.map(v=>txt(v.path)).join("\n")+"\n未列出的盘符或目录不会读取。"))return;
   ++navigation.current;setBusy(true);setError("");setBatchStatus({});setStatus("正在核对已确认范围…");reset();
   try{
      if(!single&&hasWindowsScope){
        // Save the exact confirmed snapshot, never a re-read default suggestion.
        let plan=scopePlan;let confirmed=draft;
        if(scopeDirty){
          const saved=await persistScope(draft,expectedRevision);
          expectedRevision=saved.revision;plan=saved.plan;confirmed=saved.saved;
        }else{
          if(num(scopeView.catalog_revision)!==expectedRevision||num(plan.revision)!==num(scopeView.revision))throw Error("批量配置已变化，请刷新后重新确认。");
        }
        const ready=arr(plan.ready).map(v=>obj(obj(v).root));
        if(!exactScope(confirmed,ready,true))throw Error("已确认范围与本机可用计划不完全一致；没有开始读取，请核对不可用范围后重试。");
        ids=ready.map(v=>txt(v.id));
      }
      if(!ids.length||new Set(ids).size!==ids.length||expectedRevision<1)throw Error("扫描范围尚未核实，请刷新。");
      const qualification=budgetMode==="historical"?{root_budgets:ids.map(root_id=>({root_id,max_entries:2500,max_ms:4000}))}:{};
      const intent=single?{id:root,path:txt(shown[0].path),depth:num(shown[0].depth)}:null;
      const job=obj(await rpc("discovery.prepare",{root_ids:ids,confirm:true,expected_revision:expectedRevision,...(intent?{single_root:intent}:{}),...qualification,windows_installation_evidence:hasWindowsScope&&installEvidence,windows_start_menu:hasWindowsScope&&installEvidence&&menuEvidence}));
      const task=txt(job.task_id);
      const got=arr(job.confirmed_root_ids).map(txt);
      const one=obj(job.confirmed_single),identity=obj(one.identity);
      const scoped=!!intent&&(one.id!==intent.id||one.path!==intent.path||one.depth!==intent.depth||one.bulk_configuration_changed!==false||!txt(identity.volume_id)||!txt(identity.file_id));
      if(!task||job.scanned!==false||job.confirmed_revision!==expectedRevision||got.length!==ids.length||got.some((v,i)=>v!==ids[i])||scoped){
        if(task&&job.scanned===false)await rpc("discovery.cancel",{task_id:task}).catch(()=>{});
        throw Error("准备回执与确认的具体范围不一致，已停止，没有开始读取。");
      }
      setRunningTask(task);setStatus("正在逐根只读扫描，可以取消。");
      const result=obj(await rpc("discovery.run",{task_id:task}));
      setBatchStatus(result);
      const results=arr(result.results).map(obj);
      const first=results.find(v=>txt(v.session_id)&&v.root_id===root)||results.find(v=>txt(v.session_id));
      await refreshRoots();if(hasWindowsScope)await refreshScope();
      if(first){const id=txt(first.root_id);setRoot(id);const o=obj(await rpc("discovery.overview",{root_id:id,page_size:50}));setSessions(arr(o.sessions));await loadSession(txt(first.session_id),id);}
      setStatus(result.status==="canceled"?"已取消。未完成范围不替换旧结果。":result.coverage_complete===true?"所选范围已完成扫描。请查看各根待审发现。":"任务已结束，但存在未完整的范围或来源。已观察候选保留，旧完整结果不被替换；请逐根核对。");
   }catch(e){setStatus("任务没有完整结束。请检查范围和状态。");setError(String(e));}finally{setBusy(false);setRunningTask("");}
 }
 useEffect(()=>{if(!runningTask)return;let active=true;const timer=setInterval(()=>{void rpc("discovery.status",{task_id:runningTask}).then(v=>{if(active)setBatchStatus(obj(v))}).catch(()=>{})},500);return()=>{active=false;clearInterval(timer)}},[runningTask]);
 async function cancelScan(){if(!runningTask)return;try{setBatchStatus(obj(await rpc("discovery.cancel",{task_id:runningTask})));setStatus("已请求取消，正在等待安全停止…");}catch(e){setError(String(e));}}
 useEffect(()=>{setReviewPlan({});setBulkPlan({})},[root,session,kind,tier,all,recommendAll,excluded,included,bulkKind]);
 useEffect(()=>{setBulkReceipt({});setBulkKind("")},[root,session]);
 async function previewBulk(){
   if(!bulkKind||!selectedCount||busy||!selectionVerified)return;
   setBusy(true);setError("");setReviewPlan({});setBulkPlan({});
   try{setBulkPlan(obj(await rpc("review.classify_preview",{selection:reviewSelection,kind:bulkKind})));}catch(e){setError(String(e));}finally{setBusy(false)}
 }
 async function confirmBulk(){
   const digest=txt(bulkPlan.digest);if(!digest||!num(bulkPlan.changed_count)||busy)return;
   setBusy(true);setError("");
   try{
    const r=obj(await rpc("review.classify_apply",{selection:reviewSelection,kind:bulkKind,digest,confirm:true}));
    setBulkReceipt(r);setBulkPlan({});clear();setSelected(null);setPage(1);setReload(n=>n+1);
    setStatus("本轮已改分类："+num(r.changed_count)+"条。未登记或改动文件。");
   }catch(e){setBulkPlan({});setError(String(e))}finally{setBusy(false)}
 }
 async function undoBulk(){
   const id=txt(bulkReceipt.batch_id);
   if(!id||busy||!window.confirm("撤销本次分类？只恢复本轮候选类别，不改动文件。"))return;
   setBusy(true);setError("");
   try{const r=obj(await rpc("review.classify_undo",{batch_id:id,expected_revision:num(bulkReceipt.global_revision),confirm:true}));setBulkReceipt({});clear();setSelected(null);setPage(1);setReload(n=>n+1);setStatus("分类已撤销："+num(r.restored_candidates)+"条。");}catch(e){setError(undoError(e))}finally{setBusy(false)}
 }
 async function prepareReview(action:"accept"|"reject"){
   if(!selectedCount||busy||!selectionVerified)return;
   const key=selectionKey;setBusy(true);setError("");setBulkPlan({});setReviewAction(action);try{
    const receipt=obj(await rpc("review.preview",{selection:reviewSelection,action}));if(currentSelection.current===key)setReviewPlan(receipt);
   }catch(e){setError(String(e));}finally{setBusy(false)}
 }
 async function confirmReview(){
   const digest=txt(reviewPlan.digest);if(!digest||busy||!selectionVerified)return;
   setBusy(true);setError("");try{
     const v=obj(await rpc("review.apply",{selection:reviewSelection,action:reviewAction,digest,confirm:true}));
     setReviewResult(v);setReviewPlan({});clear();setReviewState("open");setPage(1);
     const failed=arr(v.failed).map(x=>txt(obj(x).id)).filter(Boolean);
     if(failed.length){setIncluded(failed);selectionRevision.current=num(v.global_revision);}
     setReload(n=>n+1);setStatus("审阅完成，请查看实际成功与失败；未确认及失败条目保留待审。");
   }catch(e){setError(String(e));}finally{setBusy(false)}
 }
 async function undoReview(){const id=txt(reviewResult.batch_id);if(!id||busy||!window.confirm("撤销这一批审阅？仅恢复台账记录，不改动文件。"))return;
  setBusy(true);setError("");try{const v=obj(await rpc("review.undo_batch",{batch_id:id,expected_revision:num(reviewResult.global_revision),confirm:true}));setReviewResult({});clear();setReload(n=>n+1);setStatus("已撤销本次审阅："+num(v.restored_candidates)+"条。");}catch(e){setError(undoError(e));}finally{setBusy(false)}
 }

 useEffect(()=>{if(!session||!root)return;let active=true;setList({});setError("");void rpc("discovery.list",{session_id:session,root_id:root,filter,page,page_size:pageSize}).then(v=>{if(active)setList(obj(v));}).catch(e=>{if(active)setError(String(e))});return()=>{active=false}},[session,root,kind,tier,reviewState,page,pageSize,reload]);
 function filterReset(){setPage(1);setAll(false);setRecommendAll(false);setExcluded([]);setPreview({});setSelected(null);if(!included.length)selectionRevision.current=0;setSelectionSummary({key:"",value:{},error:""});if(all||recommendAll)setStatus("筛选已变化：旧的自动全选范围已解除，保留明确手选及本页加入项。");}
 async function previewAll(){
  if(!session||!selectionVerified||!num(list.revision))return;
  setBusy(true);setError("");try{setPreview(obj(await rpc("discovery.selection_preview",{session_id:session,root_id:root,filter,expected_revision:selectionRevision.current||num(list.revision),...(all?{exclude_ids:excluded}:recommendAll?{recommended_union:true,include_ids:included,exclude_ids:excluded,manual_across_filter:true}:{include_ids:included,manual_across_filter:true})})));}catch(e){setPreview({});setError(String(e));}finally{setBusy(false);}
 }
 const chosen=roots.map(obj).find(r=>r.id===root);
 const coverage=obj(overview.coverage);
 const stateName=(v:string)=>({completed:"已结束",failed:"未成功",offline:"目录离线",limited:"达到扫描上限",canceled:"已取消",not_observed:"本轮未观察",unknown:"未知"}[v]||"等待结果");
 const basisName=(v:string)=>({current_projection_no_parent:"本次识别没有发现上级归属证据",rule_inferred_not_physical_ownership:"规则推测归属于另一候选",scoped_membership_evidence:"发现目录范围内的成员关系",snapshot_not_available:"缺少可靠归属信息"}[v]||"证据不足");
 const reviewRows=arr(list.items).map(obj).filter(r=>r.reviewable===true);
 const pageReviewable=reviewRows.map(r=>txt(r.id));
 const pageRecommended=reviewRows.filter(r=>r.tier==="auto_recommended").map(r=>txt(r.id));
 const selectedCount=selectionVerified?num(selectionSummary.value.selected_count):!all&&!recommendAll?included.length:0;
 const isSelected=(r:JsonObject)=>r.reviewable===true&&(all?!excluded.includes(txt(r.id)):recommendAll?(included.includes(txt(r.id))||r.tier==="auto_recommended"&&!excluded.includes(txt(r.id))):included.includes(txt(r.id)));
 function toggle(id:string,row:JsonObject){
   if(!all&&!recommendAll&&!included.length)selectionRevision.current=num(list.revision);
   setPreview({});
   if(all){setExcluded(excluded.includes(id)?excluded.filter(i=>i!==id):[...excluded,id]);return}
   if(recommendAll&&row.tier==="auto_recommended"){
      if(isSelected(row)){setExcluded(old=>[...new Set([...old,id])]);setIncluded(old=>old.filter(x=>x!==id));}
      else setExcluded(old=>old.filter(x=>x!==id));
      return
   }
   setIncludedTiers(old=>({...old,[id]:txt(row.tier)}));
   setIncluded(included.includes(id)?included.filter(i=>i!==id):[...included,id]);
 }
 function pageSelect(onlyRecommended=false){
   if(!all&&!recommendAll&&!included.length)selectionRevision.current=num(list.revision);
   const ids=onlyRecommended?pageRecommended:pageReviewable;
   if(all||recommendAll)setExcluded(excluded.filter(i=>!ids.includes(i)));
   if(!all) {const add=reviewRows.filter(r=>ids.includes(txt(r.id)));setIncludedTiers(old=>({...old,...Object.fromEntries(add.map(r=>[txt(r.id),txt(r.tier)]))}));setIncluded([...new Set([...included,...ids.filter(i=>!recommendAll||!pageRecommended.includes(i))])]);}
   setPreview({});
 }
 function clear(){setSelectionSummary({key:"",value:{},error:""});setAll(false);setRecommendAll(false);setIncludedTiers({});setIncluded([]);setExcluded([]);selectionRevision.current=0;setPreview({});}

 return <section className="card discovery" aria-label="发现中心">
   <h2>发现 · 找到电脑里值得管理的项目与软件</h2>
   <p>先决定扫描哪个目录，再阅读结果并预览选择。本轮不会执行或移动文件；只有预览并明确确认后才登记到项目库。</p>
   <div className="discovery-actions">
    <label>已保存的扫描范围（选择后仅扫描此目录）<select aria-label="选择已保存扫描范围" value={root} disabled={!ready||busy||!scopeLoaded} onChange={e=>void selectRoot(e.target.value)}><option value="">请选择目录</option>{roots.map((v)=>{const r=obj(v);return <option key={txt(r.id)} disabled={r.enabled!==true||txt(r.path).startsWith("pandian-local-anonymous://")} value={txt(r.id)}>{txt(r.path)}</option>})}</select></label>
    <label>新目录深度<input aria-label="新目录深度" type="number" min={0} max={32} value={depth} onChange={e=>setDepth(Number(e.target.value))}/></label>
    <button disabled={!ready||busy} onClick={()=>{setScopeLoaded(false);void Promise.all([refreshRoots(),refreshScope()]).then(()=>setScopeLoaded(true)).catch(e=>setError(String(e)))}}>刷新范围</button>
    <button disabled={!ready||busy||!scopeLoaded} onClick={()=>void pick()}>{roots.length===0?"选择要扫描的目录":"添加另一个目录"}</button>
    <button className="primary" disabled={!ready||busy||!scopeLoaded||(scanMode==="single"?!root:hasWindowsScope?!scopeSelected.length:!checkedRoots.length)} onClick={()=>void scan()}>开始只读扫描</button>
   </div>
   <div role="group" aria-label="本次实际扫描方式" className="actions"><label><input type="radio" name="scan-mode" checked={scanMode==="single"} disabled={busy||!scopeLoaded||!root} onChange={()=>setScanMode("single")}/> 仅扫描上方选定目录</label><label><input type="radio" name="scan-mode" checked={scanMode==="batch"} disabled={busy||!scopeLoaded} onChange={()=>setScanMode("batch")}/> 扫描下方勾选的范围（开始前再确认）</label></div>
   <p role="status" aria-label="本次确认范围">{scanMode==="single"?"本次仅扫描："+(txt(chosen?.path)||"尚未选择目录")+"；不会保存或扫描下方默认盘符。":"本次选择批量模式："+(hasWindowsScope?scopeSelected.length:checkedRoots.length)+" 个范围；开始前核对具体目录列表。"}</p>
   {hasWindowsScope&&<fieldset><legend>批量范围配置（首次推荐可用盘；仅批量模式确认后生效）</legend>
     <div className="drive-grid">{arr(scopeView.volumes).map(v=>{const r=obj(v),path=txt(r.path);return <label className="drive-option" key={path}><input type="checkbox" checked={scopeSelected.some(s=>normalize(obj(s).path)===normalize(path))} disabled={busy||r.available!==true} onChange={()=>toggleScope(path)}/><strong>{path}</strong> {txt(r.label)||"本机卷"} <small>{r.available===true?(typeof r.total_bytes==="number"?Math.round(num(r.free_bytes)/1073741824)+"/"+Math.round(num(r.total_bytes)/1073741824)+" GB 可用":"容量未知"):"不可用："+txt(r.unavailable_reason)}</small></label>})}</div>
     {customRoots.filter(r=>!arr(scopeView.volumes).some(v=>normalize(obj(v).path)===normalize(r.path))).map(r=><label key={txt(r.id)} className="root-check"><input type="checkbox" checked={scopeSelected.some(v=>normalize(obj(v).path)===normalize(r.path))} disabled={busy} onChange={()=>toggleScope(txt(r.path))}/>{txt(r.path)}</label>)}
     <div><label className="root-check"><input type="checkbox" checked={installEvidence} disabled={busy} onChange={e=>setInstallEvidence(e.target.checked)}/>读取范围内 Windows 安装登记与程序版本证据</label><label className="root-check"><input type="checkbox" checked={menuEvidence&&installEvidence} disabled={busy||!installEvidence} onChange={e=>setMenuEvidence(e.target.checked)}/>匹配开始菜单入口（只作为识别证据）</label></div><div className="actions"><button disabled={busy||!scopeDirty} onClick={()=>void saveScope()}>保存扫描范围</button><button disabled={busy} onClick={()=>{setScopeSelected([]);setScopeDirty(true);setScanMode("batch")}}>清空范围</button><span>{scopeDirty?"选择尚未保存":"批量配置已保存 "+checkedRoots.length+" 个可用根"}</span></div>
     {arr(scopePlan.blocked).length>0&&<p>部分登记根暂不可用，不会扫描：{arr(scopePlan.blocked).map(v=>txt(obj(v).reason)).join("、")}</p>}
   </fieldset>}
   {!hasWindowsScope&&roots.length>0&&<fieldset><legend>本次扫描范围（可多选，不自动开始）</legend>{roots.map(v=>{const r=obj(v),id=txt(r.id);return <label key={id} className="root-check"><input type="checkbox" checked={checkedRoots.includes(id)} disabled={busy||r.enabled!==true||txt(r.path).startsWith("pandian-local-anonymous://")} onChange={()=>{setScanMode("batch");setCheckedRoots(old=>old.includes(id)?old.filter(x=>x!==id):[...old,id])}}/>{txt(r.path)}</label>})}</fieldset>}
   <details aria-label="扫描预算"><summary>高级：本次扫描预算</summary>
    <label>耗时与数量上限 <select aria-label="扫描预算模式" value={budgetMode} disabled={busy} onChange={e=>setBudgetMode(e.target.value)}>
      <option value="default">日常扫描：每个范围 20,000 条或 15 秒</option>
      <option value="historical">旧版对照：每个范围 2,500 条或 4 秒</option>
    </select></label><p>只限制本轮目录枚举。多根合计最多 80,000 条；单个系统调用、安装登记、开始菜单与保存结果另计。到达上限不代表没找到的文件不存在；扫描深度和排除规则仍分别生效。</p>
   </details>
   <SegmentedScan ready={ready} root={root} path={txt(chosen?.path)} depth={num(chosen?.depth)} revision={rootsRevision} blocked={busy||!scopeLoaded} install={hasWindowsScope&&installEvidence} menu={hasWindowsScope&&menuEvidence} onRead={(r,s)=>{setRoot(r);void loadSession(s,r)}} onCompleted={()=>{setScopeLoaded(false);void refreshRoots().then(()=>setScopeLoaded(true)).catch(e=>setError(String(e)));}}/>
   {runningTask&&<div className="actions"><button onClick={()=>void cancelScan()}>取消扫描</button><p>{batchStatus.phase==="shared_evidence"?"正在汇总本轮Windows识别证据":batchStatus.phase==="publishing"?"正在保存待审发现": "正在读取选中目录"} · {txt(roots.map(obj).find(x=>x.id===batchStatus.active_root)?.path)||"当前范围"} · 已枚举 {num(batchStatus.entries_enumerated)} 条（总量未知）</p></div>}
   {arr(batchStatus.results).length>0&&<section aria-label="各根扫描结果" className="root-outcomes"><h3>各范围实际结果</h3>{typeof batchStatus.batch_entries_enumerated==="number"&&<p aria-label="本轮实际枚举">本轮实际枚举 {num(batchStatus.batch_entries_enumerated)} 条目录项（非候选数）。{batchStatus.status==="canceled"?"未完成扫描已取消，旧完整结果不被替换。":""}</p>}{arr(batchStatus.results).map(v=>{const r=obj(v),s=obj(r.staging),counts=obj(r.observed_counts),src=obj(obj(obj(r.source_coverage).provider_policy_v1).sources);return <article key={txt(r.root_id)}>
   <b>{txt(roots.map(obj).find(x=>x.id===r.root_id)?.path)||"已选范围"}</b> · {stateName(txt(r.status))}<p>{r.coverage_complete===true?"本轮范围与规则均完成":"本轮未完全完成"} · {typeof counts.observed_files==="number"?"观察文件 "+counts.observed_files:"文件总数未知"} · {typeof r.entries_enumerated==="number"?"实际枚举 "+num(r.entries_enumerated)+" 条":"实际枚举未知"} · 候选 {typeof s.published_candidates==="number"?s.published_candidates:"未发布"}</p>
   <p>{s.baseline_advanced===true?"本轮可审项目可确认登记":"保留旧完整结果；已观察候选暂不能登记"} {s.provider_baseline_eligible===false?"· 存在未核实识别来源":""}</p>
   <GateReceipt row={r}/><BudgetReceipt value={r.filesystem_budget}/>{r.session_id&&<button disabled={busy} onClick={()=>{setRoot(txt(r.root_id));void loadSession(txt(r.session_id),txt(r.root_id));}}>查看结果</button>}
   {r.source_coverage&&<details><summary>各识别来源</summary><ul>{Object.entries(src).map(([k,p])=><li key={k}>{({registry:"安装登记",pe_version:"系统安装来源联动的 PE 版本",app_paths:"系统应用入口",start_menu:"开始菜单",path:"PATH环境"} as Record<string,string>)[k]||k}：{({complete:"完整",partial:"部分",unavailable:"不可用",canceled:"取消",not_requested:"未选"} as Record<string,string>)[txt(obj(p).status)]||"未知"}</li>)}</ul><details><summary>高级证据收据</summary><pre>{JSON.stringify(r.source_coverage,null,2)}</pre></details></details>}
   </article>})}</section>}
   {!ready&&<p>请先建立独立台账。</p>}
   {chosen&&<p>当前范围：<b>{txt(chosen.path)}</b>　最大深度 {num(chosen.depth)}；不会自动扫描其他位置。</p>}
   <JavaRuntimeRefs roots={roots} revision={rootsRevision} disabled={busy||!scopeLoaded} onChanged={()=>{setScopeLoaded(false);void refreshRoots().then(()=>setScopeLoaded(true)).catch(e=>setError(String(e)))}}/>
   <CacheRefs roots={roots} revision={rootsRevision} disabled={busy||!scopeLoaded} onChanged={()=>{setScopeLoaded(false);void refreshRoots().then(()=>setScopeLoaded(true)).catch(e=>setError(String(e)))}}/>
   {chosen&&<RootExcludes key={root} root={root} onSaved={()=>setReload(n=>n+1)}/>}
   <p role="status">{status}</p>{error&&<p role="alert" className="trial-error">{error}</p>}
   {sessions.length>0&&<label>查看一次真实扫描记录<select aria-label="扫描记录" value={session} disabled={busy} onChange={e=>void loadSession(e.target.value)}><option value="">尚未选择结果</option>{sessions.map(v=>{const o=obj(v);return <option value={txt(o.id)} key={txt(o.id)}>{txt(o.started_at)} · {stateName(txt(o.status))} · {txt(o.id).slice(0,8)}</option>})}</select></label>}
   {session&&<div className="discovery-results">
    <EntryLeads key={"entry-leads"+session+root} root={root} session={session} revision={num(list.revision)} onChanged={()=>{clear();setReload(n=>n+1)}} />
    <Suites key={"suite-"+session+root} root={root} session={session} reload={reload} onChanged={()=>{clear();setReload(n=>n+1)}}/><ArchivePackages key={"archive-"+session+root} root={root} session={session} reload={reload} disabled={busy} onChanged={()=>{clear();setReload(n=>n+1)}}/><ProductVersions key={"product-"+session+root} root={root} session={session} reload={reload} disabled={busy} onChanged={()=>{clear();setReload(n=>n+1)}}/><GitWorkspaces key={"git-"+session+root} root={root} session={session} reload={reload} disabled={busy} onChanged={()=>{clear();setReload(n=>n+1)}}/><Resources key={"resource-"+session+root} root={root} session={session} reload={reload} disabled={busy} onChanged={()=>{clear();setReload(n=>n+1)}}/><Environments key={session+root} root={root} session={session} reload={reload} disabled={busy} onChanged={()=>{clear();setReload(n=>n+1)}}/><h3>本次覆盖与待审候选</h3><PersonalAdvice key={"personal-advice"+session+root} root={root} session={session} revision={num(list.revision)} disabled={busy} onChanged={()=>{clear();setReload(n=>n+1)}}/><ReviewQuestions key={"questions"+session+root} root={root} session={session} revision={num(list.revision)} disabled={busy} onChanged={()=>{clear();setReload(n=>n+1)}}/><ExclusionLog key={session} root={root} sid={session}/>{overview.baseline_advanced===true&&<FindObserved key={"find"+session} sid={session} rootPath={txt(roots.map(obj).find(r=>txt(r.id)===root)?.path)} onChanged={()=>{clear();setReload(n=>n+1)}}/>}
    <p>状态：{stateName(txt(overview.scan_outcome)||txt(overview.status))} · 已观察分段 {num(coverage.observed_segments)} · 未完整覆盖 / 排除 {num(coverage.segments_not_fully_covered)} · {overview.baseline_advanced===true?"保留本次完整结果":"本次范围不完整，不替换之前完整结果"}</p>
    {(overview.scan_outcome==="limited"||overview.baseline_advanced===false)&&<p>已观察候选可查看，但本次未核实全部范围或来源，旧完整结果未替换；暂不能登记这些待审项。可只选择其中一个具体文件夹，再开始扫描。</p>}{overview.partial_filesystem_preview===true&&<p>只能预览已核实的局部分支，不代表整根完整。由于覆盖未知而延迟的候选 {typeof overview.deferred_unknown_coverage==="number"?overview.deferred_unknown_coverage:"未知"} 条。</p>}
    <GateReceipt row={overview}/><BudgetReceipt value={overview.filesystem_budget}/><details><summary>本次历史来源收据与覆盖（不等于实际文件总数）</summary><pre>{JSON.stringify({coverage,provider_policy:overview.provider_policy,deferred_unknown_coverage:overview.deferred_unknown_coverage},null,2)}</pre></details>
    <div className="discovery-actions">
     <label>类型<select aria-label="类型筛选" value={kind} disabled={busy} onChange={e=>{setKind(e.target.value);filterReset()}}><option value="">全部类型</option>{["app","project","package","cli_tool","learning_collection","archive","unknown"].map(k=><option value={k} key={k}>{name(k)}</option>)}</select></label>
     <label>判断等级<select aria-label="判断等级" value={tier} disabled={busy} onChange={e=>{setTier(e.target.value);filterReset()}}><option value="">全部等级</option>{["pending_review","auto_recommended","excluded_log"].map(k=><option key={k} value={k}>{name(k)}</option>)}</select></label>
     <label>审阅状态<select aria-label="审阅状态" value={reviewState} disabled={busy} onChange={e=>{setReviewState(e.target.value);filterReset()}}><option value="open">待继续审阅</option><option value="">全部记录</option><option value="accepted">已登记</option><option value="rejected">已拒绝</option></select></label>
     <label>每页条数<select aria-label="每页条数" value={pageSize} disabled={busy} onChange={e=>{setPageSize(Number(e.target.value));setPage(1)}}>{[10,20,50,100].map(x=><option key={x} value={x}>{x} 条</option>)}</select></label>
     <button disabled={busy||pageReviewable.length===0||(!all&&new Set([...included,...pageReviewable]).size>250)} onClick={()=>pageSelect()}>选中本页可审项目</button><button disabled={busy||num(list.reviewable_matches)===0} onClick={()=>{if(included.length&&!window.confirm("将以当前筛选全部可审项目替换已有明确手选；取消可保留手选。继续？"))return;selectionRevision.current=num(list.revision);setAll(true);setRecommendAll(false);setExcluded([]);setIncluded([]);setIncludedTiers({});setPreview({})}}>选择当前筛选的全部可审项目</button><button disabled={busy||pageRecommended.length===0||(!all&&!recommendAll&&new Set([...included,...pageRecommended]).size>250)} onClick={()=>pageSelect(true)}>本页推荐</button>
     <button disabled={busy||num(list.recommended_reviewable)===0||all} onClick={()=>{const count=num(list.recommended_reviewable);if(!window.confirm("当前筛选全部分页共有 "+count+" 条推荐候选；将把它们与已明确手选合并。仅登记经预览并确认的条目。继续？"))return;if(!included.length)selectionRevision.current=num(list.revision);setRecommendAll(true);setPreview({})}}>筛选内推荐</button>
     <button disabled={busy||!hasSelection} onClick={clear}>清空选择</button>
     <button disabled={busy||!selectionVerified||selectedCount===0} onClick={()=>void previewAll()}>高级：查看选择范围</button>
     <button className="primary" disabled={busy||!selectionVerified||selectedCount===0} onClick={()=>void prepareReview("accept")}>登记所选（{selectedCount}）</button><button disabled={busy||!selectionVerified||selectedCount===0} onClick={()=>void prepareReview("reject")}>拒绝所选</button>
    </div>
    <details className="trial-preview"><summary>批量修改候选分类</summary>
     <p>只处理所选当前筛选，跨页选择也有效。不改变识别证据、归属或已登记项目；此分类仅用于本轮。</p>
     <label>改为<select aria-label="批量目标类别" value={bulkKind} disabled={busy} onChange={e=>setBulkKind(e.target.value)}><option value="">请选择类别</option>{["app","project","package","cli_tool","learning_collection","archive","script","component","resource","environment","unknown"].map(k=><option value={k} key={k}>{name(k)}</option>)}</select></label>
     <button disabled={busy||!selectionVerified||!selectedCount||!bulkKind} onClick={()=>void previewBulk()}>预览分类（{selectedCount}）</button>
     {bulkPlan.digest&&<aside aria-label="批量分类确认"><h4>确认分类：{num(bulkPlan.changed_count)} 条 → {name(txt(bulkPlan.after_kind))}</h4><p>选择 {num(bulkPlan.selected_count)} 条；原类别相同 {num(bulkPlan.unchanged_count)} 条，受人工固定决定保护 {num(bulkPlan.protected_pinned)} 条。</p><ul>{Object.entries(obj(bulkPlan.before_counts)).map(([k,n])=><li key={k}>{name(k)}：{num(n)} 条</li>)}</ul><button className="primary" disabled={busy||!num(bulkPlan.changed_count)} onClick={()=>void confirmBulk()}>确认批量分类</button><button disabled={busy} onClick={()=>setBulkPlan({})}>取消分类</button></aside>}
    </details>
    {bulkReceipt.batch_id&&<aside aria-label="批量分类结果"><p>本轮已修改 {num(bulkReceipt.changed_count)} 条。</p><button disabled={busy} onClick={()=>void undoBulk()}>撤销本次分类</button></aside>}
    <p>匹配 {num(list.total_matches)} 条 · 可审 {num(list.reviewable_matches)} 条 · 第 {page} 页 · {selectionVerified||!hasSelection?"已选 "+selectedCount+" 条":"正在核对选择"}</p>
    <p aria-label="选择作用域">明确手选/本页加入 {included.length} 条{selectionVerified?"，其中筛选外 "+num(selectionSummary.value.manual_outside_filter)+" 条":""}；当前页推荐 {pageRecommended.length} 条；筛选内跨页推荐 {num(list.recommended_reviewable)} 条{recommendAll&&selectionVerified?"（本次自动加入 "+num(selectionSummary.value.automatic_selected_count)+" 条，不重复手选）":""}。</p>
    {selectionSummary.key===selectionKey&&selectionSummary.error&&<p role="alert">所选范围尚未核实；请清空并重新确认，未登记：{selectionSummary.error}</p>}
    <div className="discovery-grid"><div><ul className="candidate-list">{arr(list.items).map(v=>{const r=obj(v),id=txt(r.id);return <li key={id}>
      <input aria-label={"选择 "+(txt(r.display_name)||id.slice(0,8))} type="checkbox" disabled={r.reviewable!==true||busy||(!all&&included.length>=250&&!included.includes(id))} checked={isSelected(r)} onChange={()=>toggle(id,r)}/>
      <button onClick={()=>setSelected(v)}><b>{txt(r.display_name)||"根目录候选"}</b><small>{name(txt(r.kind))}{r.distribution_record_member===true?"（发行清单成员）":""}{r.distribution_record_anchor===true?"（发行元数据）":""}{r.suite_evidence_incomplete===true?"（合集关系未核实）":""}{r.kind==="component"&&r.membership==="child"?"（仅随附展示）":""}{r.manually_classified_for_scan===true?"（本轮人工分类）":""} · {name(txt(r.tier))} · {name(txt(r.membership))} · {({unreviewed:"待审",deferred:"继续审阅",accepted:"已登记",rejected:"已拒绝",ignored_once:"本轮忽略",ignored_forever:"已忽略"} as Record<string,string>)[txt(r.review_state)]||"状态未知"}</small></button>
     </li>})}</ul>
     <div className="actions"><button disabled={page<=1||busy} onClick={()=>setPage(page-1)}>上一页</button><button disabled={busy||page*pageSize>=num(list.total_matches)} onClick={()=>setPage(page+1)}>下一页</button></div></div>
     <aside className="candidate-detail">{selected&&(()=>{const r=obj(selected);return <><h4>{txt(r.display_name)||"候选详情"}</h4><p>{name(txt(r.membership))}（规则依据，不证明真实归属）</p><p>依据：{basisName(txt(r.membership_basis))}</p>{r.suite_evidence_incomplete===true&&<p role="status">共同分发或成员关系的核验范围不完整。不会将独立项目归到此合集，也不能普通登记为合集；请单独选择该目录完整重新扫描。</p>}{r.kind==="archive"&&<p>原始归档不作为可运行主项登记；请使用本轮「原始归档与已解压部署」区域查看状态与保护关联。</p>}{r.distribution_record_member===true&&<p>发行清单已核对路径、大小、哈希和物理身份，说明记录中的分发成员关系，不证明用户只通过某一软件使用，也不是独立软件去重或删除依据。</p>}{r.distribution_record_anchor===true&&<p>这是实际发行元数据目录，不是独立软件；关系线索列出本轮核实的成员。</p>}{r.kind==="component"&&r.membership==="child"&&<p>此组件有本轮实际关系证据，保留物理身份并随上级展示；不作为独立软件登记或计数。下方可查看所属项目。如果你确认它应独立管理，可明确纠正当前物理身份，再重新扫描。</p>}{r.manually_classified_for_scan===true&&<p>本轮人工分类：{name(txt(r.kind))}；原识别：{name(txt(r.recognized_kind))}。</p>}{r.distribution_record_anchor===true?<p>发行元数据仅供查看，不单独登记。</p>:overview.baseline_advanced===true?<PinDecision key={session+txt(r.id)} row={r} sid={session} revision={num(list.revision)} onChange={()=>{clear();setReload(n=>n+1)}}/>:<p>这一轮没有建立完整基线，不能据此固定分类。可以只选这个项目的目录再扫描；既有决定未改变。</p>}<RelationDetails key={session+txt(r.location_ref)} root={root} session={session} candidate={txt(r.location_ref)} />
{r.source_declaration_state==="local_statement"&&<p role="note">来源说明与当前目录、入口证据吻合。这里只确认这一条本地声明，不代表已验证发布方、真实使用方式或程序能运行。登记前会再次核对。{txt(obj(r.source_declaration_evidence).document_label)&&<> 本地说明：{txt(obj(r.source_declaration_evidence).document_label)}。</>}{arr(obj(r.source_declaration_evidence).entry_labels).length>0&&<> 对应入口：{arr(obj(r.source_declaration_evidence).entry_labels).map(txt).join("、")}（锁定待核）。</>}</p>}{r.source_declaration_state==="ambiguous"&&<p role="note">来源说明存在歧义、相互矛盾、超出核验上限或入口无法唯一对应，暂不猜测便携版、自部署或独立工具。请结合实际用途判断。</p>}{r.source_declaration_state==="ambiguous"&&!!obj(r.withheld_source_context).reason&&<details><summary>为什么保留待判断？查看本轮说明文件</summary><p>{({incomplete_observation:"有说明未读全、扫描范围不完整或超过上限；请先补全扫描。",competing_statements:"本轮读到不同的来源说法，未选择任意一个作为归属。",unverified_side_document:"一份说明支持候选，另一份文字的用途不能可靠判断。这并不等于两份文档互相矛盾。",needs_review:"本地文档或入口不足以确认来源；以下是本轮读到的线索。"} as Record<string,string>)[txt(obj(r.withheld_source_context).reason)]}</p><ul>{arr(obj(r.withheld_source_context).documents).map((v,i)=>{const d=obj(v);return <li key={i}>{txt(d.document_label)||"本地说明 "+(i+1)}：{({not_fully_read:"未完整读取",portable_official:"文档声明为便携发行",self_deployed:"文档声明是自行从源码部署",independent_cli:"文档声明是独立命令行工具",unresolved_source_wording:"提及来源，但不能作为肯定证据",neutral_metadata:"仅含已识别的版本元数据",repack_statement:"文档描述第三方整合包",suite_statement:"文档描述套件入口",other_text_not_verified:"其他文字，未用作来源证据"} as Record<string,string>)[txt(d.role)]||"未分类说明"}</li>})}</ul><p>这里只展示本地文档怎么说，不代表已经核实。也可以先保留待判断。</p></details>}{r.source_declaration_state==="unavailable"&&<p role="note">当前范围或来源证据未完整核实。保留待判断，请完整扫描后再核对。</p>}{r.rule_conflict===true&&<section aria-label="规则包冲突"><h4>外部规则冲突：需要人工判断</h4><p>同级规则给出了互斥分类，未按导入顺序选择赢家。</p><ul>{arr(r.candidate_evidence).map(obj).filter(e=>e.source_kind==="pack").map(e=><li key={txt(e.rule_code)}><strong>{txt(e.pack_id)} · {txt(e.pack_version)}</strong> · {txt(e.rule_code)}：{name(txt(e.suggested_kind))} / {txt(e.suggested_delivery)} · 置信分 {num(e.confidence)}</li>)}</ul></section>}<p>建议置信分：{num(r.score)}（不是已验证概率）</p><ul>{arr(r.entries).map(e=>{const p=obj(e);return <li key={txt(p.id)}>{txt(p.label)||"入口"} · {name(txt(p.role))} · 需要复核</li>})}</ul><details><summary>识别证据</summary><pre>{JSON.stringify(r.candidate_evidence,null,2)}</pre></details></>})()}</aside>
    </div>
    {preview.digest&&<aside aria-label="选择预览"><h4>仅预览：{num(preview.selected_count)} 条</h4><p>{preview.all_filtered_pages===true?"涵盖所有筛选分页":"按逐条明确勾选的范围"}，人工去选 {num(preview.excluded_matching_reviewable)} 条，不可审 {num(preview.non_reviewable_not_selected)} 条。仅供高级检查；{num(preview.changed_rows)} 条记录被修改。</p><details><summary>展开查看选择样例</summary><ul>{arr(preview.sample).map(v=>{const r=obj(v);return <li key={txt(r.id)}>{txt(r.display_name)||"根目录候选"} · {name(txt(r.kind))} · {name(txt(r.membership))}</li>})}</ul></details></aside>}
    {reviewPlan.digest&&<aside aria-label="实际登记确认" className="trial-preview"><h4>{reviewAction==="accept"?"确认登记":"确认拒绝"}</h4><p>选中 {num(reviewPlan.selected_count)} 条；符合登记条件 {num(reviewPlan.eligible_before_disk_check)} 条；其他 {Math.max(0,num(reviewPlan.selected_count)-num(reviewPlan.eligible_before_disk_check))} 条保留待审。文件不会被启动或移动。</p>{num(reviewPlan.new_pinned_executable_entries)>0&&<p>登记 {num(reviewPlan.new_pinned_executable_entries)} 个已人工钉选的独立 EXE 的锁定入口，仍需核对，不会执行。</p>}{num(reviewPlan.repair_missing_pinned_entries)>0&&<p>仅补录 {num(reviewPlan.repair_missing_pinned_entries)} 个同一物理身份的历史缺失入口，保留原项目、备注和其它字段；确认后可撤销。</p>}<details><summary>不符合条件的原因</summary><pre>{JSON.stringify(reviewPlan.not_eligible_reasons,null,2)}</pre></details><button className="primary" disabled={busy} onClick={()=>void confirmReview()}>确认{reviewAction==="accept"?"登记":"拒绝"}</button><button disabled={busy} onClick={()=>setReviewPlan({})}>取消</button></aside>}
    {reviewResult.succeeded&&<aside aria-label="审阅结果"><h4>成功 {arr(reviewResult.succeeded).length} 条，失败 {arr(reviewResult.failed).length} 条</h4><p>失败对象仍保留待审，不会被假装登记成功。</p><details><summary>失败原因</summary><pre>{JSON.stringify(reviewResult.failed,null,2)}</pre></details><button onClick={goLibrary}>打开项目库搜索</button><button disabled={busy||!reviewResult.batch_id} onClick={()=>void undoReview()}>撤销该批次</button></aside>}
   </div>}
 </section>
}
