import {runPackageQueue} from "./importQueue.ts";
import {SourceSound} from "./sound";
import {Volume2} from "lucide-react";
import {ImportLod} from "./importLod";
import {bindings,type Model,type Material} from "./api";
import {useLayoutEffect} from "react";
import {ImportLoader} from "./importLoader";
import {readProgress,type Progress} from "./importProgress";
import { packageTree } from "./packageTree.ts";
import { PackageTexture } from "./textures";
import {PackageMaterial} from "./materials";
import type {Engine} from "./surface";
import { tr } from "./locale.ts";
import { Button } from "./button";
import {useState,useRef,useEffect,useMemo} from "react";
import {Box,Boxes,File,Folder,RefreshCw,ArrowLeft,Lock,X,Settings} from "lucide-react";

export type Pick={id:string;rev:string;package:number;ref:number};
type Source={id:string;name:string;folder:string;metadata:boolean;rev:string;count:number;error:string;progress?:number[];folders:Record<string,number>;types:Record<string,number>};
type State={list:Source[];active:string;selected?:string;picking:boolean};
type Pack={textureExports:number;file:string;hash:string;status:string;direct:boolean;version:number;count:number;imports:number};
type Item={local?:string;id:number;file:string;row:{package:number;reference:number;path:string;kind:string;class:string;issue:string};links:number;users:number};
type Detail=Item&{surface?:{width:number;height:number;format:string;levels:number}};
type Page={total:number;rows:Item[];counts:Record<string,number>};
export async function request<T>(op:string,args:object={}):Promise<T>{
 const res=await fetch("/api/v1/sources",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({...args,op})});
 const data=await res.json();
 if(!res.ok) throw Error(tr(data.error));
 return data;
}
const toolNames=()=>({sound:tr("Sound"),mesh:tr("Static Mesh"),vertex:tr("Vertex animation"),texture:tr("Texture"),material:tr("Material"),terrain:tr("Terrain"),region:tr("Region"),animation:tr("Animation")});


