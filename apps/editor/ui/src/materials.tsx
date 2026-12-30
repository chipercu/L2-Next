import {useEffect,useState} from "react";
import {tr} from "./locale.ts";
import {request} from "./sources";
import type {Graph,Material} from "./api";
import {Sample,type Engine} from "./surface";
export {NewMaterial,MaterialDocument} from "./materialDocument";

type Row={keys:string[];children:Material[];conflict:boolean;graph:Graph;target:string;images:string[];created:boolean};
type Plan={rows:Row[]};
type Source={id:string;rev:string};

export function PackageMaterial({source,index,engine}:{source:Source;index:number;engine?:Engine}){
 const [row,set]=useState<Row>();
 const [error,fail]=useState("");
 const {id,rev}=source;
 useEffect(()=>{
  let live=true;
  const timer=setTimeout(()=>request<Plan>("materialPlan",{id,rev,indices:[index],preview:true})
    .then(p=>{if(live)set(p.rows[0])}).catch(e=>{if(live)fail(String(e))}),120);
  return ()=>{live=false;clearTimeout(timer)};
 },[id,rev,index]);
 if(!row)return <div className="sc-preview" role="status">{error||tr("Loading\u2026")}</div>;
 const images=row.images.map(i=>"data:image/png;base64,"+i);
 return <>
  <Sample engine={engine} graph={row.graph} src={images[0]??""} sources={images} sourceIds={row.keys} materials={row.children}/>
  <small>{tr(row.conflict?"Local file conflict":row.created?"Ready to import":"Already imported")} · {tr(row.graph.mode)} · UV{row.graph.uv}</small>
  <small title={"content/"+row.target} style={{overflowWrap:"anywhere"}}>content/{row.target}</small>
 </>;
}
