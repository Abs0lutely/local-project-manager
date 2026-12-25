import {useEffect,useRef,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
import {LearningSuggestions} from "./learningSuggestions";
import {ComponentChoice} from "./componentRelations";
import "./reviewQuestions.css";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const arr=(v:Json|undefined):JsonObject[]=>Array.isArray(v)?v.map(obj):[];
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
const n=(v:Json|undefined)=>typeof v==="number"?v:0;
const kinds:Record<string,string>={app:"软件",project:"源码项目",package:"整合包",cli_tool:"命令行工具",script:"脚本",learning_collection:"学习资料",archive:"归档",component:"配套组件",environment:"运行环境",resource:"资源",resource_pack:"资源包",portable:"便携软件",unknown:"未判断"};
const manualBoundaryBasis:Record<string,string>={exact_distinct_root_product_entry_layout:"目录名、实际文件名和本地特色产品声明严格相合（不同物理对象的布局线索）",independent_dll_structure:"另观察到物理独立的有效DLL结构",independent_dll_and_exact_sidecar_layout:"另观察到有效DLL及精准同名配套标记",independent_dll_and_release_layout:"另观察到有效DLL和发行标记",independent_exact_sidecar_and_release_layout:"另观察到精准同名配套标记与独立发行标记",independent_exact_sidecar_with_local_claim:"另观察到精准同名配套标记",independent_release_marker_and_exact_product_entry_layout:"文件名与本地产品声明严格一致，且有独立发行标记"};
const deliveryNames:Record<string,string>={installed:"已安装",portable:"便携版",repack:"预配置整合包",self_deployed:"自部署",dev_repo:"源码仓库",single_file:"单文件",unknown:"交付形态未核实"};
const entryRole:Record<string,string>={primary:"主入口线索",secondary:"辅助入口线索",maintenance:"维护入口线索",uninstall:"卸载入口线索",unknown:"角色未核实"};
const independentKinds=["app","project","package","cli_tool","learning_collection","resource_pack","portable"];
const why:Record<string,string>={old_path_new_physical_object:"原位置换了物理对象，之前的人工决定仍属于旧对象。",mutually_exclusive_rule_evidence:"同级规则给出互斥建议，不能靠规则加载顺序选一个。",catalog_suggestion_conflict:"本轮识别与旧候选记录冲突，需要核对变化。",recorded_membership_or_identity_link:"本轮有实际记录的成员/主体线索或同一物理身份的其他候选，要避免误并或误拆。",multiple_entry_hints:"同一候选有多个主或辅助入口线索，应区分独立使用和配套功能。",manual_software_boundary_requires_selection:"本目录中有结构自洽的普通可执行文件，但尚未确认是否独立软件、实际入口或所属项目。请选择实际使用的文件，而不是默认合并整个目录。",software_boundary_needs_user_confirmation:"发现本目录有本地 PE 声明和配套结构线索。它是否是你独立使用的软件？尚未确认主程序、归属或版本，可先核对入口线索。",unknown_classification:"当前类别无法确定。",unknown_delivery:"当前交付形态无法确定。",low_rule_confidence_not_probability:"规则建议分数较低；它不是经过验证的概率。",open_pending_review:"已进入待审，仍需要明确判断。"};
const reasons:Record<string,string>={scan_in_progress:"扫描仍在进行，待本轮完成。",scope_not_local_or_disabled:"此范围不是本机可操作范围，或已禁用。",not_latest_complete_scope:"当前查看的不是最新完整基线。请查看最新结果；若最新结果部分覆盖，请补扫。",incomplete_or_unknown_scope:"本轮范围没有完整证据。先补扫，不能据此作确定分类。",choose_smaller_scope_for_complete_ranking:"本轮超过5000候选或48MiB候选收据预算；请缩小范围，保证排序不遗漏。",candidate_receipt_over_budget:"单条候选收据超出读取预算，请缩小范围或重新扫描。",relation_aggregation_over_budget:"本次精确关系聚合超出预算，未返回不完整的全局排序。请缩小扫描范围。",manual_boundary_public_projection_over_budget:"当前问题的公开展示超出预算，未默默丢弃文件选择。请缩小扫描范围。",missing_scope_physical_identity:"范围缺少可核对的卷身份。",manual_lock_evidence_unavailable:"已有人工决定不能完整核对，暂不重新提问。",formal_relation_evidence_unavailable:"已有人工归属记录不能完整核对，暂不重新提问。"};
const relationNames:Record<string,string>={candidate_owner_hint:"规则主从提示",same_observed_physical_identity:"本轮同一物理身份",bundled_component:"随附组件线索",parent_child:"父子线索",distribution_member:"发行清单线索",course_chapter:"课程章节线索",uses_resource:"资源引用",uses_environment:"环境引用",worktree_of:"工作树",archive_of:"归档",workspace_member:"工作区成员",deployment_of:"部署版本"};
export function ReviewQuestions({root,session,revision,disabled,onChanged}:{root:string;session:string;revision:number;disabled:boolean;onChanged:()=>void}){
 const [open,setOpen]=useState(false),[page,setPage]=useState(1),[data,setData]=useState<JsonObject>({}),[skip,setSkip]=useState<Set<string>>(new Set()),[chosen,setChosen]=useState<JsonObject>({}),[kind,setKind]=useState(""),[targetChoice,setTargetChoice]=useState(""),[mode,setMode]=useState<"independent"|"category"|"component"|"reject"|null>(null),[preview,setPreview]=useState<JsonObject>({}),[last,setLast]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[error,setError]=useState(""),[message,setMessage]=useState("");
 const seq=useRef(0),answerRef=useRef<HTMLElement|null>(null);
 useEffect(()=>{if(chosen.question_id)answerRef.current?.scrollIntoView({block:"nearest",behavior:"smooth"});},[chosen.question_id]);
 function resetChoice(){setChosen({});setKind("");setTargetChoice("");setMode(null);setPreview({});setError("");}
 useEffect(()=>{setSkip(new Set());setPage(1);setLast({});resetChoice();setData({});},[root,session]);
 useEffect(()=>{
  if(!open||revision<=0||!root||!session)return;
  const request=++seq.current;setData({});resetChoice();
  void rpc("discovery.review_questions",{root_id:root,session_id:session,expected_revision:revision,page,page_size:10,include_local_labels:true}).then(v=>{if(seq.current===request)setData(obj(v));}).catch(e=>{if(seq.current===request)setError(String(e));});
  return()=>{if(seq.current===request)seq.current++};
 },[open,root,session,revision,page]);
 const current=revision>0&&data.revision===revision&&data.state==="complete";
 async function validate(q:JsonObject){return obj(await rpc("discovery.question_validate",{root_id:root,session_id:session,expected_revision:revision,question_id:str(q.question_id),receipt_digest:str(q.receipt_digest),include_local_labels:true}));}
 async function select(q:JsonObject){if(busy||!current)return;setBusy(true);resetChoice();setMessage("");
  try{const r=await validate(q);setChosen(obj(r.question));}catch(e){setError(String(e))}finally{setBusy(false)}
 }
 function selectMode(m:"independent"|"category"|"component"|"reject"){setMode(m);setKind("");setPreview({});setError("");}
 function skipOne(q:JsonObject){setSkip(old=>new Set([...old,str(q.question_id)]));if(chosen.question_id===q.question_id)resetChoice();setMessage("暂时跳过了这道问题，没有保存拒绝、分类、归属或规则。");}
 function selectedTarget(q:JsonObject){return arr(obj(obj(q.candidate).manual_boundary_v124).targets).find(t=>str(t.manual_target_id)===targetChoice);}
 async function prepare(){if(!current||!str(chosen.question_id)||!kind||!mode||mode==="component"||busy)return;setBusy(true);setError("");setPreview({});
  try{const v=await validate(chosen);const target=obj(v.question);if(target.candidate_id!==chosen.candidate_id||v.revision!==revision)throw Error("问题已变化，请重新核对。");
   const manual=obj(obj(target.candidate).manual_boundary_v124).targets!==undefined;const picked=selectedTarget(target);if(manual&&!picked)throw Error("请明确选择实际使用的文件。");
   const args={scan_id:session,candidate_id:manual?str(picked?.manual_target_id):str(target.candidate_id),kind,independent:mode==="independent",expected_revision:revision};
   const r=obj(await rpc("review.pin_preview",args));setPreview({...r,args});
  }catch(e){setError(String(e))}finally{setBusy(false)}
 }
 async function apply(){if(!str(preview.digest)||!current||busy)return;setBusy(true);setError("");
  try{const v=await validate(chosen);const q=obj(v.question);const actual=obj(obj(q.candidate).manual_boundary_v124).targets!==undefined?selectedTarget(q)?.manual_target_id:q.candidate_id;if(actual!==obj(preview.args).candidate_id)throw Error("问题已变化，请重新核对。");
   const a=obj(preview.args);const r=obj(await rpc("review.pin_apply",{scan_id:str(a.scan_id),candidate_id:str(a.candidate_id),kind:str(a.kind),independent:a.independent===true,expected_revision:n(a.expected_revision),digest:str(preview.digest),confirm:true}));setLast({...r,candidate_id:chosen.candidate_id});resetChoice();setMessage("已保存对当前物理身份的人工决定。未登记新资产、未运行、未自动生成规则。");onChanged();
  }catch(e){setError(String(e));setPreview({})}finally{setBusy(false)}
 }
 async function prepareReject(){if(!current||busy)return;setBusy(true);setPreview({});setError("");
  try{const v=await validate(chosen);if(obj(v.question).candidate_id!==chosen.candidate_id)throw Error("问题已变化，请重新核对。");
   const selection={session_id:session,root_id:root,expected_revision:revision,filter:{include_local_labels:true},include_ids:[str(chosen.candidate_id)],manual_across_filter:true};
   const r=obj(await rpc("review.preview",{selection,action:"reject"}));setPreview({...r,selection});}catch(e){setError(String(e))}finally{setBusy(false)}
 }
 async function reject(){if(!current||busy||!str(preview.digest))return;setBusy(true);setError("");
  try{await validate(chosen);const r=obj(await rpc("review.apply",{selection:obj(preview.selection),action:"reject",digest:str(preview.digest),confirm:true}));setLast({...r,candidate_id:chosen.candidate_id});resetChoice();setMessage("已拒绝本次目录边界建议，不删除文件、不确定软件归属。");onChanged();}catch(e){setError(String(e));setPreview({})}finally{setBusy(false)}
 }
 async function undo(){if(!str(last.batch_id)||busy||!window.confirm("仅撤销这次明确的人工决定，不改磁盘文件、不覆写较新决定？"))return;setBusy(true);setError("");
  try{await rpc("review.undo_batch",{batch_id:str(last.batch_id),expected_revision:n(last.global_revision),confirm:true});setLast({});resetChoice();setMessage("已撤销人工决定。队列会重新核对当前证据。");onChanged();}catch(e){setError(undoError(e))}finally{setBusy(false)}
 }
 const items=arr(data.items).filter(q=>!skip.has(str(q.question_id)));
 const selected=obj(chosen.candidate),counts=obj(data.counts),manual=obj(selected.manual_boundary_v124),manualActive=manual.targets!==undefined,picked=selectedTarget(chosen);
 return <section className="review-questions" aria-label="待判断优先问题">
 <h3>先回答最重要的问题</h3><p>先解决可能影响多项的规则冲突、换物和归属问题；普通低置信靠后。这不是已训练的分类概率。</p>
 <button disabled={disabled} onClick={()=>setOpen(v=>!v)}>{open?"收起优先问题":"查看优先问题"}</button>
 {open&&<><p>仅查询当前明确范围的最新完整扫描，不读取新文件。“不确定/稍后”只对当前界面有效，不会写成拒绝。人工规则仍需另行审核；本阶段仅提供可审核的纠正统计，不自动生成或启用规则。</p>
 <LearningSuggestions root={root} session={session} revision={revision} disabled={disabled} onChanged={onChanged}/>
 {error&&<p role="alert">{error}</p>}
 {data.state&&data.state!=="complete"?<p role="status">{reasons[str(data.reason)]||"当前证据不足，不能形成可确定问题。"}</p>:data.state==="complete"?<>
 <p>共 {n(data.total_questions)} 道优先问题 · 已保护的回答 {n(counts.answered_or_locked)} 条 · 本轮范围中需更多证据 {n(counts.needs_more_evidence)+n(counts.stale_manual_projection_needs_rescan)} 条 · 当前界面已暂跳 {skip.size} 道。</p>
 {data.relation_state!=="complete"&&<p>部分关系证据缺失，未显示不代表不存在，也不自动判断归属。</p>}
 {items.length===0&&<p>本页没有未跳过的问题。若还有其他页可继续查看。</p>}
 <div className="question-grid">{items.map(q=>{const c=obj(q.candidate);return <article key={str(q.question_id)} className="question-card"><small className={"question-priority q"+String(q.priority_band)}>{n(q.priority_band)===1?"P1 优先核对冲突":n(q.priority_band)===2?"P2 优先核对主从":"P3 分类判断"}</small><h4>{str(c.display_name)||"当前范围候选"}</h4><p className="pl-path">{c.relative_path==="."?"所选目录本身":str(c.relative_path)}</p>{arr(c.local_boundary_pe_clues).length>0&&<p>本地 PE 声明（非已核实主入口）：{arr(c.local_boundary_pe_clues).map(e=>str(e.label)).join("、")}</p>}
 <p>现有建议：{kinds[str(c.kind)]||"未知"} · {deliveryNames[str(c.delivery_form)]||"交付形态未核实"}。{n(c.entry_count)>0?"入口线索 "+n(c.entry_count)+" 条。":""}相关候选 {n(q.related_candidate_count)} 项（仅证据关联）。</p>
 <p>{Array.isArray(q.why_priority)?q.why_priority.map(x=>why[str(x)]||"需要核对").join(" "):""}</p>
 <div className="actions"><button disabled={busy||disabled||!current} onClick={()=>void select(q)}>查看证据并回答</button><button disabled={busy||disabled||!current} onClick={()=>skipOne(q)}>不确定 / 稍后</button></div></article>})}</div>
 <div className="actions"><button disabled={busy||page<=1} onClick={()=>setPage(p=>p-1)}>上一页问题</button><span>第 {page} 页</span><button disabled={busy||data.has_more!==true} onClick={()=>setPage(p=>p+1)}>下一页问题</button>{skip.size>0&&<button onClick={()=>setSkip(new Set())}>恢复本次跳过的问题</button>}</div>
 </>:<p>正在读取当前范围的候选证据，未启动扫描。</p>}
 {chosen.question_id&&<section ref={answerRef} className="question-answer" aria-label="回答当前问题"><h4>你希望如何管理：{str(selected.display_name)||"范围候选"}</h4><p className="pl-path">{selected.relative_path==="."?"所选目录本身":str(selected.relative_path)}</p>{arr(selected.local_boundary_pe_clues).length>0&&<ul>{arr(selected.local_boundary_pe_clues).map((e,i)=><li key={i}>{str(e.label)} · 本地声明 {str(e.product)} {str(e.version)}（入口角色未核实）</li>)}</ul>}{manualActive&&<><p>这是一个人工问题，不是已经识别的软件。只确认你选择的文件，其余程序仍未知；未选择、未登记主入口。</p>{manualBoundaryBasis[str(manual.layout_basis)]&&<p>为何提问：{manualBoundaryBasis[str(manual.layout_basis)]}。这些都不是软件归属证明。</p>}<label>先选择你实际使用的文件<select aria-label="实际使用的文件" value={targetChoice} disabled={busy||!current} onChange={e=>{setTargetChoice(e.target.value);setMode(null);setPreview({});}}><option value="">暂不确定</option>{arr(manual.targets).map(t=><option key={str(t.manual_target_id)} value={str(t.manual_target_id)}>{str(t.label)} · {str(t.product)||(t.claim_available===false?"无可用版本声明":"声明未展示")}（角色未知）</option>)}</select></label>{manual.claim_labels_withheld_for_budget===true&&<p>所有文件选择仍完整；为限制公开展示，部分声明标签未展示。所有文件均已观察到结构证据，入口角色都未核实。</p>}{n(manual.nested_exe_observed_count)>0&&<p>另观察到 {n(manual.nested_exe_observed_count)} 个嵌套程序，未判断其归属。</p>}</>}<p>已有线索不证明真实所有权；先核对你实际怎么使用它。</p>
 <ul>{arr(selected.candidate_evidence).map((e,i)=><li key={i}>{str(e.source_kind)==="pack"?["规则包",str(e.pack_id),str(e.pack_version)].join(" · "):str(e.source_kind)} · {str(e.rule_code)}{e.suggested_kind!==undefined?" · 建议 "+(kinds[str(e.suggested_kind)]||str(e.suggested_kind))+"/"+(deliveryNames[str(e.suggested_delivery)]||str(e.suggested_delivery)):""}{typeof e.confidence==="number"?" · 规则分 "+String(e.confidence):""}</li>)}</ul>
 {arr(selected.entries).length>0&&<><h5>本轮入口线索（尚非已确认的日常入口）</h5><ul>{arr(selected.entries).map((e,i)=><li key={i}>{str(e.label)||"匿名入口"} · {entryRole[str(e.role)]||"角色未核实"}</li>)}</ul>{selected.entries_truncated===true&&<p>仅展示前24条入口线索，仍有其他记录。</p>}</>}{arr(chosen.related).length>0&&<><h5>当前关联线索</h5><ul>{arr(chosen.related).map((e,i)=><li key={i}>{str(e.label)||str(e.candidate_id).slice(0,8)} · {relationNames[str(e.kind)]||str(e.kind)} · 非已确认归属</li>)}</ul>{chosen.related_truncated===true&&<p>只展示前8条；另有线索。不是完整所有权证明。</p>}</>}
 <div className="actions"><button disabled={busy||!current||manualActive&&!picked} onClick={()=>selectMode("independent")}>我独立使用它</button><button disabled={busy||!current||manualActive&&!picked} onClick={()=>selectMode("category")}>只确认类别，暂不定上级</button><button disabled={busy||!current||manualActive&&!picked||obj(chosen.choices).explicit_component_parent!==true} onClick={()=>selectMode("component")}>我确认是配套工具</button>{manualActive&&<button disabled={busy||!current} onClick={()=>selectMode("reject")}>拒绝本次目录建议</button>}<button disabled={busy} onClick={()=>skipOne(chosen)}>不确定 / 稍后</button></div>
 {mode==="component"&&<ComponentChoice key={str(chosen.question_id)} sid={session} relative={manualActive?str(picked?.label):str(selected.relative_path)} onChanged={()=>{resetChoice();onChanged();}}/>}
 {mode==="reject"&&<section><p>只拒绝本次目录建议，不删除磁盘文件，也不替其中的程序确认归属。</p><button disabled={busy||!current} onClick={()=>void prepareReject()}>预览拒绝</button>{str(preview.digest)&&<button disabled={busy||!current} onClick={()=>void reject()}>确认拒绝</button>}</section>}
 {(mode==="category"||mode==="independent")&&<><label>你确认的类别<select aria-label="问题答案类别" value={kind} disabled={busy||!current} onChange={e=>{setKind(e.target.value);setPreview({})}}><option value="">选择实际类别（不确定请选择稍后）</option>{Object.entries(kinds).filter(([k])=>k!=="unknown"&&(mode!=="independent"||independentKinds.includes(k))).map(([k,v])=><option key={k} value={k}>{v}</option>)}</select></label>
 <button disabled={busy||!kind||!current} onClick={()=>void prepare()}>预览问题答案</button>
 {str(preview.digest)&&<section aria-label="问题答案确认"><p>只保存当前物理身份的 {kinds[kind]} 决定{mode==="independent"?"，独立管理":"，不指定上级"}。不登记新资产、不改磁盘、不生成规则。</p><button className="primary" disabled={busy||!current} onClick={()=>void apply()}>确认保存问题答案</button><button disabled={busy} onClick={()=>setPreview({})}>取消答案预览</button></section>}</>}
 </section>}
 {message&&<p role="status">{message}</p>}{last.batch_id&&<button disabled={busy} onClick={()=>void undo()}>撤销刚才的问题答案</button>}</>}
 </section>
}
