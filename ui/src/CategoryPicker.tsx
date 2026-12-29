import React,{useRef,useState} from "react";
import {DndContext,PointerSensor,KeyboardSensor,closestCenter,useSensor,useSensors} from "@dnd-kit/core";
import {arrayMove,SortableContext,sortableKeyboardCoordinates,useSortable,verticalListSortingStrategy} from "@dnd-kit/sortable";
import {CSS} from "@dnd-kit/utilities";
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

function SortableCategory({item,index,move}:{
  item:Category;index:number;move:(from:number,to:number)=>void;
}){
  const [id,name]=item;
  const {setNodeRef,setActivatorNodeRef,listeners,attributes,transform,transition,isDragging}=useSortable({id});
  return <li ref={setNodeRef} style={{transform:CSS.Translate.toString(transform),transition,
    position:"relative",zIndex:isDragging?1:undefined,opacity:isDragging ? .8 : 1}}
    onKeyDown={e=>{
      if(!isDragging&&e.altKey&&(e.key==="ArrowUp"||e.key==="ArrowDown")){
        e.preventDefault();move(index,index+(e.key==="ArrowUp"?-1:1));
      }
    }}>
    <button type="button" className="category-handle" ref={setActivatorNodeRef}
      {...attributes} {...listeners} aria-label={"拖动"+name}><span aria-hidden="true">⠿</span>{name}</button>
    <button type="button" disabled={index===0} aria-label={"上移"+name} onClick={()=>move(index,index-1)}>↑</button>
    <button type="button" disabled={index===categories.length-1} aria-label={"下移"+name} onClick={()=>move(index,index+1)}>↓</button>
  </li>;
}

export default function CategoryPicker({value,onChange}:{value:LibraryMode;onChange:(id:LibraryMode)=>void}){
  const [order,setOrder]=useState<Category[]>(()=>[...categories]);
  const [notice,setNotice]=useState("");
  const dialog=useRef<HTMLDialogElement>(null);
  const [open,setOpen]=useState(false);
  const sensors=useSensors(
    useSensor(PointerSensor,{activationConstraint:{distance:5}}),
    useSensor(KeyboardSensor,{coordinateGetter:sortableKeyboardCoordinates})
  );
  const move=(from:number,to:number)=>{
    if(from<0||from===to||to<0||to>=order.length)return;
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
      onClick={()=>{setNotice("");setOpen(true);dialog.current?.showModal()}}>⇅</button>
    <dialog ref={dialog} className="category-order" aria-label="调整分类顺序" onClose={()=>setOpen(false)}>
      <h2>调整分类顺序</h2>
      <p>拖动类别或点击箭头。仅调整本次打开期间的显示顺序。</p>
      {open&&<DndContext sensors={sensors} collisionDetection={closestCenter} autoScroll={false}
        accessibility={{
          screenReaderInstructions:{draggable:"空格拾取，方向键移动，再按空格放下，Esc 取消。"},
          announcements:{
            onDragStart:({active})=>"已拾取"+order.find(item=>item[0]===active.id)?.[1],
            onDragOver:({over})=>over?"第 "+(order.findIndex(item=>item[0]===over.id)+1)+" 位":undefined,
            onDragEnd:()=>"已放下",onDragCancel:()=>"已取消拖动"
          }
        }}
        onDragEnd={({active,over})=>{
          if(over)move(order.findIndex(item=>item[0]===active.id),order.findIndex(item=>item[0]===over.id));
        }}>
        <SortableContext items={order.map(item=>item[0])} strategy={verticalListSortingStrategy}>
          <ol>{order.map((item,index)=><SortableCategory key={item[0]} item={item} index={index} move={move}/>)}</ol>
        </SortableContext>
      </DndContext>}
      <div role="status">{notice}</div>
      <button type="button" onClick={()=>{setOrder([...categories]);setNotice("已恢复默认顺序")}}>恢复默认</button>
      <button type="button" className="primary" onClick={()=>dialog.current?.close()}>完成</button>
    </dialog>
  </div>;
}
