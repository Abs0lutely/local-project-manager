// Ordinary scan labels only; this module does not change scan planning or save.
import type {Json} from "./rpc";
const obj=(v:unknown):v is Record<string,unknown>=>v!==null&&typeof v==="object"&&!Array.isArray(v);
const count=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0;
const volumeId=(v:unknown):v is string=>typeof v==="string"&&/^win-[0-9a-f]{8}$/.test(v);
const rootPath=(v:unknown):v is string=>typeof v==="string"&&/^[A-Z]:\\$/.test(v);
const malformed=()=>new Error("无法核对本机核心返回的盘符列表。");

export type Target={letter:string;path:string;volume_id:string|null;file_id?:string};
export type SkippedDrive={path:string;reason:string};
export type ScanPlan={targets:Target[];skipped:SkippedDrive[];historyNotes:string[];historyUnknown:boolean};
const unavailableLabels:Record<string,string>={
 access_denied:"没有访问权限",not_ready:"设备尚未就绪",no_media:"没有介质",
 volume_changed:"读取时卷身份发生变化",network:"网络盘不参与本次固定盘盘点",
 reparse:"不是可安全读取的普通本地卷",unavailable:"设备不可用，原因未确认"
};
export function scanPlan(value:Json):ScanPlan{
 if(!obj(value)||value.suggested_depth!==3||value.provisional_save_enabled!==true||typeof value.supported!=="boolean"||!Array.isArray(value.volumes))throw malformed();
 if(!value.supported){
  if(value.state!=="unsupported"||value.volumes.length!==0)throw malformed();
  throw new Error("当前平台不支持 Windows 固定盘盘点。");
 }
 const seen=new Map<string,{available:boolean;volume:string|null}>(),targets:Target[]=[],skipped:SkippedDrive[]=[],historyNotes:string[]=[];
 for(const v of value.volumes){
  if(!obj(v)||typeof v.letter!=="string"||!/^[A-Z]$/.test(v.letter)||!rootPath(v.path)||v.path!==v.letter+":\\"||seen.has(v.path)
   ||typeof v.available!=="boolean"||typeof v.kind!=="string"||v.suggested_selected!==(v.available&&v.kind==="fixed"))throw malformed();
  const id=volumeId(v.volume_id)?v.volume_id:null;
  seen.set(v.path,{available:v.available,volume:id});
  if(v.suggested_selected)targets.push({letter:v.letter,path:v.path,volume_id:id});
  else{
   const nativeReason=typeof v.unavailable_reason==="string"&&Object.hasOwn(unavailableLabels,v.unavailable_reason)?unavailableLabels[v.unavailable_reason]:undefined;
   skipped.push({path:v.path,reason:v.available?"不是固定盘，按本次范围未参加":nativeReason??"设备不可用，原因未确认"});
  }
 }
 const history=value.historical_roots;
 const historyUnknown=history===null||history===undefined;
 if(!historyUnknown){
  if(!Array.isArray(history))throw malformed();
  const missing=new Set<string>(),changed=new Set<string>();
  for(const h of history){
   if(!obj(h)||!rootPath(h.path)||!volumeId(h.volume_id))throw malformed();
   const current=seen.get(h.path);
   if(!current)missing.add(h.path);
   // A different recorded serial is sufficient only to say this old volume
   // wasn't matched at that letter. Equality does not prove physical identity.
   else if(current.available&&current.volume&&current.volume!==h.volume_id)changed.add(h.path);
  }
  for(const path of missing)skipped.push({path,reason:"此前保存过的盘符，本次未出现在系统盘符列表（当前状态未知）"});
  for(const path of changed)historyNotes.push(path+" 此前记录的卷标识与当前不同，旧卷记录仍保留");
 }
 return {targets,skipped,historyNotes,historyUnknown};
}

const gapLabels:Record<string,string>={
 permission_denied:"权限拒绝",offline_or_nonlocal:"位置离线或不是本地位置",
 missing:"本次未找到",identity_or_changed:"位置或身份发生变化、无法核对",other:"其他读取异常"
};
export function gapDescription(total:number,raw:unknown):string{
 if(total===0)return "本次浅查范围已读取";
 if(!obj(raw))return total+" 处读取缺口（具体原因未确认）";
 let sum=0;const labels:string[]=[];
 for(const [key,n] of Object.entries(raw)){
  if(!Object.hasOwn(gapLabels,key)||!count(n))return total+" 处读取缺口（具体原因未确认）";
  sum+=n;if(n>0)labels.push(gapLabels[key]+" "+n+" 处");
 }
 return sum===total?total+" 处读取缺口（"+labels.join("、")+"）":total+" 处读取缺口（具体原因未确认）";
}

