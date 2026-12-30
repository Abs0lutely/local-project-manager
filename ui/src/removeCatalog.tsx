import {useEffect,useRef,useState} from "react";
import {rpc,Json,JsonObject,undoError} from "./rpc";

function object(v:Json|undefined):JsonObject {return v&&typeof v==="object"&&!Array.isArray(v)?v:{}}
function str(v:Json|undefined){return typeof v==="string"?v:""}
function rows(v:Json|undefined){return Array.isArray(v)?v.map(object):[]}

export function RemoveCatalog({asset,close,onRemoved}:{asset:string;close:()=>void;onRemoved:()=>void}){
 const panel=useRef<HTMLElement>(null);
 useEffect(()=>{panel.current?.scrollIntoView({block:"nearest"});panel.current?.focus()},[]);
 const [preview,setPreview]=useState<JsonObject>(),[busy,setBusy]=useState(true),[error,setError]=useState("");
 useEffect(()=>{
  let active=true;
  setBusy(true);setError("");setPreview(undefined);
  void rpc("assets.remove_preview",{asset_ids:[asset]}).then(value=>{
   if(!active)return;
   const p=object(value);
   if(p.asset_id!==asset||p.disk_mutation!==false||p.personal_rule_created!==false||p.data_recoverable!==true||
       typeof p.confirm_token!=="string"||typeof p.expected_revision!=="number")throw new Error("未取得有效的移出预览。");
   setPreview(p);
  }).catch(e=>{if(active)setError(String(e))}).finally(()=>{if(active)setBusy(false)});
  return()=>{active=false};
 },[asset]);
 async function apply(){
  if(busy||!preview)return;
  setBusy(true);setError("");
  try{
   const result=object(await rpc("assets.remove_from_catalog",{
    asset_ids:[asset],expected_revision:Number(preview.expected_revision),confirm_token:str(preview.confirm_token),confirm:true}));
   if(result.asset_id!==asset||result.disk_mutation!==false||typeof result.batch_id!=="string")throw new Error("未收到有效移出回执。");
   onRemoved();close();
  }catch(e){setPreview(undefined);setError("移出未确认成功，请重新查看台账。"+String(e))}
  finally{setBusy(false)}
 }
 return <section ref={panel} tabIndex={-1} className="pl-editor" aria-label="移出台账确认">
  <h3>移出台账</h3>
  {busy&&!preview&&<p role="status">正在核对这条登记及其关联…</p>}
  {error&&<p role="alert">{error}</p>}
  {preview&&<>
   <p>将从已确认登记中移出 <strong>{str(preview.display_name)}</strong>。只移除本地台账记录，不删除、不卸载、不移动电脑中的任何文件。</p>
   <p>涉及 {rows(preview.locations).length} 个已登记位置、{Number(preview.entry_count)} 个入口。备注、标签等可随本次撤销恢复。</p>
   <ul>{rows(preview.locations).map(d=><li className="pl-path" key={str(d.id)}>{str(d.path)||str(d.label)||"未登记路径"}</li>)}</ul>
   {!!preview.candidate_count&&<p>原先确认的 {Number(preview.candidate_count)} 条发现记录回到待审阅。</p>}
   {!!preview.knowledge_count&&<p>{Number(preview.knowledge_count)} 份关联知识资料保留原文，暂解除对本条目的引用。</p>}
   <p>普通盘点中的独立观察记录保持原样；下次扫描仍可能重新发现该条目。不会添加忽略规则或个人识别规则。你可以撤销最新的一次移出；后续编辑或其他台账修改会关闭该次撤销。此预览15分钟内有效。</p>
   <button className="primary" disabled={busy} onClick={()=>void apply()}>确认仅移出台账</button>
  </>}
  <button disabled={busy} onClick={close}>取消</button>
 </section>
}

export function RecentRemoval({ready,visible,refresh,onRestored}:{ready:boolean;visible:boolean;refresh:number;onRestored:(id:string)=>void}){
 const [recent,setRecent]=useState<JsonObject>({}),[error,setError]=useState(""),[busy,setBusy]=useState(false);
 useEffect(()=>{
  if(!ready||!visible)return;
  let active=true;setRecent({});setError("");
  void rpc("assets.remove_recent",{}).then(v=>{if(active)setRecent(object(object(v).recent))}).catch(()=>{if(active)setError("暂时无法读取最近可撤销的移出记录。")});
  return()=>{active=false};
 },[ready,visible,refresh]);
 async function undo(){
  if(busy||!recent.batch_id)return;
  setBusy(true);setError("");
  try{
   const result=object(await rpc("review.undo_batch",{batch_id:str(recent.batch_id),expected_revision:Number(recent.global_revision),confirm:true}));
   if(result.restored_asset_id!==recent.asset_id||result.disk_mutation!==false)throw new Error("未收到完整撤销回执。");
   setRecent({});onRestored(str(recent.asset_id));
  }catch(e){setError(undoError(e))}finally{setBusy(false)}
 }
 if(!recent.batch_id&&!error)return null;
 return <section className="pl-editor" aria-label="最近移出台账">
  {recent.batch_id&&<><p role="status">已移出台账：{str(recent.display_name)}。电脑文件保持原样。</p><button disabled={busy} onClick={()=>void undo()}>撤销本次移出</button></>}
  {error&&<p role="alert">{error}</p>}
 </section>
}
