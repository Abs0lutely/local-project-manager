import React,{useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const amount=(v:Json|undefined)=>typeof v==="number"&&Number.isFinite(v)?v.toLocaleString()+" 字节":"未知";
export function Resources({root,session,reload,disabled,onChanged}:{root:string;session:string;reload:number;disabled:boolean;onChanged:()=>void}){
 const [data,setData]=useState<JsonObject|null>(null),[receipt,setReceipt]=useState<JsonObject|null>(null),[message,setMessage]=useState(""),[error,setError]=useState(""),[busy,setBusy]=useState(false),[refresh,setRefresh]=useState(0);
 useEffect(()=>{let active=true;setData(null);setError("");void rpc("resource.status",{root_id:root,session_id:session,include_local_labels:true}).then(v=>{if(active)setData(obj(v))}).catch(e=>{if(active)setError("无法读取本轮资源："+String(e))});return()=>{active=false}},[root,session,reload,refresh]);
 async function register(){if(busy||disabled||data?.can_register!==true)return;setBusy(true);setError("");setMessage("");
  try{const params={root_id:root,session_id:session,expected_revision:Number(data.revision)};const plan=obj(await rpc("resource.preview",params));
   if(!window.confirm("登记 "+Number(plan.new_resources)+" 个物理资源、"+Number(plan.new_relations)+" 条已核实配置引用？不增加软件主项，不读取模型内容，不执行、删除或移动文件。"))return;
   const result=obj(await rpc("resource.apply",{...params,digest:str(plan.digest),confirm:true}));setReceipt(result);setMessage("已登记 "+Number(result.new_resources)+" 个资源；未新增软件主项。");setRefresh(n=>n+1);onChanged();
  }catch(e){setError("未登记："+String(e));setRefresh(n=>n+1)}finally{setBusy(false)}
 }
 async function undo(){if(busy||disabled||!receipt||!window.confirm("撤销刚新增的共享资源台账及其引用记录？不会删除模型文件。"))return;setBusy(true);setError("");try{await rpc("resource.undo",{batch_id:str(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt(null);setMessage("已撤销资源登记，磁盘文件未改。");setRefresh(n=>n+1);onChanged()}catch(e){setError(undoError(e))}finally{setBusy(false)}}
 return <section aria-label="共享资源（模型类文件）"><h3>共享资源（模型类文件）</h3>
 {error&&<p role="alert">{error}</p>}{message&&<p role="status">{message}</p>}
 {receipt&&<button disabled={busy||disabled||Number(data?.revision)!==Number(receipt.global_revision)} onClick={()=>void undo()}>撤销资源登记</button>}
 {!data?<p>正在读取资源观察记录...</p>:<>
 <p>本轮模型类路径 {arr(data.items).reduce((n,x)=>n+Number(x.alias_count||0),0)} 条，物理资源 {arr(data.items).length} 个；同物理文件只计一次逻辑文件长度：{amount(data.distinct_logical_bytes)}。不代表实际占用或可释放空间。模型格式及可运行性未验证；不会因同名或同内容自动合并。</p>
 {data.current_receipt!=="complete"&&<p>本轮没有完整资源证据，当前未知，保留旧记录。</p>}
 {Number(data.withheld||0)>0&&<p>{Number(data.withheld)} 条证据未充分核实，不会登记不完整清单。</p>}
 <ul>{arr(data.items).map((g,i)=><li key={str(g.resource_id)||i}><details><summary>{str(g.label)||"匿名模型类资源"} · {amount(g.logical_bytes_count_once)} · {Number(g.alias_count)} 条已观察路径 · {g.user_trained===true?"个人训练成果（保护）":"未确认来源"}</summary>
 <p>物理链接数 {Number(g.observed_link_count)}；未见路径不代表不存在。可释放空间：未知。</p>
 <ul>{Array.isArray(g.aliases)&&g.aliases.map((alias,j)=><li key={j}>{str(alias)}</li>)}</ul>
 <h4>配置引用（非已验证运行）</h4><ul>{arr(g.consumers).map((c,j)=><li key={j}>{str(c.label)||"匿名项目"}{c.asset_id?" · 已登记项目":" · 先登记来源项目"}</li>)}</ul>
 </details><p>{g.status==="registered"?"已登记":g.status==="unregistered"?"待登记":g.status==="conflict"?"身份、别名或引用有冲突，保留原记录":"本轮未知"}</p></li>)}</ul>
 <button disabled={busy||disabled||data.can_register!==true} onClick={()=>void register()}>确认登记本轮资源</button>
 {arr(data.historical).length>0&&<><h4>已登记但本轮无法核实</h4><ul>{arr(data.historical).map(v=><li key={str(v.resource_id)}>{str(v.name)||"匿名资源"} · {v.origin_type==="user_trained"?"个人成果，保护记录保留":"历史记录"} · 当前未知</li>)}</ul></>}
 </>}</section>
}
