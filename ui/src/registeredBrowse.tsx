import React,{useEffect,useState} from "react";
import {rpc,Json,JsonObject} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const s=(v:Json|undefined)=>typeof v==="string"?v:"";
const n=(v:Json|undefined)=>typeof v==="number"?v:0;
const health:Record<string,string>={offline:"位置离线",not_deployed:"尚未部署",partial_missing:"部分缺失",entry_broken:"入口失效",suspected_remnant:"可能为旧记录",user_verified:"曾人工核验",likely_usable:"曾观察可能可用",unknown:"状态未知"};
const issue:Record<string,string>={unverified_path:"登记路径缺失、格式不支持或历史路径不一致",conflicting_registered_identity:"同一路径历史物理身份冲突"};
type Props={ready:boolean;visible:boolean;refresh:number;onPick:(id:string,deployment?:string)=>void};
export function RegisteredBrowse({ready,visible,refresh,onPick}:Props){
 const [open,setOpen]=useState(false),[dir,setDir]=useState<string|null>(null),[unlocated,setUnlocated]=useState(false),[archived,setArchived]=useState(false);
 const [page,setPage]=useState(1),[dp,setDP]=useState(1),[reload,setReload]=useState(0),[data,setData]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[error,setError]=useState("");
 const [expected,setExpected]=useState<number|null>(null);
 useEffect(()=>{if(!ready||!visible||!open)return;let live=true;setBusy(true);setError("");
  void rpc("assets.browse_locations",{directory:dir,unlocated,include_archived:archived,page,page_size:20,directory_page:dp,...(expected===null?{}:{expected_revision:expected})}).then(v=>{if(live)setData(obj(v))}).catch(()=>{if(live){setData({});setError("登记位置无法完整读取或台账已变化。请刷新后重试；没有扫描文件、添加资产或改变归属。")}}).finally(()=>{if(live)setBusy(false)});
  return()=>{live=false};
 },[ready,visible,open,dir,unlocated,archived,page,dp,reload,refresh,expected]);
 function move(path:string|null,unknown=false){setExpected(null);setDir(path);setUnlocated(unknown);setPage(1);setDP(1);setData({})}
 function newPage(value:number,dirs=false){setExpected(n(data.revision));if(dirs)setDP(value);else setPage(value)}
 if(!ready)return null;
 return <details open={open} onToggle={e=>setOpen(e.currentTarget.open)} className="pl-editor">
  <summary>按已登记位置浏览</summary>
  <section aria-label="已登记位置浏览" className="pd-location-browser">
   <style>{`
   .pd-location-browser .pd-location-grid{display:grid;grid-template-columns:minmax(170px,.85fr) minmax(260px,1.5fr);gap:12px;align-items:start}
   .pd-location-browser .pd-location-pane{min-width:0;border:1px solid #c7dbd4;border-radius:10px;background:#fff;padding:10px;max-height:470px;overflow:auto;scrollbar-gutter:stable}
   .pd-location-browser .pd-location-pane ul{list-style:none;padding:0;margin:8px 0}
   .pd-location-browser .pd-location-dir{display:flex;align-items:center;gap:6px;width:100%;text-align:left;overflow-wrap:anywhere}
   .pd-location-browser .pd-location-dir strong{flex:1;font-weight:600}.pd-location-browser .pd-location-dir small{white-space:nowrap}
   .pd-location-browser .pd-location-pane li{padding:6px 0;border-bottom:1px solid #e6efeb}
   .pd-location-browser .pd-assets>li{padding:8px;border-radius:8px;margin:4px 0;background:#f8fbfa;border:1px solid #d9e7e1}
   .pd-location-browser .pd-assets>li>button{font-weight:600}.pd-location-browser .pl-path{margin:5px 0;overflow-wrap:anywhere}
   @media(max-width:760px){.pd-location-browser .pd-location-grid{grid-template-columns:1fr}.pd-location-browser .pd-location-pane{max-height:340px}}
   `}</style>
   <p>只显示台账记录，不触碰电脑文件。目录内可有多款独立软件；目录不是项目，路径接近不是同一软件。路径和入口状态均是历史记录，当前是否存在或可用未重新核验。</p>
   <div className="pl-footer">
    <button disabled={busy} onClick={()=>move(null)}>全部登记位置</button>
    <button disabled={busy||(!dir&&!unlocated)} onClick={()=>move(s(data.parent_directory)||null)}>上一级</button>
    <button disabled={busy} onClick={()=>move(null,true)}>无明确登记位置或路径冲突（{n(data.unlocated_assets)}）</button>
    <button disabled={busy} onClick={()=>{setExpected(null);setPage(1);setDP(1);setReload(x=>x+1)}}>刷新登记位置</button>
    <label><input type="checkbox" checked={archived} onChange={e=>{setArchived(e.target.checked);setExpected(null);setPage(1);setDP(1)}}/> 包括归档历史</label>
   </div>
   <p className="pl-path">当前：{unlocated?"未定位 / 有冲突":dir||"全部台账"}</p>
   {busy&&<p role="status">正在读取已有记录…</p>}{error&&<p role="alert">{error}</p>}{!busy&&!error&&<>
   {data.case_variant_not_merged===true&&<p>存在大小写相近的记录，未认定为同一路径；请选择准确登记的拼写。</p>}
   <p role="status">独立活动主项 {n(data.total_main_assets)} 个 · 正式子项 {n(data.total_child_assets)} 个 · 归档资产 {n(data.total_archived_assets)} 个 · 此处共 {n(data.total_assets_in_view)} 个不重复资产、{n(data.total_matching_deployments)} 个登记位置。</p>
   <p>一个项目可同时出现在多个目录；目录内统计可以重叠，不增加首页独立主项计数。</p>
   <div className="pd-location-grid"><div className="pd-location-pane"><h4>登记目录</h4>
   <ul aria-label="登记目录树">{arr(data.directories).map(d=>{const path=s(d.directory),short=path.endsWith("/")?path:path.split("/").pop()||path;return <li key={path}><button className="pd-location-dir" aria-label={path} title={path} onClick={()=>move(path)}><strong>▸ {short}</strong><small>{n(d.unique_assets)} 项 · {n(d.deployment_count)} 位</small></button></li>})}</ul>
   {n(data.total_directories)>20&&<div><button disabled={dp===1} onClick={()=>newPage(dp-1,true)}>上一页目录</button> 第 {dp} 页 <button disabled={dp*20>=n(data.total_directories)} onClick={()=>newPage(dp+1,true)}>下一页目录</button></div>}
   </div><div className="pd-location-pane"><h4>匹配资产（不重复）</h4>
   {n(data.total_assets_in_view)===0?<p>{data.status==="spelling_unverified"?"拼写未核实，没有匹配的明确记录。":"没有匹配的登记记录；不会自动扫描该位置。"}</p>:<ul aria-label="按位置匹配的资产" className="pd-assets">{arr(data.items).map(a=><li key={s(a.asset_id)} style={{marginBottom:"0.7em"}}>
    <button onClick={()=>onPick(s(a.asset_id))}>{s(a.display_name)}</button> <small>{a.is_formal_child===true?"正式子项（不是独立主计数）":a.archive_status!=="active"?"归档资产":"独立项目"} · 匹配 {n(a.matching_deployment_count)} 个位置 / 本次台账 {n(a.all_deployment_count)} 个位置</small>
    {a.no_registered_deployment===true&&<p>当前筛选没有登记位置。</p>}
    <ul>{arr(a.deployments).map(d=><li key={s(d.deployment_id)}>
     <button onClick={()=>onPick(s(a.asset_id),s(d.deployment_id))}>查看位置 {s(d.label)||"登记位置"}</button> · {s(d.version)||"版本未知"} · {d.archived===true?"归档历史 · ":""}{health[s(d.health_status)]||"上次状态未知"} · {n(d.entry_count)} 个入口（{n(d.review_required_count)} 个待核）
     <p className="pl-path">{s(d.root_path)||s(d.canonical_path)||"没有可靠本机路径"}</p>
     {s(d.path_issue)&&<p>{issue[s(d.path_issue)]||"路径证据不足"}；不作为同一路径归并。</p>}
     {d.identity_recorded!==true&&<small>物理身份未记录；</small>}{d.potential_recorded_alias===true&&<small>存在可能的登记别名，仍分别显示；</small>}<small>当前可用性未核验。</small>
    </li>)}</ul>{a.deployments_truncated===true&&<p>此处仅列前20个匹配位置，点击资产查看更多已登记详情。</p>}
   </li>)}</ul>}
   <div><button disabled={page===1} onClick={()=>newPage(page-1)}>上一页位置资产</button> 第 {page} 页 <button disabled={page*20>=n(data.total_assets_in_view)} onClick={()=>newPage(page+1)}>下一页位置资产</button></div></div></div>
   </>}
  </section>
 </details>
}
