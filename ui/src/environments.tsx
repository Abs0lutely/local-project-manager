import React,{useState,useEffect} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const text=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
export function Environments({root,session,reload,disabled,onChanged}:{root:string;session:string;reload:number;disabled:boolean;onChanged:()=>void}){
 const [data,set]=useState<JsonObject|null>(null),[ledger,setLedger]=useState<JsonObject|null>(null),[page,setPage]=useState(1),[error,setError]=useState(""),[busy,setBusy]=useState(false),[refresh,setRefresh]=useState(0);
 const [undo,setUndo]=useState<JsonObject|null>(null),[message,setMessage]=useState("");
 useEffect(()=>{let active=true;set(null);setLedger(null);setError("");void Promise.all([rpc("discovery.environments",{root_id:root,session_id:session,page,page_size:10,include_local_labels:true}),rpc("environment.status",{root_id:root,session_id:session,include_local_labels:true})]).then(([v,l])=>{if(active){set(obj(v));setLedger(obj(l))}}).catch(()=>{if(active)setError("本轮环境记录无法读取。")});return()=>{active=false}},[root,session,page,refresh,reload]);
 const items=arr(data?.items),states=arr(ledger?.items);
 async function register(x:JsonObject){if(busy||disabled||ledger?.can_register!==true)return;
  setBusy(true);setMessage("");setError("");
  const base={root_id:root,session_id:session,location_ref:text(x.location_ref),expected_revision:Number(ledger.revision)};
  try{const plan=obj(await rpc("environment.preview",base));
   if(!window.confirm("将「"+(text(x.display_name)||"此环境")+"」登记到运行环境台账？只增加一个环境记录，不添加软件主项、不运行或移动任何文件。"))return;
   const applied=obj(await rpc("environment.apply",{...base,digest:text(plan.digest),confirm:true}));
   setUndo(applied);setMessage("已登记 1 个环境，未新增软件主项。");setRefresh(n=>n+1);onChanged();
  }catch(e){setError("未登记："+String(e)+"。可重新扫描或刷新。");setRefresh(n=>n+1)}finally{setBusy(false)}
 }
 async function undoLast(){if(busy||disabled||!undo)return;
  if(!window.confirm("撤销刚才新增的环境台账记录？环境文件不会被删除。"))return;
  setBusy(true);setError("");
  try{await rpc("environment.undo",{batch_id:text(undo.batch_id),expected_revision:Number(undo.global_revision),confirm:true});setUndo(null);setMessage("已撤销环境登记，未修改任何文件。");setRefresh(n=>n+1);onChanged()}catch(e){setError(undoError(e))}finally{setBusy(false)}
 }
 return <section aria-label="运行环境（不计入软件主项）"><h3>运行环境（不计入软件主项）</h3>
 {error&&<p role="alert">{error}</p>}{message&&<p role="status">{message}</p>}
 {undo&&<button disabled={busy||disabled||Number(ledger?.revision)!==Number(undo.global_revision)} onClick={undoLast}>撤销刚登记的环境</button>}
 {!data||!ledger?<p>正在读取环境证据及台账...</p>:<>
 <p>本范围已登记 {Number(ledger.registered_total_for_root||0)} 个环境。只登记台账；不会运行、删除或移动文件。</p>
 {data.state==="not_recorded"?<p>本轮没有完整环境证据，未核实不等于不存在。</p>:<>
 <p>本轮已核实 {Number(data.total_matches||0)} 个环境。这里只显示观察到的标志和内部文件，不代表环境一定可运行、独占使用或可以删除。</p>
 {Number(data.withheld||0)>0&&<p>还有 {Number(data.withheld)} 个环境未充分核实；未列出并不表示不存在。</p>}
 <ul>{items.map(x=>{const state=states.find(y=>y.location_ref===x.location_ref)?.status;return <li key={text(x.location_ref)}><details><summary>{text(x.display_name)||"匿名环境"} · {x.environment_kind==="conda"?"Conda":"Python venv"} · {Number(x.nested_files_observed||0)} 个内部文件</summary><p>标志：{text(x.marker_label)||"标志已核实"}。内部文件不是已确认的独立启动入口。</p><ul>{arr(x.nested_files).map(t=><li key={text(t.location_ref)}>{text(t.display_name)||"匿名文件"}（本轮观察）</li>)}</ul>{Number(x.nested_files_withheld||0)>0&&<p>有 {Number(x.nested_files_withheld)} 个文件未核实/显示。</p>}</details>
 <p>{state==="registered"?"已登记":state==="conflict"?"身份或记录冲突，保留原记录":state==="unregistered"?"待登记":"当前范围未知"}</p>
 {state==="unregistered"&&<button disabled={busy||disabled||ledger.can_register!==true} onClick={()=>void register(x)}>登记环境</button>}</li>})}</ul>
 <button disabled={page<=1} onClick={()=>setPage(page-1)}>上一页环境</button> <button disabled={page*10>=Number(data.total_matches||0)} onClick={()=>setPage(page+1)}>下一页环境</button>
 </>}
 {arr(ledger.historical).length>0&&<><h4>已登记但本轮未重新核实</h4><ul>{arr(ledger.historical).map(e=><li key={text(e.environment_id)}>{text(e.display_name)||"匿名环境"} · {text(e.environment_kind)} · 当前未知，原记录保留</li>)}</ul></>}
 </>}</section>
}