type Mode="settings"|"catalog";
export type Inspection={id:string;slots:string};
type ImportProps={inspect:(v:Inspection|undefined)=>void;engine?:Engine;imported:()=>Promise<void>};
export function Sources({initial,close,engine,imported,inspect}:ImportProps&{initial:Mode;close:()=>void;}){
 const dialog=useRef<HTMLDialogElement>(null);
 const [mode,show]=useState<Mode>(initial);
 const [locked,lock]=useState(false);
 const [data,set]=useState<State>({list:[],active:"",picking:false});
 const [selected,choose]=useState("");
 const [names,rename]=useState<Record<string,string>>({});
 const [removed,remove]=useState<string[]>([]);
 const [active,activate]=useState<string>();
 const [dirty,edit]=useState(false);
 const [folder,scope]=useState("");
 const [error,fail]=useState("");
 const [busy,wait]=useState(false);
 const list=data.list.filter(x=>!removed.includes(x.id));
 const current=active??data.active;
 const src=list.find(x=>x.id===(mode==="catalog"?data.active:selected || current))??(mode==="settings"?list[0]:undefined);
 async function run(op:string,args:object={},after?:()=>void){
  wait(true);fail("");
  try{
   const next=await request<State>(op,args);
   if(next.selected){
    choose(next.selected);edit(true);
    remove(prev=>prev.filter(id=>id!==next.selected));
    if(!current)activate(next.selected);
   }
   set(next);after?.();
  }catch(e){fail(String(e))}finally{wait(false)}
 }
 useEffect(()=>{dialog.current?.showModal();void run("state");
 return ()=>{void request("releaseSources").catch(()=>{})}
 },[]);
 const working=data.picking||data.list.some(x=>x.progress);
 useEffect(()=>{
  if(working&&!busy){const t=setTimeout(()=>void run("poll"),1000);return ()=>clearTimeout(t)}
 },[working,busy,data]);
 function leave(){
  if(locked||busy||data.picking)return;
  if(!dirty)close();
  else if(confirm(tr("Discard source changes?")))void run("cancel",{},close);
 }
 function save(){
  void run("save",{active:current,list:list.map(x=>({id:x.id,name:names[x.id]??x.name}))},()=>{
   edit(false);rename({});remove([]);activate(undefined);show("catalog");
  })
 }
 const [files,setFiles]=useState<Pack[]>([]);
 useEffect(()=>{
  let live=true;setFiles([]);
  if(src?.rev&&mode==="settings")request<Pack[]>("packages",{id:src.id,rev:src.rev}).then(p=>{if(live)setFiles(p)}).catch(e=>fail(String(e)));
  return ()=>{live=false}
 },[src?.rev,mode]);
 const scan=src&&<Button disabled={busy} onClick={()=>run(src.progress?"stop":"scan",{id:src.id})}><RefreshCw/>{src.progress?tr("Stop"):tr("Rescan")}</Button>;
 const browse=()=>run("browse");
 return <dialog className={"source-window source-"+mode} ref={dialog} onCancel={e=>{e.preventDefault();leave()}}>
 <div className="sc-bar" inert={locked}>{mode==="settings"?<Settings/>:<Boxes/>}<strong>{mode==="settings"?tr("Source settings"):tr("Source Catalog")}</strong>
 {mode==="catalog"&&<Button title={tr("Source settings")} onClick={()=>{choose(data.active);show("settings")}}><Folder/>{src?.name||tr("Source settings")} ▾</Button>}
 <span/><Button className="sc-close" aria-label={tr("Close")} onClick={leave}><X/></Button></div>
 {error&&<p role="alert">{error}</p>}
 {mode==="settings"?<div className="sc-grid">
 <section><h4>{tr("Saved sources")}</h4>
 {list.map(x=><Button title={tr("Choose a source to configure")} key={x.id} aria-pressed={src===x} onClick={()=>choose(x.id)}>{current===x.id?"☑":"☐"} <Folder/>{names[x.id]??x.name}</Button>)}
 <Button style={{marginTop:"auto"}} disabled={busy||data.picking} onClick={browse}>{tr("＋ Add source")}</Button></section>
 <section><h4>{tr("Client source")}</h4>{src?<><label>{tr("Display name")}<input title={tr("Name shown in the source list")} value={names[src.id]??src.name} onChange={e=>{rename({...names,[src.id]:e.target.value});edit(true)}}/></label>
 {tr("Client folder")}<div className="sc-actions"><b><Folder/> {src.folder}</b><Button disabled={busy||data.picking} onClick={browse}>{tr("Browse…")}</Button></div>
 <small><Lock/> {tr("Read only")}</small>
 <h4>{tr("Package folders")}</h4>
 <div className="sc-scroll"><div className="sc-row"><b>{tr("Folder")}</b><b>{tr("Type")}</b><b>{tr("Packages")}</b></div>
 {Object.entries(src.folders??{}).map(([f,n])=><Button title={tr("Open the folder in the catalog")} key={f} className="sc-row" disabled={dirty||src.id!==data.active}
 onClick={()=>{scope(f);show("catalog")}}><span><Folder/> {f}</span><span>{[...new Set(files.filter(p=>parentOf(p.file)===f).map(p=>"."+p.file.split(".").pop()))].join(", ")}</span><span>{n}</span></Button>)}</div>
 <div className="sc-actions">{scan}
 
 <Button onClick={()=>{activate(current===src.id?"":src.id);edit(true)}}>{current===src.id?tr("Disconnect"):tr("Set active")}</Button>
 <Button onClick={()=>{if(confirm(tr("Remove source from settings? Files will be kept."))){remove([...removed,src.id]);if(current===src.id)activate("");choose("");edit(true)}}}>{tr("Remove")}</Button></div>
 
 </>:<p>{tr("Add a client folder on the Host to begin.")}</p>}</section>
 <section><h4>{tr("Validation")}</h4><p>{src?.progress?tr("Scanning…"):tr(src?.error)|| (src?.rev?tr("✓ Scan complete"):tr("Select folder"))}</p>
 <p>{tr("Packages")} · {src?.count??0}</p><p>{Object.keys(src?.folders??{}).length} {tr("folders")}</p>
 <p>{files.filter(p=>p.direct).length} {tr("readable tables")}</p><p>{files.filter(p=>!p.direct&&p.count).length} {tr("metadata only")}</p>
 <hr/><h4>{tr("Indexed objects")}</h4>
 {Object.entries(toolNames()).map(([k,v])=><p key={k}> {v} · {src?.types?.[k]??"—"}</p>)}
 <p>{tr("Textures in open packages")} · {files.reduce((n,p)=>n+(p.direct?p.textureExports:0),0)}</p></section>
 </div>:src?.rev?<Catalog inspect={inspect} engine={engine} imported={imported} working={locked} wait={lock} key={src.id+src.rev} folder={folder} src={src} scan={scan}/>:<section>{src?.progress?tr("Reading package tables…"):src?tr("Catalog unavailable"):tr("Connect a client in Source settings.")}</section>}
 {(mode==="settings"||!src?.rev)&&<div className="sc-bar"><span role="status">{status(src)}</span>
 {mode==="catalog"&&scan}<Button onClick={leave}>{mode==="settings"?tr("Cancel"):tr("Close")}</Button>
 {mode==="settings"&&<Button className="primary" disabled={busy||data.picking} onClick={save}>{tr("Save settings")}</Button>}</div>}
 </dialog>
}
const status=(s?:Source)=>s?.progress?tr("Scanning")+" "+s.progress.join(" / "):tr(s?.error)||(s?.rev?"✓ "+tr("Packages")+" · "+s.count:tr("No index"));
const parentOf=(f:string)=>f.includes("/")?f.slice(0,f.lastIndexOf("/")):".";
const short=(r:Item)=>r.row.path.split(".").at(-1);
const icon=(r:Item)=>r.row.kind==="sound"?<Volume2/>:(r.row.kind==="mesh"||r.row.kind==="vertex"||r.row.class==="Engine.SkeletalMesh")?<Box/>:<File/>;
const empty={folder:"",file:"",search:"",view:"objects",skip:0,index:-1};
function Catalog({src,folder,scan,engine,imported,working,wait,inspect}:ImportProps&{working:boolean;wait:(v:boolean)=>void;scan:React.ReactNode;src:Source;folder:string}){
 useEffect(()=>()=>{void request("clearMeshPreview",{id:src.id,rev:src.rev}).catch(()=>{})},[src.id,src.rev]);
 const [refresh,reload]=useState(0);
 const [issues,setIssues]=useState<string[][]>([]);
 const [updates,setUpdates]=useState<string[]>([]);
 const [kept,setKept]=useState<string[]>([]);
 const reportWindow=useRef<HTMLDialogElement>(null);
 const [packs,packages]=useState<Pack[]>([]);
 const [filter,find]=useState("");
 const defaults=empty;
 const [q,set]=useState({...defaults,folder:src.folders[folder]?folder:""});
 const [stack,history]=useState<typeof empty[]>([]);
 const [page,result]=useState<Page>();
 const [d,detail]=useState<Detail>();
 const [error,fail]=useState("");
 const {id,rev}=src;
 useEffect(()=>{request<Pack[]>("packages",{id,rev}).then(packages).catch(e=>fail(String(e)))},[]);
 useEffect(()=>{
  let live=true;
  result(undefined);
  const timer=setTimeout(()=>request<Page>("page",{...q,id,rev}).then(p=>{if(live){
     result(p);
     if(q.file && q.view==="objects" && !q.search && !q.skip){
       const first=p.rows[0];
       if(first)set(previous=>previous.index===-1 && previous.file===q.file?{...previous,index:first.id}:previous);
     }
   }}).catch(e=>{if(live)fail(String(e))}),150);
  return ()=>{live=false;clearTimeout(timer)}
 },[q.file,q.folder,q.view,q.skip,q.search,refresh]);
 useEffect(()=>{
  let live=true;detail(undefined);
  if(q.index>=0)request<Detail>("details",{id,rev,index:q.index}).then(p=>{if(live)detail(p)}).catch(e=>{if(live)fail(String(e))});
  return ()=>{live=false}
 },[q.index]);
 function change(p:Partial<typeof empty>){set({...q,index:-1,skip:0,...p})}
 const pack=packs.find(p=>p.file===q.file);
 const packIndex=useMemo(()=>new Map(packs.map((p,i)=>[p,i])),[packs]);
 const pkg=pack?packIndex.get(pack)??-1:-1;
 const [refs,available]=useState<number[]>([]);
 const [importMode,setImportMode]=useState("new");
 const [lodMode,changeLod]=useState("auto");
 const [basket,setBasket]=useState(new Map<number,Set<number>>());
 const [full,mark]=useState(new Set<number>());
 const [selecting,pending]=useState(false);
 const checked=useMemo(()=>new Set([...basket.values()].flatMap(v=>[...v])),[basket]);
 const batchName=basket.size===1?packs[[...basket.keys()][0]]?.file??"":tr("Packages")+" · "+basket.size;
 useEffect(()=>{
  if(!packs.length)return;
  let live=true;
  request<[number,number[]][]>("pendingImports",{id,rev}).then(jobs=>{
   if(!live||!jobs.length)return;
   setBasket(current=>current.size?current:new Map(jobs.filter(([k])=>packs[k]).map(([k,v])=>[k,new Set(v)])));
  }).catch(e=>{if(live)fail(String(e))});
  return ()=>{live=false}
 },[id,rev,packs]);
 async function pick(list:Pack[],on:boolean){
  if(selecting||working)return;
  const indexes=list.map(p=>packIndex.get(p)!);
  pending(true);reportTo("");
  try{
   const rows=on?await request<Record<string,number[]>>("selectMany",{id,rev,packages:indexes}):{};
   const next=new Map(basket),all=new Set(full);
   for(const k of indexes){
    if(rows[k]?.length){next.set(k,new Set(rows[k]));all.add(k)}
    else {next.delete(k);if(on&&Object.keys(rows).length)all.add(k);else all.delete(k)}
   }
   if(on&&!Object.keys(rows).length)reportTo(tr("No matching records"));
   setBasket(next);mark(all);
  }catch(e){reportTo(String(e))}finally{pending(false)}
 }
 function box(list:Pack[],label:string){
  const keys=list.map(p=>packIndex.get(p)!);
  const on=keys.every(k=>full.has(k)),some=keys.some(k=>basket.has(k));
  return <input style={{flexShrink:0,width:15,height:15,accentColor:"#12cdb3"}} type="checkbox" title={label} aria-label={label} disabled={selecting||working} checked={on} ref={e=>{if(e)e.indeterminate=!on&&some}} onChange={e=>void pick(list,e.target.checked)}/>
 }
 const [report,reportTo]=useState("");

 useEffect(()=>{
  let live=true;available([]);reportTo("");setIssues([]);setKept([]);setUpdates([]);
  if(pkg>=0)request<number[]>("packageRefs",{id,rev,package:pkg})
   .then(r=>{if(live)available(r)}).catch(e=>{if(live)fail(String(e))});
  return ()=>{live=false}
 },[pkg,id,rev]);
 function toggle(index:number){
  const next=new Set(basket.get(pkg));
  if(next.has(index))next.delete(index);else next.add(index);
  const map=new Map(basket),all=new Set(full);
  if(next.size)map.set(pkg,next);else map.delete(pkg);
  if(refs.length&&refs.every(i=>next.has(i)))all.add(pkg);else all.delete(pkg);
  setBasket(map);mark(all);reportTo("");
 }
 const [progress,update]=useState<Progress>();
 const [saving,savePhase]=useState(false);
 async function submit(args:object){
  const response=await fetch("/api/v1/sources",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({...args,op:"importSelection"})});
  return readProgress(response,update,tr);
 }
 const [queueTitle,setQueueTitle]=useState("");
 const [stopping,setStopping]=useState(false);
 const stopQueue=useRef(false);
 async function queuedImport(){
  const replace=importMode==="overwrite";
  const title=tr("Packages")+" ? "+basket.size+" / "+tr("Objects")+" ? "+checked.size;
  const mode=tr(replace?"Overwrite files":importMode==="update"?"Update changed":"New only");
  if(!confirm([title,mode,tr("Process packages one at a time? Each completed package and its dependencies will be saved immediately."),replace?tr("Confirm replacements for each package."):""].filter(Boolean).join("\n")))return;
  stopQueue.current=false;setStopping(false);
  wait(true);reportTo("");setIssues([]);setKept([]);setUpdates([]);
  const failures:string[][]=[];
  try{
   await request("startQueue",{id,rev,jobs:[...basket].map(([key,ids])=>[key,[...ids]])});
   const result=await runPackageQueue(basket,async(job,digest)=>{
    const file=packs[job.key].file;
    setQueueTitle(job.position+" / "+job.total+" ? "+file);
    savePhase(!!digest);
    update({step:"objects",done:0,total:job.indices.length,name:""});
    return submit({id,rev,package:job.key,indices:job.indices,importMode,lodMode,
     ...(digest?{selection:digest,overwriteConfirmed:replace}:{})});
   },(job,plan)=>{
    if(!replace||!plan.report.updates?.length)return true;
    const paths=plan.report.updates;
    return confirm([packs[job.key].file,tr("Update files")+" "+paths.length,...paths.slice(0,6),
     tr("Overwrite local files including dependencies? This cannot be undone.")].join("\n"));
   },()=>stopQueue.current,(job,error)=>{
    const reason=String(error);
    failures.push([packs[job.key]?.file??String(job.key),reason]);
    // A disconnected host or a storage failure affects every remaining package.
    return !(error instanceof TypeError||/Cannot stage import|os error 112|Refresh catalog|Import interrupted/i.test(reason));
   },async(key,left)=>{await request("advanceQueue",{id,rev,jobs:[[key,left]]})});
   const problems=[...failures,...result.issues];
   setIssues(problems);setKept(result.kept);setUpdates(result.updates);
   setBasket(result.remaining);mark(new Set());
   const summary=[result.completed+result.failedPackages<basket.size?tr("Queue stopped"):"",
    tr("Packages")+" "+result.completed+" / "+basket.size, tr("Imported")+" "+result.imported,
    tr("Already imported")+" "+result.skipped,tr("Blocked")+" "+problems.length,
    result.clips?tr("Animation clips")+" +"+result.clips:"",
    result.vertices?tr("Vertex animation")+" +"+result.vertices:"",
    result.meshes?tr("Skeletal mesh files")+" +"+result.meshes:"",
    result.levels?"LOD +"+result.levels:""].filter(Boolean).join(" ? ");
   reportTo(summary);
   // Refresh once, even when the response to the last commit was interrupted.
   if(result.completed||failures.length){
    reload(v=>v+1);
    try{await imported()}catch(e){reportTo(summary+" ? "+String(e))}
   }
  }catch(e){reportTo(String(e))}
  finally{setQueueTitle("");wait(false);if(replace)setImportMode("new")}
 }
 async function batch(){
  if(selecting||working||!checked.size)return;
   if(basket.size>1)return queuedImport();
  const args={id,rev,importMode,lodMode,indices:Array.from(checked)};
  wait(true);reportTo("");savePhase(false);update({step:"objects",done:0,total:checked.size,name:""});
  try{
   const {digest,files,report:r}=await submit(args);
   setUpdates(r.updates??[]);setIssues(r.issues);setKept(r.preserved??[]);
   const updatesCount=r.updates?.length??0;
   const counts=[r.vertexFiles?tr("Vertex animation")+" +"+r.vertexFiles:"",r.skeletalFiles?tr("Skeletal mesh files")+" +"+r.skeletalFiles:"",r.motionFiles?tr("Animation clips")+" +"+r.motionFiles:""].filter(Boolean);
   const summary=[batchName,...counts,r.meshMetadata?tr("Model settings")+" +"+r.meshMetadata:"",tr("Kept local edits")+" "+(r.preserved?.length??0),tr("Ready to import")+" "+r.ready.length,tr("Already imported")+" "+r.skipped.length,tr("Blocked")+" "+r.issues.length,
    r.sounds?tr("Sound")+" +"+r.sounds:"",r.lod?.created?"LOD +"+r.lod.created+" · "+Math.ceil(r.lod.bytes/1024)+" "+tr("KiB"):"",r.lod?.skipped?tr("Skipped LOD")+" "+r.lod.skipped:"",tr("New files")+" "+(files-updatesCount),tr("Update files")+" "+updatesCount,tr("Materials")+" +"+r.materials,tr("Textures")+" +"+r.textures,...r.issues.slice(0,5).map(([name,reason])=>name+" - "+tr(reason)),r.levels?tr("Only the top level will be saved"):""].filter(Boolean);
   if(files||r.meshMetadata){
    const replace=importMode==="overwrite";
    if(!confirm([...summary,"",...(replace?[tr("Overwrite local files including dependencies? This cannot be undone."),...(r.updates??[]).slice(0,6)]:[tr("Import ready objects?")])].join("\n")))return;
    savePhase(true);update({step:"objects",done:0,total:checked.size,name:""});
    await submit({...args,selection:digest,overwriteConfirmed:replace});
   }else alert(summary.join("\n"));
   const left=new Set(checked);
   for(const i of [...r.ready,...r.skipped])left.delete(i);
   const retained=new Map<number,Set<number>>();
   for(const [k,v] of basket){const rest=new Set([...v].filter(i=>left.has(i)));if(rest.size)retained.set(k,rest)}
   await request("advanceQueue",{id,rev,jobs:[...basket.keys()].map(k=>[k,[...(retained.get(k)??[])]])});
   setBasket(retained);mark(new Set());reportTo([...counts,tr("Imported")+" "+r.ready.length+(r.lod?.created?" · LOD +"+r.lod.created:""),tr("Already imported")+" "+r.skipped.length,tr("Blocked")+" "+r.issues.length].join(" / "));
   if(files||r.meshMetadata){reload(v=>v+1);await imported()}
  }catch(e){reportTo(String(e))}
  finally{wait(false);if(importMode==="overwrite")setImportMode("new")}
 }
 const [forward,next]=useState<typeof empty[]>([]);
 const go=(to:typeof empty)=>{history([...stack,q]);next([]);set(to)};
 const groups=useMemo(()=>packageTree(packs,filter),[packs,filter]);
 const shown=groups.reduce((n,[,rows])=>n+rows.length,0);
 const problems=new Map(issues.map(([name,why])=>[name,tr(why)]));
 const texture=d?.row.class==="Engine.Texture"&&d.row.reference>0;
 return <>
 <dialog ref={reportWindow} style={{maxWidth:"82vw",maxHeight:"75vh",overflow:"auto",background:"#17212e",color:"white"}} onCancel={e=>e.stopPropagation()}>
 <Button onClick={()=>reportWindow.current?.close()}>{tr("Close")}</Button>
 <h3>{tr("Blocked")} ({issues.length})</h3>
 {issues.map(([name,why],i)=><p key={i}><b>{name}</b><br/>{tr(why)}</p>)}
 <h3>{tr("Update files")} ({updates.length})</h3>
 {updates.map(path=><p key={path}>{path}</p>)}
 <h3>{tr("Kept local edits")} ({kept.length})</h3>
 {kept.map(path=><p key={path}>{path}</p>)}
 </dialog>
 {working&&<ImportLoader file={queueTitle||batchName} progress={progress} saving={saving}
  stop={queueTitle?()=>{stopQueue.current=true;setStopping(true)}:undefined} stopping={stopping}/>}<div className="sc-grid sc-catalog" inert={working}>
 <section><h4>{tr("Packages")}</h4>
 <input aria-label={tr("Search")} title={tr("Find package")} placeholder={tr("Search packages…")} value={filter} onChange={e=>find(e.target.value)}/>
 <div className="sc-tree">
 <Button title={tr("All packages")} onClick={()=>{find("");go(defaults)}}>{tr("All packages")} ({filter.trim()?shown+"/"+packs.length:packs.length})</Button>
 {filter.trim()&&!shown&&<p>{tr("No matching packages")}</p>}
 {groups.map(([f,rows])=>{
 const expanded=!!filter.trim()||q.folder===f;
 return <div key={f}><div style={{display:"flex",alignItems:"center"}}>{box(rows,tr("Select visible packages")+" · "+f)}<Button title={tr("Open or collapse the folder")} aria-expanded={expanded} onClick={()=>{find("");go({...defaults,folder:expanded?"":f})}}>{expanded?"▾":"▸"} <Folder/>{f} ({rows.length})</Button></div>
 {expanded&&rows.map(p=><div key={p.file} style={{display:"flex",paddingLeft:12,alignItems:"center"}}>{box([p],tr("Select package")+" · "+p.file)}<Button style={{minWidth:0,paddingLeft:4}} title={p.file+" · "+tr(p.status)} aria-pressed={p.file===q.file} onClick={()=>go({...defaults,folder:f,file:p.file})}><Box/>{p.file.split("/").pop()}{!p.direct&&!p.count?" !":""}</Button></div>)}</div>
 })}</div></section>
 <section>
 <div className="sc-actions"><Button aria-label={tr("Back")} disabled={!stack.length} onClick={()=>{next([...forward,q]);set(stack.at(-1)!);history(stack.slice(0,-1))}}><ArrowLeft/></Button>
 <Button aria-label={tr("Forward")} disabled={!forward.length} onClick={()=>{history([...stack,q]);set(forward.at(-1)!);next(forward.slice(0,-1))}}>→</Button>
 <Button aria-label={tr("Up")} onClick={()=>go({...defaults,folder:q.file?q.folder:""})}>↑</Button>
 <b>{q.file.replaceAll("/","  /  ")||q.folder||tr("All packages")}</b></div>
 <div className="sc-actions"><input aria-label={tr("Search")} title={tr("Find object")} placeholder={tr("Search objects…")} value={q.search} onChange={e=>change({search:e.target.value})}/>
 <select title={tr("Select a table or show errors")} aria-label={tr("View")} value={q.view} onChange={e=>change({view:e.target.value})}>{["objects","exports","imports","errors"].map(k=><option key={k} value={k}>{tr(k)}</option>)}</select></div>
 {error&&<p role="alert">{error}</p>}
 {pack||basket.size?<div className="sc-batch"><div style={{flexWrap:"wrap"}}>
 {pack&&<Button disabled={selecting||!refs.length} title={tr("Select package across all pages")} onClick={()=>{void pick([pack],true)}}>{tr("Select whole package")} ({refs.length})</Button>}
 <Button disabled={!checked.size||selecting} onClick={()=>{setBasket(new Map());mark(new Set());reportTo("");void request("startQueue",{id,rev,jobs:[]}).catch(e=>fail(String(e)))}}>{tr("Clear")}</Button>
 <select style={{width:"auto",maxWidth:"100%"}} aria-label={tr("Import mode")} title={tr("Import mode")+" · "+tr(importMode==="new"?"Skip existing assets":importMode==="update"?"Keep local changes":"Overwrite local files including dependencies? This cannot be undone.")} value={importMode} disabled={working||selecting} onChange={e=>setImportMode(e.target.value)}>
 <option value="new">{tr("New only")}</option><option value="update">{tr("Update changed")}</option><option value="overwrite">{tr("Overwrite files")}</option></select>
 <Button className="primary" disabled={!checked.size||selecting} onClick={batch} title={tr("Import ready objects?")}>{tr("Import selected")} ({checked.size} · {basket.size} {tr("pkg.")})</Button>
 </div><small>{/\.(usx|unr|ukx)$/i.test(pack?.file??"")||[...basket.keys()].some(k=>/\.(usx|unr|ukx)$/i.test(packs[k]?.file))?<ImportLod value={lodMode} change={changeLod}/>:tr("Click to preview, check to select")}</small></div>:<small>{tr("Choose a package to select objects")}</small>}
 <div className="sc-scroll" key={JSON.stringify([q.skip,q.file,q.search,q.view])}>
 <div className="sc-row sc-head"><b>{tr("Ref")}</b><b>{tr("Object")}</b><b>{tr("Class")}</b></div>
 {page?.rows.map(r=><div className="sc-choice" key={r.id}>
 {pack&&r.row.reference>0?<input type="checkbox" title={tr("Select object")} aria-label={tr("Select object")+" "+short(r)} disabled={selecting||working} checked={checked.has(r.id)} onChange={()=>toggle(r.id)}/>:<i/>}
 <Button title={tr("Preview")+" · "+r.row.path} className="sc-row" key={r.id} aria-pressed={q.index===r.id} onClick={()=>set({...q,index:r.id})}>
 <span title={problems.get(r.row.path)??r.local??tr("Not imported")}>{problems.has(r.row.path)?"! ":r.local?"\u2713 ":""}{r.row.reference}</span><span title={r.file+" · "+r.row.path}>{icon(r)} {short(r)}</span><span>{r.row.class.split(".").at(-1)}</span></Button></div>)}
 {page?.total===0&&<p>{tr(pack?.status)} · {tr("No matching records")}</p>}</div>
 {page&&page.total>80&&<div className="sc-actions"><Button disabled={!q.skip} onClick={()=>change({skip:q.skip-80})}>{tr("Previous")}</Button>
 {q.skip+1}–{q.skip+page.rows.length} / {page.total}
 <Button disabled={q.skip+80>=page.total} onClick={()=>change({skip:q.skip+80})}>{tr("Next")}</Button></div>}
 </section>
 <section className="sc-inspect">{d&&q.index===d.id?<><h4 title={d.row.path}>{short(d)}</h4>
 {d.row.kind==="sound"&&d.row.reference>0&&!d.row.issue?<SourceSound key={id+rev+"-"+d.id} name={short(d)??d.row.path} load={()=>request("sound",{id,rev,index:d.id,package:d.row.package})}/>:
 (d.row.kind==="mesh"||d.row.kind==="vertex"||d.row.class==="Engine.SkeletalMesh")&&d.row.reference>0&&packs[d.row.package]?.direct?<MeshPreview key={d.id+"-"+refresh} source={src} index={d.id} engine={engine} inspect={inspect}/>:
 texture&&!packs[d.row.package]?.direct?<RegistryTexture key={d.id+"-"+refresh} source={src} index={d.id}/>:
 texture&&packs[d.row.package]?.direct?<PackageTexture key={d.id+"-"+refresh} pick={{id,rev,package:d.row.package,ref:d.row.reference}}/>:
 d.row.reference>0&&(d.row.kind==="material"||["Engine.Cubemap","Fire.FireTexture","Fire.WetTexture"].includes(d.row.class))?<PackageMaterial key={d.id+"-"+refresh} source={src} index={d.id} engine={engine}/>:
 <div className="sc-preview">{icon(d)}<small>{packs[d.row.package]?.direct?tr("Package tables"):tr("Metadata only")}</small>
 {texture&&<p>{tr("Texture data missing")}</p>}</div>}
 <dl>
 {[[tr("Class"),d.row.class],...(texture&&d.surface?[[tr("Registry"),d.surface.format+" · "+d.surface.width+" × "+d.surface.height],[tr("Mip levels"),d.surface.levels]]:[]),[tr("Package"),d.file],[tr("Object"),d.row.path],[d.row.reference>0?tr("Export"):tr("Import"),d.row.reference]].map(([k,v])=><div key={k}><dt>{k}</dt><dd title={String(v)}>{v}</dd></div>)}
 </dl>
 {d.row.issue&&<p role="alert">{tr(d.row.issue)}</p>}
 </>:<p>{tr("Choose a row to preview")}</p>}</section>
 </div>
 <div className="sc-bar"><span role="status">{working?tr("Checking package…"):report||status(src)+" · "+tr(q.view)+" "+(page?.total??0)}</span>{!working&&(issues.length+kept.length+updates.length>0)&&<Button onClick={()=>reportWindow.current?.showModal()}>{tr("Import report")}</Button>}{!working&&scan}
 </div></>
}

