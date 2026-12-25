import {useEffect,useState} from "react";
import {rpc,Json,JsonObject} from "./rpc";
import {ManualVersionChoice} from "./manualVersions";
import {PinDecision} from "./historyDetails";
import {ComponentChoice} from "./componentRelations";
const obj=(v:Json|undefined):JsonObject=>v&&typeof v==="object"&&!Array.isArray(v)?v:{};
export function EntryLeads({root,session,revision,onChanged}:{root:string;session:string;revision:number;onChanged:()=>void}){
 const [versionGroup,selectVersionGroup]=useState<JsonObject|null>(null);
 const [chosen,choose]=useState<JsonObject|null>(null);
 const [folder,go]=useState("."),[page,setPage]=useState(1),[v,set]=useState<JsonObject>({}),[error,fail]=useState("");
 useEffect(()=>{let active=true;set({});fail("");if(revision>0)void rpc("discovery.entry_leads",{root_id:root,session_id:session,expected_revision:revision,relative_folder:folder,include_local_labels:true,page,page_size:12}).then(x=>{if(active)set(obj(x));}).catch(()=>{if(active)fail("本轮入口记录暂不可读，请刷新扫描结果。");});return ()=>{active=false};},[root,session,revision,folder,page]);
 const change=(p:string)=>{choose(null);set({});go(p);setPage(1);};
 const rows=Array.isArray(v.items)?v.items.map(obj):[];
 const pe=obj(v.local_pe_coverage);
 return <section aria-label="待辨认入口线索"><h4>待辨认入口线索</h4><p>这里列的是本次扫描实际看到的程序或脚本，不是已识别的软件。即使文件同名、位于不同版本目录，也不会代你选主入口、运行或登记。</p>
 {versionGroup&&<ManualVersionChoice key={String(versionGroup.path)} group={versionGroup} root={root} session={session} revision={revision} onChanged={onChanged} close={()=>selectVersionGroup(null)}/>}
 {error?<p role="alert">{error}</p>:!v.state?<p>正在读取本轮记录…</p>:v.state==="unavailable"?<p>这次扫描没有可核对的入口记录。</p>:<>
 <p>当前：{folder==="."?"扫描根目录":folder} · 直接文件 {Number(v.direct_file_paths)} 个。{v.state==="partial"?"记录或范围不完整，没列出不代表没有。":"只显示已记录的文件格式，不是全部文件清单。"} </p>
 {pe.state&&<p>本地程序版本信息：核对 {Number(pe.attempted)}/{Number(pe.eligible)} 个已记录 EXE，含可读信息 {Number(pe.usable)} 个。仅本地文件属性，不代表已验证的发布者。未读到不等于没有。</p>}
 {folder!=="."&&<button onClick={()=>change(folder.includes("/")?folder.slice(0,folder.lastIndexOf("/")):".")}>上一级目录</button>}
 <ul>{rows.map(r=><li key={String(r.key)}>{r.row_type==="folder"?<button disabled={typeof r.relative_folder!=="string"} onClick={()=>change(String(r.relative_folder))}>{String(r.label||"匿名目录")}（查看 {Number(r.observed_descendant_file_paths)} 条文件线索）</button>:<><b>{String(r.label||"匿名文件")}</b> · {r.format==="script"?"脚本":"可执行文件"}，作用未核实 {r.local_pe&&<details><summary>文件内声明的产品及版本：{String(obj(r.local_pe).product)} {String(obj(r.local_pe).version)}</summary><p>文件内声明的公司：{String(obj(r.local_pe).publisher)}。不是签名认证、不是安装证据。</p>{Number(obj(r.local_pe).possible_version_path_count)>0&&<><p>可能的同产品版本线索（同产品与公司声明，不同版本、相邻版本目录；各文件独立，未默认选择入口）。</p><ul>{(Array.isArray(obj(r.local_pe).possible_version_paths)?obj(r.local_pe).possible_version_paths as Json[]:[]).map(obj).map(x=><li key={String(x.relative_file)}>{String(x.relative_file)} · {String(x.version)}</li>)}</ul>{r.manual_target&&v.scope_complete===true&&folder!=="."&&<button onClick={()=>selectVersionGroup({path:folder+"/"+String(r.label),metadata:r.local_pe})}>人工确认多个版本属于同一软件</button>} {folder==="."&&<p>共同根启动器不会自动作为另一独立部署；如需同一软件的多个版本，请进入实际版本目录。</p>}</>}</details>} {typeof r.manual_target==="string"&&<button onClick={()=>choose(r)}>判断 {String(r.label)} 的用途</button>}</>}</li>)}</ul>
 {chosen&&rows.some(r=>r.key===chosen.key&&r.manual_target===chosen.manual_target)&&<aside aria-label="判断所选文件"><h5>{String(chosen.label)}</h5><p>知道它的用途时可以分类，或为可执行文件指定已有的所属项目。这不是选择默认启动程序。</p><PinDecision key={String(chosen.key)} row={{id:chosen.manual_target,kind:"unknown"}} sid={session} revision={revision} onChange={onChanged}/>{chosen.format==="executable"&&<ComponentChoice key={"component"+chosen.key} sid={session} relative={(folder==="."?"":folder+"/")+String(chosen.label)} onChanged={onChanged}/>}</aside>}
 {rows.some(r=>r.row_type==="observed_file"&&!r.manual_target)&&<p>这份记录仅供查看；请在最新完整、本机可核验的扫描中进行人工分类。</p>}
 {page>1&&<button onClick={()=>setPage(page-1)}>上一页线索</button>}{Number(v.total_rows)>page*12&&<button onClick={()=>setPage(page+1)}>下一页线索</button>}</>}</section>;
}
