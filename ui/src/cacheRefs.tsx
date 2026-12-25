import React,{useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const txt=(v:Json|undefined)=>typeof v==="string"?v:"";
function Choice({label,values,value,setValue,busy}:{label:string;values:JsonObject[];value:string;setValue:(v:string)=>void;busy:boolean}){
 return <label>{label}<select aria-label={label} value={value} disabled={busy} onChange={e=>setValue(e.target.value)}><option value="">请确认具体已登记部署</option>{values.map((v,i)=><option key={i} value={i}>{txt(v.name)} · {txt(v.entry_path)}</option>)}</select></label>
}
export function CacheRefs({roots,revision,disabled,onChanged}:{roots:Json[];revision:number;disabled:boolean;onChanged:()=>void}){
 const [selected,setSelected]=useState<string[]>([]),[result,setResult]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[problem,setProblem]=useState(""),[active,setActive]=useState(""),[source,setSource]=useState(""),[target,setTarget]=useState(""),[plan,setPlan]=useState<JsonObject>({}),[receipt,setReceipt]=useState<JsonObject>({});
 const available=roots.map(obj).filter(r=>r.enabled===true&&txt(r.baseline)),items=arr(result.items),row=items.find(r=>r.proposal_id===active),sources=arr(row?.source_choices),targets=arr(row?.target_choices);
 useEffect(()=>{setResult({});setPlan({});setActive("");setSource("");setTarget("")},[revision]);
 const scopes=available.filter(r=>selected.includes(txt(r.id))).map(r=>({root_id:txt(r.id),session_id:txt(r.baseline)}));const blocked=disabled||busy;
 async function run(f:()=>Promise<void>){setBusy(true);setProblem("");try{await f()}catch(e){setProblem("无法核对当前证据；未知不等于无引用，未自动写入关系。 "+String(e));setPlan({})}finally{setBusy(false)}}
 async function query(){setResult({});setActive("");setPlan({});await run(async()=>setResult(obj(await rpc("discovery.cache_refs",{scopes,expected_revision:revision,include_local_labels:true}))))}
 async function preview(){await run(async()=>{const args:JsonObject={action:"mark_shared_dependency",source:obj(sources[Number(source)]?.selection),target:obj(targets[Number(target)]?.selection),expected_revision:Number(result.revision),cache_proposal:{scopes,proposal_id:active}};setPlan({...obj(await rpc("assets.relation_preview",args)),args})})}
 async function apply(){await run(async()=>{setReceipt(obj(await rpc("assets.adjust_relation",{...obj(plan.args),digest:txt(plan.digest),confirm:true})));setPlan({});setActive("");setResult({});onChanged()})}
 async function undo(){setBusy(true);try{await rpc("review.undo_batch",{batch_id:txt(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt({});onChanged()}catch(e){setProblem(undoError(e))}finally{setBusy(false)}}
 return <details aria-label="标准缓存引用线索" className="pl-editor"><summary>标准缓存引用线索（Playwright FFmpeg）</summary>
 <p>只核对已勾选且有完整扫描记录的范围。声明安装或缓存保留引用，不证明实际使用、独占所有权或可清理；不会运行程序、追踪范围外链接或自动登记。</p>
 <div aria-label="选择核对范围">{available.map(r=><label key={txt(r.id)}><input type="checkbox" aria-label={"核对 "+txt(r.path)} checked={selected.includes(txt(r.id))} disabled={blocked||(!selected.includes(txt(r.id))&&scopes.length>=8)} onChange={e=>{setSelected(prev=>e.target.checked?[...prev,txt(r.id)]:prev.filter(x=>x!==r.id));setResult({});setPlan({});setActive("")}}/> {txt(r.path)}</label>)}</div>
 <button disabled={blocked||scopes.length<1||scopes.length>8} onClick={()=>void query()}>核对勾选范围的缓存引用</button>
 {result.state&&<section aria-label="缓存核对结果"><h4>声明引用 {items.length} 条，独立物理缓存 {String(result.unique_physical_cache_objects)} 个</h4><p>不完整或未知证据 {String(result.unknown_count)} 项；没有观察到不等于没有引用。</p>
 {arr(result.scopes).map(s=><p key={txt(s.root_id)}>{txt(available.find(r=>r.id===s.root_id)?.path)||txt(s.root_id)}：{s.state==="observed"?"已观察":s.state==="some_unknown"?"部分证据未知":"范围未知或已改变"}</p>)}
 {items.map(r=>{const p=obj(r.package),i=obj(r.index),c=obj(r.cache);return <article key={txt(r.proposal_id)} className="pl-editor"><h5>安装声明引用 · Playwright {txt(p.package_version)} → FFmpeg revision {txt(c.revision)}</h5><p className="pl-path">{txt(p.absolute)} → {txt(c.absolute)}</p><p>安装默认项：{obj(p.descriptor).install_by_default===true?"是":"否"}；当前未执行、未核实实际运行消费者。</p><details><summary>查看声明及物理身份依据</summary><p className="pl-path">{txt(i.absolute)} · SHA1 路径索引 {txt(i.index_sha1)}</p><p>描述文件 SHA256 {txt(obj(p.descriptor_receipt).sha256)}；安装完成空标记；缓存物理 ID {txt(obj(c.payload_identity).file_id)}。</p></details>{r.can_confirm===true?<button disabled={blocked} onClick={()=>{setActive(txt(r.proposal_id));setSource("");setTarget("");setPlan({})}}>选择已登记两端并人工确认</button>:<p>两端尚无可核实的正式登记入口；只展示线索，不自动新增资产。</p>}</article>})}</section>}
 {row&&<section aria-label="人工确认缓存共享关系"><Choice label="声明方已登记入口" values={sources} value={source} busy={blocked} setValue={v=>{setSource(v);setPlan({})}}/><Choice label="独立缓存工具已登记入口" values={targets} value={target} busy={blocked} setValue={v=>{setTarget(v);setPlan({})}}/><button disabled={blocked||!source||!target} onClick={()=>void preview()}>预览声明支持的共享依赖</button>{plan.digest&&<><p>仅在你确认后，保存明确选择的两个独立部署之间的共享依赖。声明不等于实际运行。</p><button disabled={blocked} onClick={()=>void apply()}>确认保存此共享依赖</button><button disabled={blocked} onClick={()=>setPlan({})}>取消预览</button></>}</section>}
 {receipt.batch_id&&<p role="status">已保存此次人工确认。<button disabled={blocked} onClick={()=>void undo()}>撤销此次共享依赖</button></p>}{problem&&<p role="alert">{problem}</p>}
 </details>
}