function RegistryTexture({source,index}:{source:Source;index:number}){
 const [image,set]=useState("");
 const [error,fail]=useState("");
 useEffect(()=>{
  let live=true;
  const timer=setTimeout(()=>request<{png:string}>("materialPlan",{id:source.id,rev:source.rev,indices:[index],preview:true})
   .then(p=>{if(live)set(p.png)}).catch(e=>{if(live)fail(String(e))}),120);
  return ()=>{live=false;clearTimeout(timer)};
 },[index,source.id,source.rev]);
 return <div className="sc-preview">{image?<img alt={tr("Preview")} style={{maxWidth:"100%",maxHeight:"100%",objectFit:"contain"}} src={"data:image/png;base64,"+image}/>:error||tr("Loading\u2026")}</div>
}

type MeshData=Model&{vertexFrames?:number;lodCount?:number;issue:string;warnings:number[];materials:Material[]};
function MeshPreview({source,index,engine,inspect}:{source:Source;index:number;engine?:Engine;inspect:ImportProps["inspect"]}){
 const [data,set]=useState<MeshData>();
 const [message,status]=useState("Loading…");
 const box=useRef<HTMLDivElement>(null);
 useEffect(()=>{
  let live=true;
  const timer=setTimeout(()=>request<MeshData>("materialPlan",{id:source.id,rev:source.rev,indices:[index],preview:true})
   .then(value=>{if(live)set(value)}).catch(e=>{if(live)status(String(e))}),180);
  return ()=>{live=false;clearTimeout(timer)};
 },[source.id,source.rev,index]);
 useLayoutEffect(()=>{
  const canvas=document.querySelector<HTMLCanvasElement>("#viewport");
  if(!data||!engine||!box.current||!canvas?.parentElement)return;
  const parent=canvas.parentElement,marker=document.createComment("viewport");
  parent.insertBefore(marker,canvas);
  box.current.appendChild(canvas);
  const visibility=canvas.style.visibility;
  canvas.style.visibility="visible";
  inspect({id:data.id,slots:bindings(data,data.materials)});
  let attempts=0;
  const timer=setInterval(()=>{
   const code=engine.preview_status();
   if((code===0||code===1)&&++attempts<150)return;
   clearInterval(timer);
   status(code===2?"":code===4?"Missing UV1, showing UV0":code===5?"Limited projection":"GLB preview failed");
  },100);
  return ()=>{clearInterval(timer);marker.replaceWith(canvas);canvas.style.visibility=visibility;inspect(undefined)};
 },[data,engine,inspect]);
 return <>
  <div className="sc-preview" style={{position:"relative",overflow:"hidden"}} title={tr("Drag to orbit · Scroll to zoom")}>
   <div ref={box} style={{position:"absolute",inset:0}}/>
   {message&&<small style={{position:"relative",zIndex:1,pointerEvents:"none"}}>{tr(message)}</small>}
  </div>
  {data&&<div style={{fontSize:12,lineHeight:1.5}}>
   {data.vertexFrames&&<div>{tr("Vertex animation")} · {tr("Frames")} {data.vertexFrames}</div>}
   {data.bones?.length?<div>{tr("Bones")} · {data.bones.length} · LOD {data.lodCount}<br/>{tr("Bind pose only")}</div>:null}
   <div>{tr("Vertices")} {data.vertices} · {tr("Triangles")} {data.triangles}</div>
   <div title={data.slot_numbers?.join(", ")}>{tr("Mesh sections")} {data.sections} · {tr("Bound slots")} {data.slots?.filter(Boolean).length}/{data.sections}</div>
   {data.issue&&<div role="alert" title={data.issue}>{tr("Neutral material")} · {tr("Unresolved surfaces")}</div>}
   {data.warnings.some(Boolean)&&<div role="alert" title={tr("Mesh checks")}>{tr("Mesh checks")} {data.warnings.join(" / ")}</div>}
  </div>}
 </>;
}