export function unconfirmedDescription(kind:string):string{
 switch(kind){
 case "identity_unknown":return "卷身份无法核对";
 case "ERR_IO_PERMISSION":return "本次操作未能访问或核对";
 case "ERR_STALE_REVISION":return "卷身份或台账状态无法继续核对";
 case "ERR_NOT_FOUND":return "所需位置未找到";
 default:return "结果未确认，原因未确认";
 }
}

export type OutcomeRow={path:string;state:string;saved:boolean;gaps:number|null;canceled?:boolean;dispatched?:boolean};
export function scanOutcome(plan:ScanPlan,rows:OutcomeRow[],inserted:number,revisited:number,stopped=false,stopConfirmed=true):string{
 const saved=rows.filter(r=>r.saved),partial=saved.filter(r=>r.gaps!==0),canceled=rows.filter(r=>r.canceled===true);
 const unconfirmed=rows.filter(r=>!r.saved&&!r.canceled&&r.dispatched!==false);
 const missing=plan.targets.filter(t=>!rows.some(r=>r.path===t.path));
 const notStarted=[...rows.filter(r=>r.dispatched===false).map(r=>({path:r.path,reason:r.state})),...missing.map(t=>({path:t.path,reason:stopped?"停止后未开始":"本次未派发"}))];
 const interrupted=stopped&&(canceled.length>0||notStarted.length>0||unconfirmed.length>0);
 const title=interrupted?"盘点已停止":stopped?"盘点结束（停止请求到达时本轮已完成）":"盘点结束";
 const summary=plan.targets.length
  ?`${title}：本次计划 ${plan.targets.length} 盘；已确认保存 ${saved.length}/${plan.targets.length} 盘${saved.length?"（"+saved.map(r=>r.path).join("、")+"）":""}。`
  :"本次没有可盘点的固定盘，未开始读取。";
 const partialText=partial.length?`有读取缺口 ${partial.length} 盘，已保存实际读到的部分：${partial.map(r=>r.path+" "+r.state).join("；")}。`:saved.length?"有读取缺口 0 盘（仅统计已确认保存的本次浅查范围）。":"本次无已确认保存的盘，读取缺口情况未确认。";
 const canceledText=canceled.length?`已取消 ${canceled.length} 盘：${canceled.map(r=>r.path+" "+r.state).join("；")}。`:"";
 const unconfirmedText=unconfirmed.length?`未确认保存 ${unconfirmed.length} 盘：${unconfirmed.map(r=>r.path+" "+r.state).join("；")}。`:"未确认保存 0 盘。";
 const notStartedText=notStarted.length?`未开始 ${notStarted.length} 盘：${notStarted.map(r=>r.path+" "+r.reason).join("；")}。`:"";
 const skippedText=plan.skipped.length?`未参加 ${plan.skipped.length} 盘：${plan.skipped.map(r=>r.path+" "+r.reason).join("；")}。`:"未参加 0 盘。";
 const historyText=(plan.historyNotes.length?plan.historyNotes.join("；")+"。":"")+(plan.historyUnknown?"旧盘符清单未能核对。":"");
 const stopText=stopped?(stopConfirmed?"本轮不再启动其他盘。":"停止请求未收到核心确认；已等待当前调用结束，不再启动其他盘。"):"";
 return summary+partialText+canceledText+unconfirmedText+notStartedText+skippedText+historyText+stopText+`新增 ${inserted} 组，更新观察 ${revisited} 组；只统计确认保存的结果。按前三层及预设边界浅查，非整盘完整读取。未读取、未参加或未确认的旧记录仍保留，不代表删除。`;
}

// No fixed-drive plan or historical-drive absence inference is involved here.
export function directoryOutcome(path:string,row:OutcomeRow|undefined,inserted:number,revisited:number,stopped:boolean,stopConfirmed:boolean):string{
 const prefix="所选目录："+path+"（相对浅查前三层）。";
 const result=row?.saved?(row.gaps===0?"已确认保存。":"已保存实际读到的部分；"+row.state+"。"):
   row?.canceled||stopped&&!row?"目录盘点已停止，未提交新观察。":"未确认本次保存；"+(row?.state??"未开始读取")+"。";
 return prefix+result+(stopped&&!stopConfirmed?"停止请求未收到核心确认；已等待当前调用结束。":"")+
  "新增 "+inserted+" 组，更新观察 "+revisited+" 组；只统计确认保存的结果。未扫描其他范围，原记录保留。";
}
