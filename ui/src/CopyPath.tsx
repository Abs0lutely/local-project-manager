import React,{useState} from "react";
import {RippleButton} from "./vendor/magicui/RippleButton";
import "./copyPath.css";

export function CopyPath({path}:{path:string}){
  const [pending,setPending]=useState(false);
  const [notice,setNotice]=useState("");
  async function copy(){
    if(pending)return;
    setPending(true);
    setNotice("");
    try{
      await navigator.clipboard.writeText(path);
      setNotice("已复制路径");
    }catch{
      setNotice("复制失败，请选中路径后按 Ctrl+C。");
    }finally{
      setPending(false);
    }
  }
  return <div className="path-line">
    <p className="original-path">{path}</p>
    <RippleButton type="button" disabled={pending} onClick={()=>void copy()} duration="360ms" rippleColor="var(--blue)">复制路径</RippleButton>
    <span role="status">{notice}</span>
  </div>;
}
