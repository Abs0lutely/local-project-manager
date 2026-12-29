import React,{useState} from "react";
import {formatToData} from "number-flow/lite";
import "./resultCount.css";

const formatter=new Intl.NumberFormat("zh-CN",{useGrouping:false});
const digits=(n:number)=>formatToData(n,formatter).integer;

// Align old and new digits by NumberFlow's decimal positions, without
// measuring text or rendering an entire wheel per digit.
export const ResultCount=React.memo(function ResultCount({value}:{value:number}){
  const [frame,setFrame]=useState({value,previous:value});
  if(value!==frame.value){
    const reduced=window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    setFrame({value,previous:reduced?value:frame.value});
  }
  const previous=new Map(digits(frame.previous).map(part=>[part.key,part.value]));
  return <span className="result-count" data-direction={value<frame.previous?"down":"up"}
    onAnimationEnd={event=>{
      if(event.animationName==="pd-count-in")setFrame({value,previous:value});
    }}>
    {digits(value).map(part=>{
      const old=previous.get(part.key);
      const changed=old!==part.value&&value!==frame.previous;
      return <span className={changed?"rolling":undefined} key={part.key+":"+part.value}>
        {changed&&old!==undefined&&<span aria-hidden="true" data-old={old}/>}
        <span>{part.value}</span>
      </span>;
    })}
  </span>;
});
