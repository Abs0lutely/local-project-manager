import {useEffect,useRef,useState} from "react";
import {DraftFromSuggestion} from "./personalDrafts";
import {rpc,Json,JsonObject} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
const samples=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const messages:Record<string,string>={
 not_latest_complete_scope:"当前不是最新可核对完整范围，请先重新扫描。",
 incomplete_or_unknown_scope:"覆盖不完整或识别证据未知，暂不能提炼规则。",
 scan_in_progress:"扫描仍在进行，完成后再核对。",
 history_or_current_physical_evidence_unavailable:"历史人工确认或当前物理文件无法一致核对，不能形成建议。重新扫描或人工核对后再试。",
 history_integrity_unavailable:"历史操作的完整性无法核对，不形成建议。",
 review_history_over_budget:"本次历史收据超过读取上限，不形成不完整建议。",
 history_receipt_over_budget:"单条历史记录超过读取上限。",
 journal_receipt_over_budget:"单条审计记录超过读取上限。"
};
export function LearningSuggestions({root,session,revision,disabled,onChanged}:{root:string;session:string;revision:number;disabled:boolean;onChanged:()=>void}){
 const [open,setOpen]=useState(false),[ignored,setIgnored]=useState(false),[data,setData]=useState<JsonObject>({}),[error,setError]=useState("");
 const seq=useRef(0);
 useEffect(()=>{setOpen(false);setIgnored(false);setData({});setError("");},[root,session]);
 useEffect(()=>{
  if(!open||!root||!session||revision<=0)return;
  const request=++seq.current;setData({});setIgnored(false);setError("");
  void rpc("discovery.learning_suggestions",{root_id:root,session_id:session,expected_revision:revision,include_local_labels:true}).then(v=>{if(seq.current===request)setData(obj(v))}).catch(e=>{if(seq.current===request)setError(String(e))});
  return()=>{if(seq.current===request)seq.current++};
 },[open,root,session,revision]);
 const current=data.revision===revision, suggestion=obj(data.suggestion),pattern=obj(suggestion.pattern);
 return <section className="question-answer" aria-label="人工纠正学习建议">
 <h3>从人工纠正中提炼建议</h3>
 <p>连续两次独立、同类且尚有效的配套归属确认，可能值得整理为一条局部个人规则。相同文件名或重复确认本身不算。</p>
 <button disabled={disabled||revision<=0} onClick={()=>setOpen(v=>!v)}>{open?"收起学习建议":"查看学习建议"}</button>
 {open&&<><p>只核对当前已完整扫描范围内的历史确认和对应文件身份。本次查看不写规则、不启用规则、不登记或运行文件。查看可能核对少量已确认文件的当前身份与原有限收据。</p>
 {error?<p role="alert">{error}</p>:!current?<p role="status">正在核对最近确认记录及当前物理身份。</p>:data.state==="suggestion_available"?
 ignored?<><p>本次界面已暂时忽略建议，未保存任何设置或规则。</p><button onClick={()=>setIgnored(false)}>恢复本次学习建议</button></>:
 <article className="question-card" aria-label="可审核的学习建议"><h4>可以考虑形成一条局部规则</h4>
 <p>本次有 {String(data.verified_distinct_corrections)} 次不同父项目、不同子工具的有效人工确认（最多核对8例）。</p>
 <p>共同条件：已登记独立源码项目，项目入口结构一致，具体配套命令工具位于父项目内部相同相对位置。</p>
 <p>相对位置：<code>{str(pattern.relative_component_path)}</code> · 交付形态：{pattern.parent_delivery==="unknown"?"父项目交付未核实，不将其当作已知条件":str(pattern.parent_delivery)}。</p>
 {Array.isArray(pattern.parent_entry_structure)&&<p>已观察的项目入口结构：{pattern.parent_entry_structure.map((x:Json)=>Array.isArray(x)?x.map(str).join(" · "):"").join("；")}</p>}
 <ul>{samples(suggestion.samples).map(x=><li key={str(x.receipt_ref)}><span className="pl-path">{str(x.parent_path)} → {str(x.child_path)}</span> · 用户确认的配套工具；{x.content_sha256_rechecked===true?"本次已复核小文件摘要":"仅复核物理对象及元数据"}。</li>)}</ul>
 <p>可能适用范围：当前这一个已完整扫描范围。风险：另一个同名工具仍可能独立使用；只因路径和项目入口结构一致不能证明归属。当前没有生成可执行规则，实际应用需另行模拟、审核与确认。</p>
 <DraftFromSuggestion root={root} session={session} revision={revision} suggestion={suggestion} disabled={disabled} onChanged={onChanged}/>
 <button onClick={()=>setIgnored(true)}>暂时忽略这条建议</button>
 </article>:data.state==="insufficient"?<p role="status">当前连续同类有效纠正为 {String(data.verified_distinct_corrections)} 次，尚不足两次。撤销、解除归属和重复同一物理对象不能充当新增样本。</p>:
 <p role="status">{messages[str(data.reason)]||"当前证据不足，暂不生成学习建议。"}</p>}</>}
 </section>
}
