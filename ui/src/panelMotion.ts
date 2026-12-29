import {entranceEase} from "./easing";
import {useLayoutEffect, type RefObject} from "react";
import {animate} from "motion/mini";

// Animate only a small content group, never the glass panel or the result rows.
export function usePanelEntrance(ref:RefObject<HTMLElement>, identity?:string,kind:"intro"|"controls"="intro") {
  useLayoutEffect(()=>{
    const node=ref.current;
    if(!identity||!node||typeof node.animate!=="function")return;
    const reduced=window.matchMedia("(prefers-reduced-motion: reduce)");
    if(reduced.matches)return;
    // The control panel switches between a button and a full correction form.
    // Interpolate the new layout from its anchored edge without measuring it.
    const frames=kind==="controls"
      ? [identity==="expanded"?"translateY(-6px) scaleY(.88)":"translateY(4px) scaleY(1.08)","translateY(0px) scaleY(1)"]
      : ["translateY(5px)","translateY(0px)"];
    const animation=animate(node,{
      opacity:[0.72,1],
      transform:frames
    },{duration:0.18,ease:entranceEase});
    const stop=()=>animation.cancel();
    reduced.addEventListener("change",stop);
    return ()=>{
      reduced.removeEventListener("change",stop);
      stop();
    };
  },[identity,ref,kind]);
}
