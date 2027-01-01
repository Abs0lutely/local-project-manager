import {useEffect,useState} from "react";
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

export function ComponentRuleAdvice({revision,ready}:{revision:number;ready:boolean}){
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
 if(!ready||revision<1)return null;
 return <section aria-label="配套纠错建议" className="component-rule-advice">
  <button type="button" aria-expanded={open} onClick={()=>{setOpen(x=>!x);if(!open&&current?.error)setReload(n=>n+1)}}>{advice?"发现配套纠错建议（2 次已确认）":"查看配套纠错建议"}</button>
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
  </div>:current?.error?<p role="status">暂时无法核对建议，请盘点结束或刷新项目库后重试。</p>:current?<p role="status">暂无符合条件的局部建议。此阶段仅支持已核 Node/Rust 主项目内独立识别的 Obsidian 配套目录；其他纠错仍可手动处理。</p>:<p role="status">正在核对近期配套纠错…</p>)}
 </section>;
}
