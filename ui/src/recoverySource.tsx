import React,{useState,useEffect,useRef} from "react";
import {rpc,Json,JsonObject} from "./rpc";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
const rows=(v:Json|undefined):JsonObject[]=>Array.isArray(v)?v.map(obj):[];
const s=(v:Json|undefined)=>typeof v==="string"?v:"";
export function RecoverySource({taskId,expected,inventoryDigest,paths}:{taskId:string;expected:number;inventoryDigest:string;paths:string[]}){
 const [opened,setOpened]=useState(false),[sources,setSources]=useState<JsonObject[]>([]),[selected,setSelected]=useState(""),[result,setResult]=useState<JsonObject>({}),[busy,setBusy]=useState(false),[status,setStatus]=useState("");
 const sequence=useRef(0);const path=paths.length===1&&!/[\\/:]/.test(paths[0])?paths[0]:"";
 useEffect(()=>{sequence.current++;setResult({});setStatus("");setBusy(false);setSelected("");},[taskId,expected,inventoryDigest,path]);
 async function load(){const key=++sequence.current;setOpened(true);setBusy(true);setStatus("");setResult({});setSources([]);setSelected("");try{const r=obj(await rpc("space.recovery_sources",{task_id:taskId,expected_revision:expected}));if(sequence.current!==key)return;setSources(rows(r.items));setStatus(rows(r.items).length?"下列为历史已登记来源，尚未核对当前字节。":"没有关联的已登记归档；恢复来源未知。")}catch(e){if(sequence.current===key)setStatus(String(e))}finally{if(sequence.current===key)setBusy(false)}}
 function choose(value:string){sequence.current++;setSelected(value);setResult({});setStatus("尚未核对当前字节。");setBusy(false)}
 async function verify(){if(!path||!selected||busy)return;if(!window.confirm("只读取所选已登记 ZIP（最多 4 MiB，全部成员 CRC 校验）和所选文件（最多 64 KiB），计算哈希并逐字节核对；不提取、不执行、不写入。明确同意本次读取？"))return;const key=++sequence.current;setBusy(true);setResult({});setStatus("");try{const r=obj(await rpc("space.recovery_verify",{task_id:taskId,expected_revision:expected,inventory_digest:inventoryDigest,path,source_resource_id:selected,confirm_read:true}));if(sequence.current===key)setResult(r)}catch(e){if(sequence.current===key)setStatus("恢复来源未知：此次核对未通过。"+String(e))}finally{if(sequence.current===key)setBusy(false)}}
 return <section aria-label="本地恢复来源核对" style={{marginTop:12,borderTop:"1px solid #b4c9c5",paddingTop:8}}>
 <h5>本地恢复来源（不是备份或清理许可）</h5><p>选一个当前完整统计页中的普通文件，再明确选择与该部署已有正式关联的原始 ZIP。本功能目前仅支持部署顶层普通文件和完整平面 ZIP；其它格式或嵌套路径保持未知。</p>
 <button type="button" disabled={busy||!path} onClick={()=>void load()}>查询所选文件的已登记归档来源</button>
 {opened&&<><p className="pl-path">选定文件：{path||"请只选一项"}</p><label>归档来源 <select aria-label="归档来源" value={selected} onChange={e=>choose(e.target.value)} disabled={!path||busy}><option value="">请选择已登记来源</option>{sources.map(x=><option key={s(x.resource_id)} value={s(x.resource_id)}>{s(x.name)} ({s(x.format)})</option>)}</select></label>{selected&&<p className="pl-path">来源完整路径：{s(sources.find(x=>x.resource_id===selected)?.path)}</p>}<br/><small>读取需要单独确认。不会显示文件内容，不会提取或执行压缩包。</small><br/><button type="button" disabled={busy||!path||!selected} onClick={()=>void verify()}>明确核对归档和选定文件（只读取字节计算哈希）</button></>}
 {busy&&<p role="status">正在核对所选范围…</p>}{status&&<p role="status">{status}</p>}
 {result.status==="exact_bounded_local_member_match"&&<article aria-label="恢复来源核对结果"><strong>已核对本地归档成员与目标字节完全一致</strong><p>{result.same_volume===true?"归档与文件是同卷不同物理对象；同盘故障可同时丢失。":"归档与文件是不同物理对象。"} 必须保留来源。不是异盘备份，不证明整个项目可恢复、可重新下载或可重新构建；未实际备份、恢复，仍不能清理任一对象。</p><small className="pl-path">BLAKE3：{s(obj(result.proof).member_blake3)}<br/>CRC32：{s(obj(result.proof).member_crc32)}</small></article>}
 </section>
}
