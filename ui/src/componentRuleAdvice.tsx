import {useEffect,useRef,useState} from "react";
import {rpc} from "./rpc";
import "./componentRuleAdvice.css";

type Pattern={parent:{kind:string;manifest:string;entry:string};child:{kind:string;marker:string;config:string};relative_component_path:string};
type Example={relation_revision:number;parent_path:string;child_path:string};
type Advice={scope:{root_path:string};pattern:Pattern;examples:Example[];sample_count:2};
type Readback={revision:number;advice:Advice|null;error:boolean};
const obj=(x:unknown):x is Record<string,unknown>=>!!x&&typeof x==="object"&&!Array.isArray(x);
function parse(raw:unknown,revision:number):Advice|null{
 if(!obj(raw)||raw.revision!==revision||raw.pure_read!==true||raw.writes_rules!==false||raw.automatic_relation_write!==false||raw.changes_category!==false||raw.execution_verified!==false)throw Error("invalid advice");
 if(raw.state==="insufficient"&&raw.suggestion===null)return null;
 const v=raw.suggestion;
 if(raw.state!=="available"||!obj(v)||v.status!=="review_only_not_a_rule"||v.sample_count!==2||
   v.scope_limit!=="same_latest_complete_saved_root_only"||v.saved_vault_note_path_unavailable!==true||
   !obj(v.scope)||typeof v.scope.root_path!=="string"||!obj(v.pattern)||typeof v.pattern.relative_component_path!=="string"||
   !obj(v.pattern.parent)||!obj(v.pattern.child)||!["node","rust"].includes(String(v.pattern.parent.kind))||
   typeof v.pattern.parent.manifest!=="string"||typeof v.pattern.parent.entry!=="string"||v.pattern.child.kind!=="obsidian_vault"||
   typeof v.pattern.child.marker!=="string"||typeof v.pattern.child.config!=="string"||!Array.isArray(v.examples)||v.examples.length!==2||
   v.examples.some(e=>!obj(e)||typeof e.parent_path!=="string"||typeof e.child_path!=="string"||
     typeof e.relation_revision!=="number"||!Number.isSafeInteger(e.relation_revision)||e.relation_revision<1||e.relation_revision>revision))
   throw Error("invalid advice");
 return v as unknown as Advice;
}


