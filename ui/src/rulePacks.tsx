import React,{useEffect,useRef,useState} from "react";
import {PersonalDraftList} from "./personalDrafts";
import {Json,rpc,RpcError} from "./rpc";
const record=(v:Json):Record<string,Json>=>v!==null&&typeof v==="object"&&!Array.isArray(v)?v:{};
const message=(e:unknown)=>e instanceof RpcError?e.kind+"： "+e.message:e instanceof Error?e.message:"无法处理规则包";
const CAP=512*1024;
type Plan={metadata:Record<string,Json>;manifest_sha256:string;expected_revision:number;digest:string;source:string};
export default function RulePacks({ready,visible,onChanged}:{ready:boolean;visible:boolean;onChanged:()=>void}){
 const [raw,setRaw]=useState(""),[rows,setRows]=useState<Json[]>([]),[plan,setPlan]=useState<Plan|null>(null);
 const [busy,setBusy]=useState(false),[notice,setNotice]=useState(""),[error,setError]=useState("");
 const [activation,setActivation]=useState<{id:string;enabled:boolean;digest:string;expected_revision:number;after:Record<string,Json>}|null>(null);
 const locked=useRef(false),readSeq=useRef(0);
 const refresh=async()=>{try{const r=record(await rpc("rules.list",{}));setRows(Array.isArray(r.items)?r.items:[]);}catch(e){setError(message(e))}};
 useEffect(()=>{if(ready&&visible)void refresh()},[visible,ready]);
 function change(s:string){readSeq.current++;setRaw(s);setPlan(null);setNotice("");setError("");}
 async function choose(file?:File){
  if(!file)return;const seq=++readSeq.current;setPlan(null);setNotice("");setError("");setRaw("");
  try{if(file.size>CAP)throw new Error("规则包超过512KiB");const content=new TextDecoder("utf-8",{fatal:true,ignoreBOM:true}).decode(await file.arrayBuffer());if(seq===readSeq.current)setRaw(content)}
  catch(e){if(seq===readSeq.current)setError(message(e))}
 }
 async function act(importing:boolean){
  if(!ready||locked.current||importing&&(!plan||plan.source!==raw))return;
  locked.current=true;setBusy(true);setError("");setNotice("");
  try{
    if(importing&&plan){
      if(!window.confirm("仅将此规则包保存为禁用。不启动扫描，不改变台账分类。确认导入？"))return;
      const r=record(await rpc("rules.import_pack",{yaml_content:raw,expected_revision:plan.expected_revision,digest:plan.digest,confirm:true}));
      if(r.is_enabled!==false||r.applied!==false||r.manifest_sha256!==plan.manifest_sha256)throw new Error("核心未确认安全导入；请重新查看列表。");
      setPlan(null);setRaw("");onChanged();setNotice("已导入为禁用规则包。尚未启用，没有启动扫描。");await refresh();
    }else{
      setPlan(null);
      if(!raw||new TextEncoder().encode(raw).byteLength>CAP)throw new Error("规则包不能为空或超过512KiB");
      const r=record(await rpc("rules.import_preview",{yaml_content:raw}));
      if(r.is_enabled!==false||r.applied!==false||r.scanned!==false||typeof r.manifest_sha256!=="string"||typeof r.digest!=="string"||typeof r.expected_revision!=="number")throw new Error("核心未确认安全预检，无法导入。");
      setPlan({metadata:record(r.metadata),manifest_sha256:r.manifest_sha256,expected_revision:r.expected_revision,digest:r.digest,source:raw});
      setNotice("预检通过；尚未写入任何规则包。");
    }
  }catch(e){setPlan(null);setError(message(e));}finally{locked.current=false;setBusy(false)}
 }
 async function toggle(id:string,enabled:boolean){
  if(locked.current)return;locked.current=true;setBusy(true);setPlan(null);setActivation(null);setError("");setNotice("");
  try{const r=record(await rpc("rules.activation_preview",{id,enabled}));
   if(r.id!==id||r.enabled!==enabled||r.scanned!==false||typeof r.expected_revision!=="number"||typeof r.digest!=="string")throw Error("规则启停预览不一致");
   setActivation({id,enabled,digest:r.digest,expected_revision:r.expected_revision,after:record(r.after)});
  }catch(e){setError(message(e))}finally{locked.current=false;setBusy(false)}
 }
 async function confirmActivation(){
  if(!activation||locked.current)return;locked.current=true;setBusy(true);setError("");setNotice("");
  try{const {id,enabled,digest,expected_revision}=activation;
   const r=record(await rpc("rules.set_enabled",{id,enabled,digest,expected_revision,confirm:true}));
   if(r.is_enabled!==enabled||r.scanned!==false||r.id!==id)throw Error("核心未确认规则状态");
   setActivation(null);onChanged();setNotice(enabled?"已启用；只在下一次普通扫描应用，不自动启动扫描。":"已禁用；请重新扫描以生成新建议。");await refresh();
  }catch(e){setActivation(null);setError(message(e))}finally{locked.current=false;setBusy(false)}
 }
 return <section className="card" aria-label="规则包管理"><h2>识别规则包</h2>
  <p>内置识别规则可离线使用。外部规则包只允许声明式 YAML / JSON 条件；不会执行代码。</p>
  <p><strong>导入默认禁用。</strong> 明确启用后仅作用于下一次普通扫描的独立候选待审建议，不改既有台账或自动执行；分段扫描暂不支持启用外部规则；共享资源抽取、自动父级关系和完整个人规则裁决暂不支持；本地个人待审提示另行显示并确认。导入包的声明优先级始终按外部规则包处理。</p>
  <h3>导入规则包</h3>
  <label>选择本地 YAML 或 JSON 文件 <input type="file" accept=".yaml,.yml,.json" disabled={!ready||busy} onChange={e=>void choose(e.currentTarget.files?.[0])}/></label>
  <p><label htmlFor="rule-content">规则包内容（也可直接粘贴）</label></p>
  <textarea id="rule-content" rows={8} style={{width:"100%",boxSizing:"border-box",fontFamily:"monospace"}} value={raw} disabled={!ready||busy} onChange={e=>change(e.target.value)}/>
  <div className="actions"><button disabled={!ready||busy||!raw} onClick={()=>void act(false)}>安全预检</button><button className="primary" disabled={!ready||busy||!plan||plan.source!==raw} onClick={()=>void act(true)}>确认导入为禁用</button><button disabled={busy||!plan} onClick={()=>{setPlan(null);setNotice("已取消预览，没有保存。");}}>取消预览</button></div>
  {error&&<p role="alert">{error}</p>}{notice&&<p role="status">{notice}</p>}
  {plan&&<section aria-label="规则导入预览"><h3>待确认的规则包</h3><dl>{[["名称",plan.metadata.name],["包标识",plan.metadata.pack_id],["版本",plan.metadata.version],["作者",plan.metadata.author],["规则数量",plan.metadata.rule_count],["实际优先级","外部规则包"],["状态","禁用"],["内容 SHA-256",plan.manifest_sha256]].map(([k,v])=><div key={String(k)}><dt>{String(k)}</dt><dd style={{overflowWrap:"anywhere"}}>{String(v??"")}</dd></div>)}</dl></section>}
  <h3>已保存的规则包</h3><button disabled={!ready||busy} onClick={()=>void refresh()}>刷新规则列表</button>
  {rows.filter(row=>record(row).source_type!=="personal").length===0?<p>暂无外部规则包。</p>:<ul>{rows.filter(row=>record(row).source_type!=="personal").map(row=>{const r=record(row);return <li key={String(r.id)}><strong>{String(r.name)}</strong> · {String(r.pack_id)} · {String(r.version)} · {r.is_enabled===false?"禁用":"已启用"} · {String(r.source_type)} <button disabled={busy||r.source_type!=="imported"} onClick={()=>void toggle(String(r.id),r.is_enabled===false)}>{r.is_enabled===false?"预览启用":"预览禁用"}</button></li>})}</ul>}
  {activation&&<section aria-label="规则启停预览"><h3>{activation.enabled?"预览启用":"预览禁用"}</h3><p>保存后仅改变规则集合。不会自动扫描或登记；历史扫描证据保留。</p><p>下一次普通扫描规则包：{Array.isArray(activation.after.packs)?activation.after.packs.map(p=>String(record(p).pack_id)+" "+String(record(p).version)).join("、")||"仅内置":"未知"}</p><button className="primary" disabled={busy} onClick={()=>void confirmActivation()}>{activation.enabled?"确认启用":"确认禁用"}</button><button disabled={busy} onClick={()=>setActivation(null)}>取消启停</button></section>}
  <PersonalDraftList ready={ready} visible={visible} onChanged={onChanged}/>
 </section>
}
