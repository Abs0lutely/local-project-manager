import React from "react";
import {formatToData} from "number-flow/lite";
import "./resultCount.css";

const formatter=new Intl.NumberFormat("zh-CN",{useGrouping:false});

// Reuse NumberFlow's stable per-position keys. Its wheel animation would
// measure digit boxes, so let CSS fade only the digits that actually change.
export const ResultCount=React.memo(function ResultCount({value}:{value:number}){
  const {integer}=formatToData(value,formatter);
  return <span className="result-count">{integer.map(part=>
    <span key={part.key+":"+part.value}>{part.value}</span>
  )}</span>;
});
