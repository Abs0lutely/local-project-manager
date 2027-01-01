import {useEffect,useRef,useState} from "react";
import {rpc,Json,JsonObject} from "./rpc";
import {ORDINARY_DRAFT_FORMAT,OrdinaryComponentDraftCard} from "./componentRuleAdvice";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const arr=(v:Json|undefined):JsonObject[]=>Array.isArray(v)?v.map(obj):[];
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
const status:Record<string,string>={confirmed:"已人工确认的样本",proposed_unknown:"结构匹配，归属未知",existing_lock:"人工决定保护",conflict:"存在冲突，不能推定归属",withheld:"证据变化或不足",different_structure:"结构不同，不适用",no_matching_observation:"没有本轮相符文件观测"};
const reason:Record<string,string>={parent_deployment_not_independent_current:"父登记不是当前独立项目",current_parent_observation_disagrees:"父项目当前证据冲突",parent_entry_structure_or_known_delivery_different:"项目入口结构或已知交付形态不同",same_path_physical_identity_changed_or_unreadable:"同路径物理对象变化或不可核实",parent_entry_observation_changed_or_unavailable:"项目入口文件已换物或本轮观测不足",manual_override_has_priority:"已有人工分类，优先保护",same_physical_object_multiple_observed_paths:"本轮同物理多路径",actual_v76_sample_rechecked:"实际人工确认样本仍有效",existing_registration_or_nested_deployment_boundary:"已有登记或嵌套独立部署边界",current_child_candidate_competing_evidence:"子项有其他识别线索",structure_matches_but_ownership_unproven:"还需用户判断实际使用",parent_not_in_current_candidate_projection:"当前没有可核实的父项目候选"};
export function DryReview({simulation,mode="draft"}:{simulation:JsonObject;mode?:"draft"|"enable"}){
 const counts=obj(simulation.counts);
 return <section className="question-answer" aria-label="个人草案只读模拟"><h4>当前范围的结构匹配预览</h4>
 <p>已登记项目 {String(simulation.registered_projects_considered??0)} 项，限定本轮观测；不是实际 T3 规则执行或置信度裁决。</p>
 <ul>{Object.entries(status).map(([k,label])=><li key={k}>{label}：{String(counts[k]??0)}</li>)}</ul>
 <ul>{arr(simulation.items).map(x=><li key={str(x.parent_ref)+str(x.child_ref)}><span className="pl-path">{str(x.parent_path)} → {str(x.child_path)}</span> · <strong>{status[str(x.state)]||"未知"}</strong> · {reason[str(x.reason)]||"请人工核实"}</li>)}</ul>
 <p>未证明的匹配不会变成父子关系；人工决定和已有关系不变。范围外、不同结构或旧扫描不能套用。{simulation.can_save_disabled!==true?"当前证据不足，不允许继续。":mode==="enable"?"仅启用下一次普通单根扫描的待审提示，不会自动归属。":"本次仅可保存为禁用草案，须另行审核启用待审提示。"}</p></section>
}
export function DraftFromSuggestion({root,session,revision,suggestion,disabled,onChanged}:{root:string;session:string;revision:number;suggestion:JsonObject;disabled:boolean;onChanged:()=>void}){
 const [plan,setPlan]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[notice,setNotice]=useState(""),[error,setError]=useState("");
 const lock=useRef(false),seq=useRef(0);
 useEffect(()=>{seq.current++;setPlan({});setError("")},[root,session,revision,suggestion.suggestion_id]);
 const request={root_id:root,session_id:session,expected_revision:revision,suggestion_id:str(suggestion.suggestion_id)};
 const current=plan.expected_revision===revision&&plan.suggestion_id===suggestion.suggestion_id;
 async function prepare(){
  if(lock.current||!request.suggestion_id)return;lock.current=true;setBusy(true);setPlan({});setNotice("");setError("");const token=++seq.current;
  try{const r=obj(await rpc("rules.personal_preview",request));if(seq.current===token)setPlan(r)}catch(e){if(seq.current===token)setError(String(e))}finally{lock.current=false;setBusy(false)}
 }
 async function save(){
  if(lock.current||!current||obj(plan.simulation).can_save_disabled!==true)return;lock.current=true;setBusy(true);setError("");const token=seq.current;
  try{const r=obj(await rpc("rules.personal_save",{...request,digest:str(plan.digest),confirm:true}));
   if(r.is_enabled!==false||r.activation_supported!==false)throw Error("核心未确认禁用草案状态");
   if(seq.current===token){setNotice("已保存个人禁用草案。请到识别规则查看或撤回；没有自动改变任何归属。");setPlan({});}onChanged();
  }catch(e){if(seq.current===token)setError(String(e))}finally{lock.current=false;setBusy(false)}
 }
 return <section aria-label="创建个人禁用草案"><p>如希望保留这条建议，可以先看模拟结果，再决定是否保存禁用草案。本处只保存；请在识别规则中另行启用待审提示。</p>
 <button disabled={disabled||busy} onClick={()=>void prepare()}>预览个人规则草案</button>
 {error&&<p role="alert">{error}</p>}{notice&&<p role="status">{notice}</p>}
 {current&&<><DryReview simulation={obj(plan.simulation)}/><button className="primary" disabled={busy||disabled||obj(plan.simulation).can_save_disabled!==true} onClick={()=>void save()}>确认保存为禁用草案</button><button disabled={busy} onClick={()=>setPlan({})}>取消草案预览</button></>}
 </section>
}
export function PersonalDraftList({ready,visible,onChanged}:{ready:boolean;visible:boolean;onChanged:()=>void}){
 const [data,setData]=useState<JsonObject>({}),[selected,setSelected]=useState(""),[sim,setSim]=useState<JsonObject>({}),[plan,setPlan]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[notice,setNotice]=useState(""),[error,setError]=useState(""),[togglePlan,setTogglePlan]=useState<JsonObject>({});
 const lock=useRef(false);
 async function refresh(){try{setData(obj(await rpc("rules.personal_list",{})))}catch(e){setError(String(e))}}
 useEffect(()=>{if(ready&&visible){setPlan({});setSim({});setTogglePlan({});void refresh()}},[ready,visible]);
 const revision=typeof data.revision==="number"?data.revision:0;
 async function act(row:JsonObject,mode:"simulate"|"withdraw"|"enable"|"disable"){
  if(row.variant===ORDINARY_DRAFT_FORMAT||lock.current||((mode==="disable")?row.state!=="enabled_advice":row.state!=="disabled_draft"))return;lock.current=true;setBusy(true);setSelected(str(row.id));setPlan({});setSim({});setTogglePlan({});setError("");setNotice("");
  try{if(mode==="simulate"){const s=obj(obj(row.manifest).source);const r=obj(await rpc("rules.personal_simulate",{id:str(row.id),root_id:str(s.root_id),session_id:str(s.session_id),expected_revision:revision}));setSim(obj(r.simulation))}
   else if(mode==="withdraw")setPlan(obj(await rpc("rules.personal_withdraw_preview",{id:str(row.id),expected_revision:revision})))
   else {const s=obj(obj(row.manifest).source);const q={id:str(row.id),root_id:str(s.root_id),session_id:str(s.session_id),expected_revision:revision,enabled:mode==="enable"};const r=obj(await rpc("rules.personal_advice_preview",q));setTogglePlan({...r,request:q})}
  }catch(e){setError(String(e))}finally{lock.current=false;setBusy(false)}
 }
 async function withdraw(){
  if(lock.current||plan.expected_revision!==revision||plan.id!==selected)return;lock.current=true;setBusy(true);setError("");
  try{const r=obj(await rpc("rules.personal_withdraw",{id:selected,expected_revision:revision,digest:str(plan.digest),confirm:true}));if(r.withdrawn!==true||r.is_enabled!==false)throw Error("核心未确认撤回");setPlan({});setNotice("已撤回草案，保留原始审计记录。");onChanged();await refresh()}catch(e){setError(String(e));setPlan({})}finally{lock.current=false;setBusy(false)}
 }
 async function applyToggle(){
  if(lock.current||togglePlan.expected_revision!==revision||togglePlan.id!==selected)return;
  lock.current=true;setBusy(true);setError("");
  try{const q=obj(togglePlan.request);const r=obj(await rpc("rules.personal_advice_apply",{...q,digest:str(togglePlan.digest),confirm:true}));if(r.is_enabled!==q.enabled||r.mode!=="pending_relationship_advice_only"||r.scanned!==false)throw Error("核心未确认仅待审建议状态");
   setNotice(q.enabled===true?"已启用待审建议。请单独选择原范围进行普通扫描；不会自动扫描或登记。":"已禁用这一条待审建议；其他已启用规则不受影响。旧扫描不再可用，重新扫描即可；正式归属保持。");
   setTogglePlan({});onChanged();await refresh()
  }catch(e){setError(String(e));setTogglePlan({})}finally{lock.current=false;setBusy(false)}
 }
 return <section className="card" aria-label="个人禁用草案"><h3>个人规则草案与待审建议</h3><p>普通配套草案只保存和查看历史条件，不能启用或模拟。已登记项目的个人草案默认禁用，只有另行明确启用后，才在原物理范围的普通单根扫描中提供配套待审建议；不是自动归属或完整 T3 优先级裁决。最多同时启用4条个人待审建议与4个外部规则包，两者分别提供归属建议和分类证据；分段、多根扫描暂不支持。创建新草案或首次启用前须暂停外部分类规则，重新用内置分类扫描；已启用的规则可并存。部分专业登记仍须先禁用附加规则再重扫。</p>
 <button disabled={!ready||busy} onClick={()=>{setPlan({});setSim({});void refresh()}}>刷新个人草案</button>
 {error&&<p role="alert">{error}</p>}{notice&&<p role="status">{notice}</p>}
 {arr(data.items).length===0&&<p>暂无个人草案。从普通项目库的配套纠错建议或发现中心的学习建议开始。</p>}
 {arr(data.items).map(row=>{if(row.variant===ORDINARY_DRAFT_FORMAT)return <OrdinaryComponentDraftCard key={str(row.id)} row={row}/>;const m=obj(row.manifest),condition=obj(m.condition),source=obj(m.source);return <article key={str(row.id)} className="question-card"><h4>{row.state==="withdrawn"?"已撤回（保留历史）":row.state==="disabled_draft"?"已保存 · 禁用":row.state==="enabled_advice"?"已启用 · 仅待审建议":"草案证据不可核实"}</h4>
 <p>精确相对位置：{str(condition.exact_relative_component_path)||"未知"}；父项目入口条件：{Array.isArray(condition.parent_entry_structure)?condition.parent_entry_structure.map(e=>Array.isArray(e)?(e[0]==="primary"?"主入口":"辅助入口")+" · "+str(e[1]):"未知").join("；"):"未知"}。已确认样本 {arr(source.sample_refs).length} 例。</p><p>登记范围：<span className="pl-path">{str(row.scope_path_current_registration)||"当前找不到登记范围"}</span>；扫描 {str(source.session_id).slice(0,10)}{row.source_session_is_current_baseline===true?"（仍为当前基线，尚需复核）":"（已非当前基线）"}。</p>
 <p>只能在上述物理扫描范围内生成建议。禁用草案的原始结构模拟不能跨轮复用；已启用时每次新扫描都重新核对原样本和本轮证据，不会在其他目录生效。</p>
 <div className="actions"><button disabled={busy||row.state!=="disabled_draft"||row.source_session_is_current_baseline!==true} onClick={()=>void act(row,"simulate")}>重新查看只读模拟</button><button disabled={busy||row.state!=="disabled_draft"} onClick={()=>void act(row,"withdraw")}>预览撤回草案</button><button disabled={busy||row.state!=="disabled_draft"||row.source_session_is_current_baseline!==true} onClick={()=>void act(row,"enable")}>预览启用待审建议</button><button disabled={busy||row.state!=="enabled_advice"} onClick={()=>void act(row,"disable")}>预览禁用待审建议</button><button disabled title="个人自动归属与完整优先级裁决尚未支持">暂不支持自动归属</button></div>
 {selected===row.id&&sim.state&&<DryReview simulation={sim}/>}
 {selected===row.id&&togglePlan.digest&&<section aria-label="个人待审建议启停确认"><h4>{togglePlan.enabled===true?"预览启用待审建议":"预览禁用待审建议"}</h4><p>当前启用的个人建议 {arr(obj(togglePlan.before_set).personal).length} 条、外部规则包 {arr(obj(togglePlan.before_set).packs).length} 个。本次仅启停所选规则。</p>
 {togglePlan.enabled===true?<DryReview mode="enable" simulation={obj(togglePlan.simulation)}/>:<p>禁用后新的扫描不再生成此建议。已经正式确认的归属及人工锁保持，旧扫描不能借用这项规则。</p>}
 <button className="primary" disabled={busy||togglePlan.enabled===true&&obj(togglePlan.simulation).can_save_disabled!==true} onClick={()=>void applyToggle()}>{togglePlan.enabled===true?"确认启用待审建议":"确认禁用待审建议"}</button><button disabled={busy} onClick={()=>setTogglePlan({})}>取消启停个人建议</button></section>}
 {selected===row.id&&plan.digest&&<section aria-label="撤回个人草案确认"><p>仅撤回本草案，保留原始记录；不变更资产、文件、分类、其他规则或已有关系。</p><button className="primary" disabled={busy} onClick={()=>void withdraw()}>确认撤回个人草案</button><button disabled={busy} onClick={()=>setPlan({})}>取消撤回</button></section>}
 </article>})}</section>
}
