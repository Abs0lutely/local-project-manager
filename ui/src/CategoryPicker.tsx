import React,{useRef,useState} from "react";
import {arrayMove} from "@dnd-kit/sortable";
import "./categoryPicker.css";

const categories=[
  ["independent","独立软件"],["project","开发项目"],["bundle","整合包"],
  ["model","AI 模型"],["resource","资料与资源"],["archive","安装包及归档"],["unclassified","未分类"]
] as const;
const views=[
  ["installed","已安装软件（自动）"],["component","配套组件（辅助）"],
  ["ignored","已忽略"],["registered","已确认资产"]
] as const;
type Category=typeof categories[number];
export type LibraryMode=Category[0]|typeof views[number][0];

// Native drag targets keep layout measurement out of the table. Only this
// picker owns the reordered display array; no category or record is edited.
export default function CategoryPicker({value,onChange}:{value:LibraryMode;onChange:(id:LibraryMode)=>void}){
  const [order,setOrder]=useState<Category[]>(()=>[...categories]);
  const [notice,setNotice]=useState("");
  const dialog=useRef<HTMLDialogElement>(null);
  const source=useRef<number|null>(null);
  const move=(from:number,to:number)=>{
    if(from===to||to<0||to>=order.length)return;
    setOrder(arrayMove(order,from,to));
    setNotice(order[from][1]+" 已移至第 "+(to+1)+" 位");
  };
  const option=([id,name]:readonly [LibraryMode,string])=><option key={id} value={id}>{name}</option>;
  return <div className="simple-library-tabs">
    <select aria-label="项目库分类" value={value} onChange={event=>onChange(event.target.value as LibraryMode)}>
      <optgroup label="类别">{order.map(option)}</optgroup>
      <optgroup label="其他视图">{views.map(option)}</optgroup>
    </select>
    <button type="button" className="sort-categories" aria-label="调整分类顺序" title="调整分类顺序"
      onClick={()=>{setNotice("");dialog.current?.showModal()}}>⇅</button>
    <dialog ref={dialog} className="category-order" aria-label="调整分类顺序" onClose={()=>{source.current=null}}>
      <h2>调整分类顺序</h2>
      <p>拖动类别或点击箭头。仅调整本次打开期间的显示顺序。</p>
      <ol>{order.map(([id,name],i)=><li key={id} draggable
        onDragStart={e=>{source.current=i;e.dataTransfer.effectAllowed="move";e.dataTransfer.setData("text/plain",name)}}
        onDragEnd={()=>{source.current=null}}
        onDragOver={e=>{if(source.current!==null)e.preventDefault()}}
        onDrop={e=>{e.preventDefault();if(source.current!==null)move(source.current,i);source.current=null}}
        onKeyDown={e=>{
          if(e.altKey&&(e.key==="ArrowUp"||e.key==="ArrowDown")){
            e.preventDefault();move(i,i+(e.key==="ArrowUp"?-1:1));
          }
        }}>
        <span aria-hidden="true">⠿</span><strong>{name}</strong>
        <button type="button" disabled={i===0} aria-label={"上移"+name} onClick={()=>move(i,i-1)}>↑</button>
        <button type="button" disabled={i===order.length-1} aria-label={"下移"+name} onClick={()=>move(i,i+1)}>↓</button>
      </li>)}</ol>
      <div role="status">{notice}</div>
      <button type="button" onClick={()=>{setOrder([...categories]);setNotice("已恢复默认顺序")}}>恢复默认</button>
      <button type="button" className="primary" onClick={()=>dialog.current?.close()}>完成</button>
    </dialog>
  </div>;
}
