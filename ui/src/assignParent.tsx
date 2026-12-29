import {useEffect,useState} from "react";
import {rpc,JsonObject,undoError} from "./rpc";

type Item={id:string;name:string;path:string|null};
type Choices={child:Item;items:Item[];revision:number;has_more:boolean};
const describe=(x:Item)=>x.name+" · "+(x.path||"未登记位置")+" · "+x.id.slice(0,8);

export function AssignParent({child,close,changed}:{child:string;close:()=>void;changed:(id:string)=>void}){
 const [page,setPage]=useState(0),[data,setData]=useState<Choices>(),[parent,setParent]=useState("");
 const [token,setToken]=useState(""),[receipt,setReceipt]=useState<JsonObject>();
 const [busy,setBusy]=useState(false),[error,setError]=useState("");
 useEffect(()=>{
  let active=true;
  setData(undefined);setError("");setParent("");setToken("");
  rpc("assets.parent_choices",{child_asset_id:child,page}).then(v=>{
   if(active)setData(v as Choices)
  }).catch(e=>{if(active)setError(String(e))});
  return ()=>{active=false};
 },[child,page]);
 const selected=data?.items.find(v=>v.id===parent);
 async function submit(){
  if(busy||!data||!selected)return;
  const args={action:"assign_parent",parent_asset_id:parent,child_asset_id:child,expected_revision:data.revision};
  setBusy(true);setError("");
  try{
   if(!token){
    const v=await rpc("assets.relation_preview",args) as JsonObject;
    if(typeof v.confirm_token!=="string")throw new Error("预览无效，请重新选择。");
    setToken(v.confirm_token);
   }else{
    const result=await rpc("assets.adjust_relation",{...args,confirm_token:token,confirm:true}) as JsonObject;
    setReceipt(result);changed(parent);
   }
  }catch(e){setToken("");setError("未归入合集："+String(e))}
  finally{setBusy(false)}
 }
 async function undo(){
  if(!receipt||busy||!window.confirm("撤销本次归入，让子项恢复独立显示？"))return;
  setBusy(true);
  try{
   await rpc("review.undo_batch",{batch_id:String(receipt.batch_id),expected_revision:Number(receipt.global_revision),confirm:true});
   changed(child);close()
  }catch(e){setError(undoError(e))}finally{setBusy(false)}
 }
 return <section aria-label="归入父合集" className="pl-editor">
  <h3>归入父合集</h3>
  {error&&<p role="alert">{error}</p>}
  {data&&<><p className="pl-path">子项：{describe(data.child)}</p>
  {receipt?<><p role="status">已归入 {selected?.name}。可以在合集详情中查看子项。</p>
   <button disabled={busy} onClick={()=>void undo()}>撤销本次归入</button></>:token&&selected?<>
   <p className="pl-path">父合集：{describe(selected)}</p>
   <p>这两个主项将显示为一个合集。搜索子项时会显示所属合集。各自的资料、位置和入口保留，不移动文件，不生成个人规则。预览十五分钟内有效，只能确认一次。</p>
   <button disabled={busy} onClick={()=>void submit()}>确认归入合集</button>
  </>:data.items.length||page?<><label>选择已有父合集<select disabled={busy} value={parent} onChange={e=>setParent(e.target.value)}>
   <option value="">请选择合集</option>
   {data.items.map(v=><option key={v.id} value={v.id}>{describe(v)}</option>)}</select></label>
   {page>0&&<button disabled={busy} onClick={()=>setPage(page-1)}>上一页合集</button>}
   {data.has_more&&<button disabled={busy} onClick={()=>setPage(page+1)}>下一页合集</button>}
   <button disabled={busy||!selected} onClick={()=>void submit()}>预览归入</button>
  </>:<p>没有可用的顶层整合包或学习资料合集。</p>}</>}
  <button disabled={busy} onClick={close}>{receipt?"关闭归入面板":"取消归入"}</button>
 </section>
}