export const ORDINARY_DRAFT_FORMAT="ordinary_component_draft_v1";
type DraftManifest={format:string;pack_id:string;version:string;condition:Pattern&{parent:Pattern["parent"]&Record<string,unknown>};source:{scope:{root_path:string};examples:Example[];saved_vault_note_path_unavailable:true;verification:string}};
function draftManifest(v:unknown):DraftManifest{
 if(!obj(v)||v.format!==ORDINARY_DRAFT_FORMAT||typeof v.pack_id!=="string"||v.version!=="1.0.0"||
  v.activation_supported!==false||v.automatic_relation_write!==false||v.changes_category!==false||v.intent!=="suggest_component_review_only"||
  !obj(v.source)||!obj(v.source.scope)||typeof v.source.scope.root_path!=="string"||v.source.saved_vault_note_path_unavailable!==true||
  !["saved_structure_and_bounded_live_endpoint_checks","saved_structure_only"].includes(String(v.source.verification))||
  !obj(v.condition)||!obj(v.condition.parent)||!obj(v.condition.child)||!["node","rust"].includes(String(v.condition.parent.kind))||
  typeof v.condition.parent.manifest!=="string"||typeof v.condition.parent.entry!=="string"||typeof v.condition.parent.entry_basis!=="string"||
  typeof v.condition.relative_component_path!=="string"||v.condition.child.kind!=="obsidian_vault"||
  typeof v.condition.child.marker!=="string"||typeof v.condition.child.config!=="string"||v.condition.child.saved_note_identity!==true||
  !Array.isArray(v.source.examples)||v.source.examples.length!==2||v.source.examples.some(e=>!obj(e)||typeof e.parent_path!=="string"||typeof e.child_path!=="string"||!Number.isSafeInteger(e.relation_revision)))throw Error("草案证据不一致");
 return v as unknown as DraftManifest;
}
const display=(v:unknown)=>typeof v==="string"?v:"";
function DraftFacts({manifest:m}:{manifest:DraftManifest}){
 const p=m.condition.parent,c=m.condition.child;
 return <>
 <p className="original-path">保存时范围：{m.source.scope.root_path}</p>
 <p>主项目条件：{p.kind==="node"?"Node":"Rust"} · {p.manifest} · {p.entry}（入口依据：{display(p.entry_basis)}）</p>
 {p.kind==="node"&&<p>清单依据：{display(p.metadata_basis)}；private：{p.private===true?"是":"否"}{Array.isArray(p.vite_layout)? "；Vite 文件："+p.vite_layout.join("、"):""}</p>}
 {p.kind==="rust"&&<p>入口类型：{display(p.entry_kind)}；声明工作区：{p.workspace_declared===true?"是":"否"}</p>}
 <p>配套条件：精确相对目录 {m.condition.relative_component_path} · Obsidian · {c.marker}/{c.config} · 已有笔记结构证据。</p>
 <p>两组人工确认来源（历史记录）</p>
 <ul className="component-advice-examples">{m.source.examples.map(e=><li key={e.relation_revision}>
  <span className="original-path component-advice-path">{e.parent_path}</span><span className="component-advice-arrow" aria-label="归属">→</span>
  <span className="original-path component-advice-path">{e.child_path}</span></li>)}</ul>
 <p>笔记证据来自保存时的完整盘点，未逐个重查笔记。此草案仅历史查看，未验证当前归属，不能启用、模拟或自动应用。</p>
 </>;
}
export function OrdinaryComponentDraftCard({row}:{row:Record<string,unknown>}){
 try{
  if(row.variant!==ORDINARY_DRAFT_FORMAT||row.state!=="ordinary_disabled_draft"||row.is_enabled!==false||row.activation_supported!==false)throw Error("unavailable");
  const m=draftManifest(row.manifest);
  return <article className="question-card component-rule-advice" aria-label="普通配套禁用草案"><h4>普通配套规则草案 · 已保存 / 禁用</h4><DraftFacts manifest={m}/><p>仅保留原纠错证据和限定条件，不是已启用的规则。撤回原配套关系不会自动修改或启用历史草案。</p></article>
 }catch{return <article className="question-card component-rule-advice" aria-label="普通配套禁用草案"><h4>普通配套草案证据不可核实</h4><p>无法安全显示历史草案；不会应用。</p></article>}
}
type Plan={expected_revision:number;digest:string;manifest_sha256:string;manifest:DraftManifest};
const hexdigest=(s:unknown):s is string=>typeof s==="string"&&/^[0-9a-f]{64}$/.test(s);
function parsePreview(v:unknown,revision:number):Plan{
 if(!obj(v)||v.action!=="save_disabled_ordinary_component_draft"||v.expected_revision!==revision||v.pure_read!==true||v.is_enabled!==false||
  v.activation_supported!==false||v.automatic_relation_write!==false||v.changes_category!==false||v.disk_mutation!==false||
  v.source_type!=="personal"||!hexdigest(v.digest)||!hexdigest(v.manifest_sha256))throw Error("核心未确认禁用草案预览。");
 return {expected_revision:revision,digest:v.digest,manifest_sha256:v.manifest_sha256,manifest:draftManifest(v.manifest)};
}

