import React,{useEffect,useRef,useState} from "react";
import {invoke} from "@tauri-apps/api/core";
import {listen} from "@tauri-apps/api/event";

type Match={id:string;name:string};
type Result={status:"matched"|"ambiguous"|"not_registered"|"error"; matches:Match[];limited?:boolean;total_matches?:number;hint?:string;code?:string};
type Status={sequence:number;result:Result|null};

function description(r:Result){
 switch(r.status){
 case "matched":return "已定位到登记条目；没有实际打开文件。";
 case "ambiguous":return "这一路径对应多个登记条目，请选一个查看。";
 case "not_registered":return "这个位置没有登记在当前台账，不会自动扫描、添加或启动。";
 case "error":
   if(r.code==="ERR_NOT_FOUND")return "当前台账尚未初始化或无法找到，未执行定位。";
   if(r.code==="ERR_VALIDATION")return "这不是可定位的本机路径，未执行其他操作。";
   return "暂时无法在当前台账中定位。请核对台账后再试。";
 }
}
export default function Location({select}:{select:(id:string)=>void}){
 const [result,setResult]=useState<Result|null>(null);
 const last=useRef(0),region=useRef<HTMLElement>(null),selectRef=useRef(select);
 selectRef.current=select;
 useEffect(()=>{
  let disposed=false;let stop:(()=>void)|undefined;let fallback:ReturnType<typeof setInterval>|undefined;
  async function refresh(){
   try{
    const data=await invoke<Status>("navigation_status");
    if(disposed||!Number.isSafeInteger(data.sequence)||data.sequence<=last.current||!data.result)return;
    last.current=data.sequence;setResult(data.result);
    const only=data.result.status==="matched"&&data.result.matches.length===1 ? data.result.matches[0] : undefined;
    if(only)selectRef.current(only.id);
   }catch{/* Existing catalog workflow remains usable without navigation. */}
  }
  void listen("pandian-location-ready",()=>void refresh()).then(unlisten=>{
    if(disposed){unlisten();return}
    stop=unlisten;
    // Observe pending state after subscription even if startup event was emitted early.
    void refresh();
  }).catch(()=>{
    if(disposed)return;
    void refresh();
    fallback=setInterval(()=>void refresh(),750);
  });
  return()=>{disposed=true;stop?.();if(fallback!==undefined)clearInterval(fallback);};
 },[]);
 useEffect(()=>{if(result)region.current?.focus();},[result]);
 if(!result)return null;
 return <section ref={region} className="card location" tabIndex={-1} aria-labelledby="located-title">
  <h2 id="located-title">定位登记项目</h2>
  <p role="status">{description(result)}</p>
  {result.status==="not_registered"&&result.hint==="spelling_unverified"&&
    <p>可能只是大小写拼写不同。为避免把不同项目当成同一项，请使用原登记路径或按名称搜索。</p>}
  {result.matches.length>0&&<div className="actions">{result.matches.map(m=><button key={m.id} onClick={()=>select(m.id)}>查看 {m.name}</button>)}</div>}
  {result.limited&&<p>共 {result.total_matches} 条匹配，这里只显示前 100 条。可以在项目库按名称继续查找。</p>}
  <p><button onClick={()=>setResult(null)}>关闭此提示</button></p>
 </section>
}
