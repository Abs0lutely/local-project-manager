import React,{useState,useEffect} from "react";
import {rpc,Json,JsonObject} from "./rpc";
const names:Record<string,string>={bundled_component:"随附于",uses_resource:"引用资源",uses_environment:"使用环境",worktree_of:"是该项目的工作树",archive_of:"是该部署的归档",workspace_member:"属于工作区",parent_child:"是其子项目",course_chapter:"是其课程章节",deployment_of:"是其部署版本",distribution_member:"被发行清单收录于"};
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const str=(v:Json|undefined)=>typeof v==="string"?v:"";
export function RelationDetails({root,session,candidate}:{root:string;session:string;candidate:string}){
 const [ref,setRef]=useState(candidate),[page,setPage]=useState(1),[data,setData]=useState<JsonObject|null>(null),[error,setError]=useState(false);
 useEffect(()=>{let active=true;setData(null);setError(false);
  if(root&&session&&ref)void rpc("discovery.relations",{root_id:root,session_id:session,location_ref:ref,include_local_labels:true,page,page_size:8}).then(v=>{if(active)setData(obj(v))}).catch(()=>{if(active)setError(true)});
  return ()=>{active=false}},[root,session,ref,page]);
 const go=(id:string)=>{setPage(1);setRef(id)};
 const items=data&&Array.isArray(data.items)?data.items.map(obj):[],n=Number(data?.total_matches||0);
 return <section aria-label="本轮关系线索"><h5>本轮关系线索</h5>
 {ref!==candidate&&<button onClick={()=>go(candidate)}>返回所选项目</button>}
 {error?<p>本轮关系记录暂不可读取。</p>:!data?<p>正在核对本轮记录…</p>:<>
 {data.state==="not_recorded"||data.state==="unavailable"?<p>这次扫描没有可核对的关系记录，不代表不存在依赖。</p>:<>
 <p>{n?("该对象关联 "+n+" 条线索。"):"本轮未找到这个对象的关系线索。"} 引用不等于归属，也不是删除依据。发行清单收录只证明当地记录与文件字节符合，不证明独占使用、发布者认证或卸载授权。</p>
 {data.state==="partial"&&<p>当前扫描的关系记录不完整；未显示的不代表不存在。</p>}
 <ul>{items.map((e,i)=><li key={i}><span>{str(e.from_label)||"对象"} · {names[str(e.kind)]||"有关联"} · {str(e.to_label)||"另一对象"} </span><button onClick={()=>go(str(e.from_ref)===ref?str(e.to_ref):str(e.from_ref))}>查看关联对象</button></li>)}</ul>
 {n>8&&<p><button disabled={page<=1} onClick={()=>setPage(page-1)}>上一组线索</button> {page} / {Math.ceil(n/8)} <button disabled={page*8>=n} onClick={()=>setPage(page+1)}>下一组线索</button></p>}
 </>}</>}</section>
}
