import React,{useState,useEffect} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
export function GitWorkspaces({root,session,reload,disabled,onChanged}:{root:string;session:string;reload:number;disabled:boolean;onChanged:()=>void}){
 const [data,setData]=useState<JsonObject|null>(null),[group,setGroup]=useState(false),[request,setRequest]=useState<JsonObject|null>(null),[receipt,setReceipt]=useState<JsonObject|null>(null),[message,setMessage]=useState(""),[error,setError]=useState(""),[busy,setBusy]=useState(false),[refresh,setRefresh]=useState(0);
 useEffect(()=>{let active=true;setData(null);setRequest(null);setError("");void rpc("git.scope",{root_id:root,session_id:session,include_local_labels:true}).then(v=>{if(active)setData(obj(v))}).catch(e=>{if(active)setError(String(e))});return()=>{active=false}},[root,session,reload,refresh]);
 async function preview(action:"register"|"refresh"){if(busy||disabled||!data)return;setBusy(true);setError("");setMessage("");setRequest(null);
  try{const params={root_id:root,session_id:session,action,merge_same_origin:action==="register"&&group,expected_revision:Number(data.revision)};const plan=obj(await rpc("git.workspace_preview",params));setRequest({...plan,...params});}catch(e){setError("Git复核未完成："+String(e)+"。可重新扫描较小范围。")}finally{setBusy(false)}}
 async function apply(){if(!request||busy||disabled)return;setBusy(true);setError("");
  try{const res=obj(await rpc("git.workspace_apply",{root_id:root,session_id:session,action:request.action==="refresh"?"refresh":"register",merge_same_origin:request.merge_same_origin===true,expected_revision:Number(request.expected_revision),digest:str(request.digest),confirm:true}));setReceipt(res);setRequest(null);setMessage("已确认 "+Number(res.deployment_count)+" 个独立部署，新建 "+Number(res.new_assets)+" 个项目主项；未执行Git、未改动文件。");setRefresh(n=>n+1);onChanged()}catch(e){setError(String(e));setRequest(null)}finally{setBusy(false)}}
 async function undo(){if(!receipt||busy||disabled||!window.confirm("仅撤销刚确认的Git台账事务，不会修改工作树文件。"))return;setBusy(true);setError("");try{await rpc("review.undo_batch",{batch_id:str(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});setReceipt(null);setMessage("已撤销Git台账事务。");setRefresh(n=>n+1);onChanged()}catch(e){setError(undoError(e))}finally{setBusy(false)}}
 if(data&&arr(data.items).length===0&&arr(data.historical).length===0&&!error)return null;
 return <section aria-label="Git工作区与部署"><h3>Git工作区与部署</h3>
 <p>本机只读观察，远端未联网核实。干净的当前分支不代表能够删除；工作树各自的未提交修改不会因共同远端而合并。Git 对象库不递归遍历是安全边界，工作区状态仅限本轮核实的内容。</p>
 {error&&<p role="alert">{error}</p>}{message&&<p role="status">{message}</p>}
 {!data?<p>正在读取Git工作区观察...</p>:<>
 <ul>{arr(data.items).map((x,i)=><li key={i}><details><summary>{str(x.display_name)||"匿名工作区"} · {x.is_worktree===true?"关联工作树":"独立工作副本"} · 分支 {str(x.branch)||"未知"} · {x.dirty===true?"有本地改动":x.dirty===false?"本轮未发现脏改":"未知"}</summary><p>{str(x.path)||"匿名路径"}；远端声明：{str(x.remote_url)||"未知"}</p>{x.is_worktree===true&&<p>真实共同Git目录的所有者：{str(x.owner)||"未知"}</p>}<p>同步状态：未知；不会自动执行Git命令。</p></details><p>{x.status==="registered"?"已登记":x.status==="changed"?"本轮状态变化，待确认刷新":x.status==="unregistered"?"待登记":"当前未知或记录冲突，保留旧台账"}</p></li>)}</ul>
 {data.can_register===true&&<><label><input type="checkbox" checked={group} disabled={busy||disabled} onChange={e=>{setGroup(e.target.checked);setRequest(null)}}/>我确认同一明确远端的独立克隆属于同一项目。各克隆、工作树仍保留独立部署与状态，Fork不自动并入。</label><button disabled={busy||disabled} onClick={()=>void preview("register")}>预览登记Git工作区</button></>}
 {data.can_refresh===true&&<button disabled={busy||disabled} onClick={()=>void preview("refresh")}>预览刷新本轮Git状态</button>}
 {request&&<section aria-label="Git登记确认"><p>将创建 {Number(request.new_assets)} 个项目主项，保留 {Number(request.deployment_count)} 个独立部署。</p><ul>{Array.isArray(request.groups)&&request.groups.map((g,i)=><li key={i}>{arr(g).map(x=>str(x.path)+" · "+str(x.branch)).join("；")}</li>)}</ul><button disabled={busy||disabled} onClick={()=>void apply()}>确认Git台账</button><button disabled={busy} onClick={()=>setRequest(null)}>取消</button></section>}
 {receipt&&<button disabled={busy||disabled||Number(data.revision)!==Number(receipt.global_revision)} onClick={()=>void undo()}>撤销Git台账确认</button>}
 {arr(data.historical).length>0&&<><h4>当前未核实的已登记工作区</h4><ul>{arr(data.historical).map(x=><li key={str(x.deployment_id)}>{str(x.label)||"匿名工作区"} · 上次分支 {str(x.branch)||"未知"} · 原记录保留</li>)}</ul></>}
 </>}</section>
}