export function ComponentRuleAdvice({revision,ready,onSaved}:{revision:number;ready:boolean;onSaved:()=>void}){
 const [result,setResult]=useState<Readback|null>(null);
 const [open,setOpen]=useState(false);
 const [reload,setReload]=useState(0);
 useEffect(()=>{
  if(!ready||revision<1)return;
  let active=true;
  void rpc("scope.simple_component_rule_advice",{expected_revision:revision}).then(raw=>{
   if(active)setResult({revision,advice:parse(raw,revision),error:false});
  }).catch(()=>{if(active)setResult({revision,advice:null,error:true})});
  return()=>{active=false};
 },[revision,ready,reload]);
 const current=ready&&result?.revision===revision?result:null;
 const advice=current?.advice;
 const [plan,setPlan]=useState<Plan|null>(null),[busy,setBusy]=useState(false),[notice,setNotice]=useState(""),[error,setError]=useState("");
 const locked=useRef(false),seq=useRef(0);
 useEffect(()=>{seq.current++;setPlan(null);setError("")},[revision,ready]);
 async function prepare(){
  if(locked.current||!advice||!ready)return;locked.current=true;setBusy(true);setNotice("");setError("");setPlan(null);const token=++seq.current;
  try{const v=await rpc("scope.simple_component_draft_preview",{expected_revision:revision});const p=parsePreview(v,revision);if(seq.current===token)setPlan(p)}
  catch(e){if(seq.current===token)setError(e instanceof Error?e.message:String(e))}
  finally{locked.current=false;setBusy(false)}
 }
 async function save(){
  if(locked.current||!plan||plan.expected_revision!==revision||!ready)return;locked.current=true;setBusy(true);setError("");const token=seq.current;
  try{const v=await rpc("scope.simple_component_draft_save",{expected_revision:revision,digest:plan.digest,confirm:true});
   if(!obj(v)||v.saved!==true||v.catalog_revision!==revision+1||v.variant!==ORDINARY_DRAFT_FORMAT||v.is_enabled!==false||
      v.activation_supported!==false||v.automatic_relation_write!==false||v.changes_category!==false||v.disk_mutation!==false||
      v.manifest_sha256!==plan.manifest_sha256)throw Error("核心未确认已保存禁用草案。");
   if(seq.current===token){setPlan(null);setNotice("已保存普通配套禁用草案，可到识别规则查看；未改变任何分类或归属。")}onSaved();
  }catch(e){if(seq.current===token){setError(e instanceof Error?e.message:String(e));setPlan(null)}}
  finally{locked.current=false;setBusy(false)}
 }

 if(!ready||revision<1)return null;
 return <section aria-label="配套纠错建议" className="component-rule-advice">
  <button type="button" aria-expanded={open} disabled={busy} onClick={()=>{setOpen(x=>!x);if(open){seq.current++;setPlan(null);setError("")}if(!open&&current?.error)setReload(n=>n+1)}}>{advice?"发现配套纠错建议（2 次已确认）":"查看配套纠错建议"}</button>
  {!!advice&&!open&&<p role="status">最近两次不同对象的配套纠错结构一致，可查看局部规则建议（未应用）。</p>}
  {open&&(advice?<div className="card">
   <h3>局部规则建议（仅供查看）</h3>
   <p>你已确认两组不同物理对象的同类配套关系。建议仅限这个保存的完整盘点范围，不是已建立的识别规则。</p>
   <p className="original-path">范围：{advice.scope.root_path}</p>
   <p>主项目结构：{advice.pattern.parent.kind==="node"?"Node":"Rust"} · {advice.pattern.parent.manifest} · {advice.pattern.parent.entry}</p>
   <p>配套相对位置：{advice.pattern.relative_component_path}（Obsidian 目录，{advice.pattern.child.marker}/{advice.pattern.child.config}，已有笔记结构证据）</p>
   <ul className="component-advice-examples">{advice.examples.map(e=><li key={e.relation_revision}>
    <span className="original-path component-advice-path">{e.parent_path}</span>
    <span className="component-advice-arrow" aria-label="归属">→</span>
    <span className="original-path component-advice-path">{e.child_path}</span>
   </li>)}</ul>
   <p>笔记结构沿用上次完整盘点的证据，本次未逐一重查笔记。不会读取笔记正文、推断其他对象归属或自动更改类别。是否采用须另行审阅。</p>
   <section aria-label="普通配套禁用草案预览">
    <p>可将这两次人工确认的范围与条件保存为禁用草案。这里只保存历史依据，不启用或应用规则。</p>
    <button type="button" disabled={busy||!ready} onClick={()=>void prepare()}>预览保存禁用草案</button>
    {error&&<p role="alert">{error}</p>}{notice&&<p role="status">{notice}</p>}
    {plan?.expected_revision===revision&&<section className="card" aria-label="禁用草案预览详情"><h4>确认前预览（尚未保存）</h4>
     <DraftFacts manifest={plan.manifest}/>
     <div className="actions"><button type="button" className="primary" disabled={busy||!ready} onClick={()=>void save()}>确认保存普通禁用草案</button><button type="button" disabled={busy} onClick={()=>setPlan(null)}>取消草案预览</button></div>
    </section>}
   </section>

  </div>:current?.error?<p role="status">暂时无法核对建议，请盘点结束或刷新项目库后重试。</p>:current?<p role="status">暂无符合条件的局部建议。此阶段仅支持已核 Node/Rust 主项目内独立识别的 Obsidian 配套目录；其他纠错仍可手动处理。</p>:<p role="status">正在核对近期配套纠错…</p>)}
 </section>;
}
