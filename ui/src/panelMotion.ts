import {entranceEase} from "./easing";
import {useLayoutEffect, type RefObject} from "react";
import {animate} from "motion/mini";

// Animate only a small content group, never the glass panel or the result rows.
export function usePanelEntrance(ref:RefObject<HTMLElement>, identity?:string) {
  useLayoutEffect(()=>{
    const node=ref.current;
    if(!identity||!node||typeof node.animate!=="function")return;
    const reduced=window.matchMedia("(prefers-reduced-motion: reduce)");
    if(reduced.matches)return;
    const animation=animate(node,{
      opacity:[0.72,1],
      transform:["translateY(5px)","translateY(0px)"]
    },{duration:0.18,ease:entranceEase});
    const stop=()=>animation.cancel();
    reduced.addEventListener("change",stop);
    return ()=>{
      reduced.removeEventListener("change",stop);
      stop();
    };
  },[identity,ref]);
}
