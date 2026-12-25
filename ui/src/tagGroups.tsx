import React,{useEffect,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const arr=(v:Json|undefined)=>Array.isArray(v)?v.map(obj):[];
const tags=(v:Json|undefined)=>Array.isArray(v)?v.filter((x):x is string=>typeof x==="string"):[];
const s=(v:Json|undefined)=>typeof v==="string"?v:"",n=(v:Json|undefined)=>typeof v==="number"?v:0;
const asciiKey=(v:string)=>v.trim().replace(/[A-Z]/g,x=>x.toLowerCase());
type Intent={assets:{asset_id:string;asset_revision:number}[];tag:string;operation:"add"|"remove";expected_revision:number};
type Props={ready:boolean;visible:boolean;refresh:number;onPick:(id:string)=>void;onChanged:()=>void;onApplyFilter:(f:JsonObject,id:string)=>void;jump:{tag:string;seq:number}};
export function TagGroups({ready,visible,refresh,onPick,onChanged,onApplyFilter,jump}:Props){
 const [open,setOpen]=useState(false),[tag,setTag]=useState<string|null>(null),[query,setQuery]=useState(""),[queryDraft,setQueryDraft]=useState("");
 const [archived,setArchived]=useState(false),[page,setPage]=useState(1),[gp,setGP]=useState(1),[local,setLocal]=useState(0),[data,setData]=useState<JsonObject>({}),[saved,setSaved]=useState<JsonObject[]>([]),[savedError,setSavedError]=useState(false);
 const [busy,setBusy]=useState(false),[waiting,setWaiting]=useState(false),[error,setError]=useState(""),[selected,setSelected]=useState<Map<string,JsonObject>>(new Map()),[selectionRev,setSelectionRev]=useState<number|null>(null),[expected,setExpected]=useState<number|null>(null);
 const [editTag,setEditTag]=useState(""),[op,setOp]=useState<"add"|"remove">("add"),[preview,setPreview]=useState<{intent:Intent;value:JsonObject}|null>(null),[receipt,setReceipt]=useState<JsonObject>({}),[notice,setNotice]=useState(""),[savedName,setSavedName]=useState("");
 function filter(v:string|null){setTag(v);setPage(1);setExpected(null);setPreview(null);setData({});setError("");setLocal(x=>x+1);if(v){setSavedName("标签："+v);setEditTag(v)}}
 useEffect(()=>{if(jump.seq>0&&jump.tag){setOpen(true);filter(jump.tag)}},[jump.seq]);
 useEffect(()=>{if(!ready||!visible||!open)return;let live=true;setBusy(true);setError("");
  const fence=selectionRev??expected;
  void rpc("assets.tag_view",{tag,query,include_archived:archived,page,page_size:20,group_page:gp,...(fence===null?{}:{expected_revision:fence})}).then(v=>{if(live)setData(obj(v))}).catch(()=>{if(live){setData({});setPreview(null);setError("台账可能已更新或标签记录超过查询预算。原选择保留，请核对后清空并刷新；没有改写任何标签。")}}).finally(()=>{if(live)setBusy(false)});
  void rpc("views.list",{}).then(v=>{if(live){setSaved(arr(obj(v).items).filter(x=>{const f=obj(x.filter);return tags(f.tags).length===1&&Object.keys(f).every(k=>["tags","archive_status"].includes(k))}));setSavedError(false)}}).catch(()=>{if(live)setSavedError(true)});
  return()=>{live=false}
 },[ready,visible,open,tag,query,archived,page,gp,local,refresh,selectionRev,expected]);
 function reset(){setSelected(new Map());setSelectionRev(null);setExpected(null);setPreview(null);setNotice("");setError("");setLocal(x=>x+1)}
 function toggle(r:JsonObject){if(waiting||busy||!r.asset_id||r.tags_readable!==true)return;
  const id=s(r.asset_id);const next=new Map(selected);if(next.has(id))next.delete(id);else{if(next.size>=100)return;next.set(id,r)}
  if(!selected.size&&next.size)setSelectionRev(n(data.revision));if(!next.size)setSelectionRev(null);setSelected(next);setPreview(null);
 }
 function paged(value:number,groups=false){setExpected(n(data.revision));if(groups)setGP(value);else setPage(value)}
 async function getPreview(){if(waiting||busy||!selected.size||!editTag.trim()||!selectionRev)return;setWaiting(true);setError("");setPreview(null);setNotice("");
  const intent:Intent={assets:[...selected.values()].map(x=>({asset_id:s(x.asset_id),asset_revision:n(x.asset_revision)})),tag:editTag,operation:op,expected_revision:selectionRev};
  try{const value=obj(await rpc("assets.tag_preview",intent));setPreview({intent,value})}catch(e){setError("没有修改。请核对标签上限、选择及修订号："+String(e))}finally{setWaiting(false)}}
 async function apply(){if(waiting||!preview)return;setWaiting(true);setError("");const prev=preview;
  try{const r=obj(await rpc("assets.tag_apply",{...prev.intent,digest:s(prev.value.digest),confirm:true}));setReceipt(r);reset();setNotice(n(r.changed_count)>0?"已修改 "+n(r.changed_count)+" 个已选资产标签。":"标签已处于指定状态，本次没有写入。");onChanged()}catch(e){setError("整批未覆盖任何新标签或备注："+String(e));setPreview(null)}finally{setWaiting(false)}}
 async function undo(){if(waiting||!receipt.batch_id)return;setWaiting(true);setError("");
  try{const r=obj(await rpc("review.undo_batch",{batch_id:s(receipt.batch_id),expected_revision:n(receipt.global_revision),confirm:true}));setReceipt({});reset();setNotice("已撤销本次标签变更 "+n(r.restored_asset_tags)+" 项。");onChanged()}catch(e){setError(undoError(e)+" 新备注和标签不会被旧撤销覆盖。")}finally{setWaiting(false)}}
 async function saveView(){if(waiting||busy||savedError||!tag||!savedName.trim()||!n(data.revision)||selected.size)return;setWaiting(true);setError("");
  try{const f:JsonObject={tags:[tag],...(archived?{archive_status:"all"}:{})};const r=obj(await rpc("views.save",{name:savedName.trim(),filter:f,expected_revision:n(data.revision),confirm:true}));setExpected(null);setLocal(x=>x+1);setNotice("已保存动态标签集合："+s(r.name)+"，只保存查询条件。");onChanged()}catch(e){setError("没有保存视图："+String(e))}finally{setWaiting(false)}}
 function openSaved(row:JsonObject){const f=obj(row.filter);const t=tags(f.tags)[0];if(t){filter(t);setArchived(f.archive_status==="all");setQuery("");setQueryDraft("");onApplyFilter(f,s(row.id));}}
 const blocked=busy||waiting,out=Array.from(selected.values());
 if(!ready)return null;
 return <details className="pl-editor" open={open} onToggle={e=>setOpen(e.currentTarget.open)}><summary>我的标签分组</summary>
  <section aria-label="我的标签分组">
   <style>{`
   .pd-tag-grid{display:grid;grid-template-columns:minmax(180px,.7fr) minmax(260px,1.4fr);gap:10px}
   .pd-tag-pane{background:#fff;border:1px solid #c7dbd4;border-radius:10px;padding:10px;max-height:440px;overflow:auto;min-width:0}
   .pd-tag-pane ul{list-style:none;padding:0;margin:5px 0}.pd-tag-pane li{padding:5px 0;border-bottom:1px solid #e3eee7}
   .pd-tag-row{display:flex;align-items:flex-start;gap:6px}.pd-tag-row span{flex:1;min-width:0;overflow-wrap:anywhere}
   @media(max-width:760px){.pd-tag-grid{grid-template-columns:1fr}.pd-tag-pane{max-height:330px}}
   `}</style>
   <p>标签用于个人分类，和登记位置、实际所有权及运行依赖无关。不新建群组资产或重复计数，不移动文件。</p>
   <div className="pl-footer"><button disabled={blocked} onClick={()=>filter(null)}>全部项目</button><button disabled={blocked} onClick={reset}>清空选择并刷新</button><label><input type="checkbox" checked={archived} disabled={blocked} onChange={e=>{setArchived(e.target.checked);setPage(1);setGP(1);setExpected(null);setPreview(null)}}/>包括归档</label></div>
   <form onSubmit={e=>{e.preventDefault();setQuery(queryDraft.trim());setPage(1);setExpected(null);setPreview(null)}}><label>按项目名称筛选<input aria-label="标签项目名称筛选" value={queryDraft} maxLength={256} onChange={e=>setQueryDraft(e.target.value)}/></label><button disabled={blocked}>筛选标签项目</button></form>
   <p role="status">已明确选择 {selected.size} 个不同资产（跨页保留），共涉及 {out.reduce((a,v)=>a+n(v.all_deployment_count),0)} 个已登记位置；改变标签影响该资产，不重复修改各部署。</p>
   <p>{tag?"当前标签："+tag:"全部已登记资产"} · 独立主项 {n(data.total_main_assets)}，正式子项 {n(data.total_child_assets)}，归档 {n(data.total_archived_assets)}。</p>
   {n(data.unreadable_tag_assets)>0&&<p>存在 {n(data.unreadable_tag_assets)} 项旧标签格式需逐项核对，批量不会覆盖它们。</p>}
   {busy&&<p>读取台账…</p>}
   <div className="pd-tag-grid"><div className="pd-tag-pane"><h4>已有标签</h4><p className="pl-sub">标签计数按所选归档范围的全库计算；右侧名称筛选不改变这些计数。</p>
    <ul aria-label="标签列表">{arr(data.groups).map(g=><li key={s(g.tag_key)}><button disabled={blocked} aria-pressed={tag!==null&&asciiKey(tag)===s(g.tag_key)} onClick={()=>filter(s(g.display_tag))}>{s(g.display_tag)}（{n(g.unique_assets)} 项）</button><small>{n(g.main_assets)} 主项 · {n(g.child_assets)} 子项{n(g.archived_assets)>0?" · "+n(g.archived_assets)+" 归档":""}{n(g.spelling_count)>1?" · 大小写拼写合计":""}</small></li>)}</ul>
    {n(data.total_groups)>20&&<div><button disabled={blocked||gp===1} onClick={()=>paged(gp-1,true)}>上一页标签</button> 第 {gp} 页 <button disabled={blocked||gp*20>=n(data.total_groups)} onClick={()=>paged(gp+1,true)}>下一页标签</button></div>}
    {tag&&<><label>动态标签集合名称<input value={savedName} maxLength={160} onChange={e=>setSavedName(e.target.value)}/></label><button disabled={blocked||savedError||!savedName.trim()||selected.size>0||!n(data.revision)} onClick={()=>void saveView()}>保存当前标签动态集合</button><button disabled={blocked||!n(data.revision)} onClick={()=>onApplyFilter({tags:[tag],...(archived?{archive_status:"all"}:{})},"")}>在项目库筛选当前标签</button></>}
    <h4>已保存标签集合</h4>{savedError&&<p role="status">保存集合暂时无法读取；保留上次列表供核对，并未删除任何集合。请刷新后打开或保存。</p>}<ul aria-label="已保存标签集合">{saved.map(r=><li key={s(r.id)}><button disabled={blocked||savedError} onClick={()=>openSaved(r)}>打开 {s(r.name)}</button></li>)}</ul>
   </div><div className="pd-tag-pane"><h4>选择具体项目（不按筛选自动全选）</h4>
    <ul aria-label="标签项目列表">{arr(data.items).map(r=><li key={s(r.asset_id)}><div className="pd-tag-row"><input type="checkbox" aria-label={"选择标签项目 "+s(r.display_name)} checked={selected.has(s(r.asset_id))} disabled={blocked||r.tags_readable!==true||(!selected.has(s(r.asset_id))&&selected.size>=100)} onChange={()=>toggle(r)}/>
     <span><button onClick={()=>onPick(s(r.asset_id))}>{s(r.display_name)}</button> <small title={s(r.asset_id)}>ID {s(r.asset_id).slice(0,8)} · {r.is_formal_child===true?"正式子项："+(s(r.parent_name)||"父项")+"（不另计主项）":r.archive_status==="archived"?"归档":"独立项目"} · {n(r.all_deployment_count)} 个部署</small></span></div>
     <small>{r.tags_readable===false?"标签格式待核对":tags(r.tags).join("、")||"没有标签"}</small>
    </li>)}</ul><div><button disabled={blocked||page===1} onClick={()=>paged(page-1)}>上一页标签项目</button> 第 {page} 页 <button disabled={blocked||page*20>=n(data.total_assets_in_view)} onClick={()=>paged(page+1)}>下一页标签项目</button></div>
   </div></div>
   {selected.size>0&&<details><summary>查看已明确选择的 {selected.size} 个资产</summary><ul>{out.map(r=><li key={s(r.asset_id)}>{s(r.display_name)} · {s(r.asset_id).slice(0,8)} · {n(r.all_deployment_count)} 位置 <button disabled={blocked} onClick={()=>toggle(r)}>移出本次选择</button></li>)}</ul></details>}
   <div className="pl-editor"><h4>批量修改一个标签</h4><label>操作<select aria-label="标签批量操作" disabled={waiting} value={op} onChange={e=>{setOp(e.target.value as "add"|"remove");setPreview(null);setError("")}}><option value="add">添加标签</option><option value="remove">移除标签</option></select></label>
    <label>标签名称<input aria-label="批量标签名称" value={editTag} maxLength={48} onChange={e=>{setEditTag(e.target.value);setPreview(null);setError("")}}/></label>
    <button disabled={blocked||!selected.size||!editTag.trim()||!!error} onClick={()=>void getPreview()}>预览标签变更</button>
    {preview&&<section aria-label="标签变更确认"><h5>核对本批标签差异</h5><p>{n(preview.value.selected_count)} 个明确选择；修改 {n(preview.value.changed_count)} 个、不变 {n(preview.value.unchanged_count)} 个。所选涉及 {n(preview.value.affected_registered_deployments)} 个登记位置，实际变更涉及 {n(preview.value.changed_registered_deployments)} 个位置，只修改资产标签。</p>
     <ul>{arr(preview.value.items).map(row=>{const a=obj(row.asset);return <li key={s(a.asset_id)}>{s(a.display_name)} <small title={s(a.asset_id)}>ID {s(a.asset_id).slice(0,8)}{a.is_formal_child===true?" · 子项（"+(s(a.parent_name)||"已登记父项")+(n(a.parent_count)>1?" 等 "+n(a.parent_count)+" 项":"")+"）":""}{a.archive_status==="archived"?" · 归档":""}</small> · {n(a.all_deployment_count)} 位置：{tags(row.before).join("、")||"无"} → {tags(row.after).join("、")||"无"}{row.changed!==true?"（不变）":""}</li>})}</ul>
     <button className="primary" disabled={waiting} onClick={()=>void apply()}>确认标签变更</button><button disabled={waiting} onClick={()=>setPreview(null)}>取消标签预览</button>
    </section>}
   </div>
   {notice&&<p role="status">{notice}</p>}{receipt.batch_id&&<button disabled={waiting} onClick={()=>void undo()}>撤销本次标签变更</button>}
   {error&&<p role="alert">{error}</p>}
  </section>
 </details>
}
