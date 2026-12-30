import {useEffect,useState} from "react";
import type {Library,Model} from "./api";
import {request} from "./sources";
import {tr} from "./locale.ts";

type Draft={saved:Model;value:Model};
type Group=Record<string,Draft>;
function sameSettings(a:Model,b:Model){
 const fields=(m:Model)=>{
   const {collision,distances,overrides,sockets}=m.settings;
   return [collision,distances,Object.entries(overrides).sort(),sockets??[],m.assignments??{}];
 };
 return JSON.stringify(fields(a))===JSON.stringify(fields(b));
}
export function useMeshDraft(base:Model|undefined,setLibrary:React.Dispatch<React.SetStateAction<Library>>){
 const [groups,update]=useState<Record<string,Group>>({});
 const [busy,lock]=useState(false);
 const [error,fail]=useState("");
 const key=base?.id??"";
 const group=groups[key]??{};
 const dirty=(id:string)=>!!groups[id];
 useEffect(()=>{fail("")},[key]);
 useEffect(()=>{
   if(!Object.keys(groups).length)return;
   const warn=(e:BeforeUnloadEvent)=>{e.preventDefault();e.returnValue=true};
   window.addEventListener("beforeunload",warn);
   return ()=>window.removeEventListener("beforeunload",warn);
 },[groups]);
 function clear(id:string){
   update(prev=>{const next={...prev};delete next[id];return next});
 }

 function change(model:Model,patch:Partial<Model>){
   if(!key||busy)return;
   fail("");
   update(prev=>{
     const edits={...prev[key]};
     const saved=edits[model.id]?.saved??model;
     const value={...(edits[model.id]?.value??model),...patch};
     if(sameSettings(saved,value))delete edits[model.id];
     else edits[model.id]={saved,value};
     const next={...prev};
     if(Object.keys(edits).length)next[key]=edits;else delete next[key];
     return next;
   });
 }
 async function save(){
   if(!dirty(key)||busy)return;
   lock(true);fail("");
   try{
     const changes=Object.values(group).map(({saved,value})=>({
       id:saved.id,previous:saved.settings,settings:value.settings,
       previousAssignments:saved.assignments??{},assignments:value.assignments??{}
     }));
     const result=await request<{models:Model[]}>("saveMesh",{changes});
     const changed=new Map(result.models.map(m=>[m.id,m]));
     setLibrary(lib=>({...lib,models:lib.models.map(m=>changed.get(m.id)??m)}));
     clear(key);
   }catch(e){fail(tr(e instanceof Error?e.message:String(e)))}finally{lock(false)}
 }
 return {busy,discard:clear,dirty,save,error,change,edited:(m?:Model)=>m?(group[m.id]?.value??m):undefined};
}
