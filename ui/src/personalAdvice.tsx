import {useEffect,useRef,useState} from "react";
import {rpc,Json,JsonObject} from "./rpc";
import {ComponentChoice} from "./componentRelations";
const obj=(x:Json|undefined):JsonObject=>x&&typeof x==="object"&&!Array.isArray(x)?x:{};
const arr=(x:Json|undefined):JsonObject[]=>Array.isArray(x)?x.map(obj):[];
const str=(x:Json|undefined)=>typeof x==="string"?x:"";
const label:Record<string,string>={pending_review:"需要你判断的个人配套建议",confirmed:"原人工确认样本",existing_lock:"人工决定保护",conflict:"已有证据冲突，不推定归属",withheld:"物理证据变化或不足",different_structure:"不同结构，不适用"};
const reason:Record<string,string>={competing_personal_rule_parents:"多个个人规则指向不同父项或物理证据相冲突，不自动选择。",personal_structure_match_ownership_unverified:"相同项目入口结构与配套工具相对位置；实际归属仍未知",actual_v76_sample_rechecked:"实际原样本的台账与物理身份仍可核对",manual_override_has_priority:"已有人工决定，保持优先",same_physical_object_multiple_observed_paths:"同一物理文件存在多个实际路径",shared_or_unverified_link_count:"文件有共享链接或数量未核实",parent_entry_structure_or_known_delivery_different:"项目入口结构或已知交付不同",current_or_prior_physical_identity_changed:"本轮或原预览物理对象变化",existing_recognition_or_relationship_evidence:"已有独立识别或关系线索，不能猜作配套",existing_registration_or_nested_deployment_boundary:"已有独立登记或嵌套边界",current_child_candidate_competing_evidence:"有竞争识别证据",current_parent_observation_disagrees:"父项目当前证据冲突",same_path_physical_identity_changed_or_unreadable:"当前物理身份变化或不可读",parent_entry_observation_changed_or_unavailable:"父项目入口证据变化",parent_not_in_current_candidate_projection:"未取得当前父项目候选证据"};
const messages:Record<string,string>={one_or_more_rules_unavailable:"本范围至少有一条规则的源样本或覆盖不足，暂不显示任何可能互相冲突的归属建议。",personal_set_evidence_over_budget_or_invalid:"个人建议集合过大或无效，暂不显示。",newer_root_scan_attempt:"此范围已有更新的扫描尝试（包括取消或覆盖不完整）。旧建议仅供历史记录，请在需要时重新扫描。",no_active_personal_advice:"没有启用个人待审建议。可在识别规则中启用已确认草案。",different_selected_root:"此扫描根不是已启用建议的物理范围，不会借用规则或读取其他目标。",catalog_or_activation_changed_since_scan:"该次扫描之后台账或启用状态已有变化，请重新普通扫描；历史建议不能继续用。",current_scope_or_source_evidence_unavailable:"本轮覆盖、原人工样本或实际物理证据不完整，不生成个人建议。",current_physical_evidence_unavailable:"当前文件物理身份或原人工确认无法重新核实，请重扫。",no_current_personal_advice_receipt:"本轮没有有效个人建议回执，请在启用后明确选择原范围进行普通扫描。",scan_in_progress:"扫描尚未完成，暂不能显示个人建议。",active_approval_unavailable:"已启用建议的审批证据不完整，不能继续。"};
export function PersonalAdvice({root,session,revision,disabled,onChanged}:{root:string;session:string;revision:number;disabled:boolean;onChanged:()=>void}){
 const [open,setOpen]=useState(false),[data,setData]=useState<JsonObject>({}),[selected,setSelected]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[error,setError]=useState("");
 const seq=useRef(0);
 async function query(){return obj(await rpc("discovery.personal_advice",{root_id:root,session_id:session,expected_revision:revision,include_local_labels:true}))}
 useEffect(()=>{setOpen(false);setData({});setSelected({});setError("")},[root,session]);
 useEffect(()=>{
  if(disabled){setData({});setSelected({});setError("");return;}
  if(!open||!root||!session||revision<=0)return;
  const q=++seq.current;setData({});setSelected({});setError("");
  void query().then(r=>{if(seq.current===q)setData(r)}).catch(e=>{if(seq.current===q)setError(String(e))});
  return()=>{if(seq.current===q)seq.current++};
 },[open,root,session,revision,disabled]);
 const current=!disabled&&data.state==="complete"&&data.revision===revision&&data.session_id===session&&data.root_id===root;
 async function select(row:JsonObject){
  if(!current||busy||row.can_review_manually!==true)return;setBusy(true);setSelected({});setError("");const q=seq.current;
  try{const fresh=await query();if(seq.current!==q)return;setData(fresh);const match=arr(fresh.items).find(x=>x.location_ref===row.location_ref&&x.child_path===row.child_path&&x.can_review_manually===true);
   if(fresh.state!=="complete"||!match)throw Error("建议或物理证据已变化，请重新扫描核对。");
   setSelected(match);
  }catch(e){if(seq.current===q)setError(String(e))}finally{setBusy(false)}
 }
 return <section className="review-questions" aria-label="本轮个人归属建议"><h3>个人规则的本轮待审建议</h3><p>从已人工确认的结构形成提示；匹配不等于归属，仍由你选定真实上级并确认。人工决定和已有证据优先受保护。</p>
 <button disabled={disabled||revision<=0} onClick={()=>setOpen(v=>!v)}>{open?"收起本轮个人建议":"查看本轮个人建议"}</button>
 {open&&<>{error&&<p role="alert">{error}</p>}
 {current?<><p>来源：仅本地启用的个人建议 · 原确认样本 {String(data.source_samples)} 例 · 待审 {String(data.pending_count)} 项。样本计数是规则来源记录数，不是不同实物总数。当前范围启用 {String(data.eligible_rules??1)} 条（共 {arr(data.rule_summary).length} 条启用个人规则）。不是自动登记或完整 T3 优先级引擎。</p>
 <ul>{arr(data.rule_summary).map(r=><li key={str(r.rule_id)}>规则 {str(r.rule_id).slice(0,10)}：{r.in_selected_scope===true?"当前范围":"其他范围，不读取"} · {r.state==="complete"?"本轮证据完整":r.state==="out_of_scope"?"不适用":"未核实"}</li>)}</ul><ul>{Object.entries(label).map(([key,name])=><li key={key}>{name}：{String(obj(data.counts)[key]??0)}</li>)}</ul>
 {arr(data.items).map(row=><article key={str(row.location_ref)} className="question-card"><h4>{label[str(row.state)]||"未核实"}</h4><p className="pl-path">{str(row.parent_path)} → {str(row.child_path)}</p><p>{reason[str(row.reason)]||"请核实当前证据。"}</p><p>建议来源 {arr(row.sources).length} 条；上方结构判断不改变独立分类。</p><ul>{arr(row.sources).map((s,i)=><li key={str(s.rule_id)+":"+i}>规则 {str(s.rule_id).slice(0,10)} · {label[str(s.state)]||"待复核"} · <span className="pl-path">{str(s.parent_path)}</span></li>)}</ul>
 {row.can_review_manually===true&&<button disabled={busy||disabled} onClick={()=>void select(row)}>核对这个配套归属建议</button>}
 {selected.location_ref===row.location_ref&&<ComponentChoice key={str(row.location_ref)} sid={session} relative={str(row.child_path)} onChanged={()=>{setSelected({});onChanged()}}/>}</article>)}</>:
 data.state?<><p role="status">{messages[str(data.reason)]||"当前无可用个人建议，请核对范围或重新扫描。"}</p>{arr(data.rule_summary).length>0&&<ul>{arr(data.rule_summary).map(r=><li key={str(r.rule_id)}>规则 {str(r.rule_id).slice(0,10)}：{r.in_selected_scope===true?"当前范围":"其他范围"} · {r.state==="complete"?"本轮核对通过":r.state==="out_of_scope"?"不适用":"证据不足"}</li>)}</ul>}</>:<p>正在复核本轮源收据、当前台账和精确文件身份。</p>}
 </>}
 </section>
}
