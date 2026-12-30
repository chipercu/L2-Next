import {materialLinks} from "./materialLinks";
import {useEffect,useRef,useState} from "react";
import {createPortal} from "react-dom";
import {Button} from "./button";
import {tr} from "./locale.ts";
import {request} from "./sources";
import {textureUrl,parseLibrary,type Texture,type Material,type Library,type Graph,type Fields} from "./api";
import {connect,properties,previewLimitation} from "./materialFields";
import {Sample,type Engine} from "./surface";
export function NewMaterial({library,folder,close,created,base,texture}:{texture?:Texture;base?:Material;library:Library;folder:string;close:()=>void;created:(l:Library,m:Material)=>void}){
 const dialog=useRef<HTMLDialogElement>(null);
 const [name,set]=useState(base?base.name+"_copy":texture?.name??"");
 const [kind,choose]=useState(base?.graph.class??"Engine.Shader");
 const [from,selectBase]=useState(base?.id??"");
 const [issue,fail]=useState("");
 const [busy,wait]=useState(false);
 useEffect(()=>{dialog.current?.showModal()},[]);
 return <dialog className="ue-new" ref={dialog} onCancel={e=>{e.preventDefault();if(!busy)close()}}>
 <form onSubmit={async e=>{
  e.preventDefault();wait(true);
  try{
   const result=await request<{library:Library;id:string}>("newMaterial",{name,folder,class:kind,texture:texture?.id,base:from,digest:library.materials?.find(m=>m.id===from)?.digest});
   const l=parseLibrary(result.library);
   created(l,l.materials!.find(m=>m.id===result.id)!);
  }catch(e){fail(String(e));wait(false)}
 }}>
 <strong>{tr("New material")}</strong><small>{folder}</small>
 <label>{tr("Name")}<input autoFocus required maxLength={80} value={name} onChange={e=>set(e.target.value)}/></label>
 <label>{tr("Based on")}{texture?<span>{texture.path}</span>:<select value={from} onChange={e=>{selectBase(e.target.value);const src=library.materials?.find(m=>m.id===e.target.value);if(src)choose(src.graph.class)}}>
 <option value="">{tr("None")}</option>{library.materials?.map(m=><option key={m.id} value={m.id}>{m.path}</option>)}</select>}</label>
 <label>{tr("Class")}<select disabled={!!from||!!texture} value={kind} onChange={e=>choose(e.target.value)}>
 {Object.keys(library.materialSchema??{}).map(k=><option key={k}>{k}</option>)}</select></label>
 <span role="alert">{issue}</span>
 <div className="sc-actions"><Button type="button" disabled={busy} onClick={close}>{tr("Cancel")}</Button>
 <Button className="primary" disabled={busy||!name.trim()} type="submit">{tr("Create material")}</Button></div>
 </form></dialog>
}

const options:Record<string,string[]>={
 OutputBlending:["OB_Normal","OB_Masked","OB_Modulate","OB_Translucent","OB_Invisible","OB_Brighten","OB_Darken"],
 CombineOperation:["Material1","Material2","Multiply","Add","Subtract","AlphaBlend","AddMask","Mask"],
 AlphaOperation:["Mask","Multiply","Add","Material1","Material2"],
 TexRotationType:["Fixed","Rotate","Oscillate"],
 ColorFadeType:["Linear","Sinusoidal"]
};
export function MaterialDocument({engine,material,active,images,saved,dirty,saving,inspector,library,removed,open}:{
 engine?:Engine;material:Material;active:boolean;images:Texture[];saved:(l:Library)=>void;dirty:Set<string>;saving:Set<string>;
 inspector:HTMLElement|null;library:Library;removed:()=>void;open:(m:Material)=>void
}){
 const {id,graph,digest}=material;
 const [page,setPage]=useState(0);
 const [draft,set]=useState<Graph>();
 const [error,fail]=useState("");
 const [busy,wait]=useState(false);
 const [filter,search]=useState("");
 const [slot,pick]=useState("");
 const base=useRef(digest);
 const [copy,duplicate]=useState(false);
 const past=useRef<(Graph|undefined)[]>([]),future=useRef<(Graph|undefined)[]>([]);
 function move(back:boolean){
   const [src,dst]=back?[past.current,future.current]:[future.current,past.current];
   if(!src.length||busy)return;
   dst.push(draft);const next=src.pop();set(next);fail("");
   if(next)dirty.add(id);else dirty.delete(id);
 }

 const g=draft??graph;
 const schema=library.materialSchema?.[g.class]??{};
 const fields=properties(g,schema);
 const mats=library.materials??[];
 const tex=(key:string)=>images.find(t=>t.id===key);
 const image=tex(g.texture);
 const src=image?textureUrl(image):g.texture?"/assets/textures/"+g.texture+".png":"";
 useEffect(()=>{
   if(!draft)return;
   const prevent=(e:BeforeUnloadEvent)=>{e.preventDefault();e.returnValue=true};
   window.addEventListener("beforeunload",prevent);
   return ()=>window.removeEventListener("beforeunload",prevent);
 },[draft]);
 const links=materialLinks(id,g,mats);
 const sources=JSON.stringify(mats.filter(m=>m.id===id||links.users.has(m.id)).map(m=>m.graph.source));
 const [uses,setUses]=useState<[string,number][]>([]);
 useEffect(()=>{
 if(!active)return;
 let live=true;
 request<[string,number][]>("surfaceUsers",{sources:JSON.parse(sources)}).then(rows=>{if(live)setUses(rows)}).catch(e=>{if(live)fail(String(e))});
 return ()=>{live=false}
 },[active,sources,library.models]);
 if(!active)return null;
 function reset(){past.current=[];future.current=[];set(undefined);dirty.delete(id);fail("")}
 function change(k:string,v:Fields[string]){
   if(!draft)base.current=digest;
   past.current.push(draft);if(past.current.length>100)past.current.shift();future.current=[];
   dirty.add(id);fail("");set(connect(g,{...fields,[k]:v},images,mats));
 }
 async function apply(deleting=false){
   if(busy||(!draft&&!deleting))return;
   if(deleting&&!confirm(tr("Delete material?")+" "+material.name))return;
   wait(true);saving.add(id);fail("");
   try{
     if(deleting){
       const r=await request<{library:Library}>("deleteMaterial",{id,digest});
       saved(parseLibrary(r.library));removed();
     }else{
       const {texture,mode,twoSided,alphaRef,program}=g;
       const next=await request<Library>("saveMaterial",{id,digest:base.current,changes:{texture,mode,twoSided,alphaRef:mode==="mask"?alphaRef??128:undefined,fields,program}});
       saved(parseLibrary(next));reset();
     }
   }catch(e){fail(String(e))}
   finally{wait(false);saving.delete(id)}
 }
 function input(k:string,v:Fields[string]){
  if(typeof v==="boolean")return <input type="checkbox" checked={v} onChange={e=>change(k,e.target.checked)}/>;
  if(typeof v==="number"){
   const names=k==="TriggerAction"?[tr("Ignore event"),tr("Reset time"),tr("Toggle pause"),tr("Stop playback")]:k==="EnvMapType"?[tr("World space"),tr("Camera space")]:k==="UClampMode"||k==="VClampMode"?[tr("Repeat texture"),tr("Clamp to edge")]:k==="SourceChannel"?["UV0","UV1"]:options[k];
   if(names)return <select value={v} onChange={e=>change(k,Number(e.target.value))}>
   {!names[v]&&<option value={v}>{v}</option>}{names.map((s,i)=><option key={i} value={i}>{s}</option>)}</select>;
   return <input key={k+String(digest)} type="number" step="any" value={v} onBlur={e=>{if(!Number.isFinite(e.target.valueAsNumber))e.target.value=String(v)}}
    onChange={e=>{if(Number.isFinite(e.target.valueAsNumber))change(k,e.target.valueAsNumber)}}/>;
  }
  if(v.startsWith("#"))return <input type="color" value={v} onChange={e=>change(k,e.target.value)}/>;
  return <select value={v} onChange={e=>change(k,e.target.value)}>
   <option value="">{tr("None")}</option>
   <optgroup label={tr("Textures")}>{images.map(t=><option disabled={!t.digest} key={t.id} value={t.id}>{t.path.slice(9)}</option>)}</optgroup>
   <optgroup label={tr("Materials")}>{mats.filter(m=>m.id!==id).map(m=><option key={m.id} value={m.id}>{m.name}</option>)}</optgroup>
  </select>
 }
 const entries=Object.entries(fields);
 const refs=entries.filter(([k,v])=>schema[k]===""&&v);
 return <>
 {copy&&<NewMaterial base={material} library={library} folder={material.path.slice(0,material.path.lastIndexOf("/"))} close={()=>duplicate(false)} created={(l,m)=>{saved(l);duplicate(false);open(m)}}/>}
 <div className="mat-document">
 <Sample channel={slot} engine={engine} graph={g} src={src} fields={fields} materials={mats} images={images}/>
 </div>
 {inspector&&createPortal(<>
  <div className="ue-title"><strong>{material.name}{draft?" *":""}</strong>
   <div><Button disabled={busy||!draft} onClick={()=>apply()} className="primary">{tr("Save material")}</Button>
   <Button disabled={busy||!draft} onClick={reset}>{tr("Cancel")}</Button>
   <Button data-history="undo" disabled={busy||!past.current.length} onClick={()=>move(true)}>{tr("Undo")}</Button>
   <Button data-history="redo" disabled={busy||!future.current.length} onClick={()=>move(false)}>{tr("Redo")}</Button>
   <Button disabled={busy||!!draft} onClick={()=>duplicate(true)}>{tr("Duplicate material")}</Button>
   <Button disabled={busy} onClick={()=>apply(true)}>{tr("Delete")}</Button></div>
   {error&&<small role="alert">{error}</small>}
  </div>
  <div className="mesh-tabs">{["Material","Dependencies","Used by"].map((title,i)=><button key={i} title={tr(title)} aria-pressed={page===i} onClick={()=>setPage(i)}>{tr(title)}</button>)}</div>
  {page===1&&<details open style={{maxHeight:165,overflow:"auto",flexShrink:0}}><summary>{tr("Dependencies")} ({links.inputs.size})</summary>
  {Array.from(links.inputs,key=>{
    const m=mats.find(m=>m.id===key);
    return m?<Button key={key} title={m.path} onClick={()=>open(m)}>{m.name}</Button>:<div key={key}>{tex(key)?.path??key}</div>
  })}
  </details>}
  {page===2&&<details open style={{maxHeight:165,overflow:"auto",flexShrink:0}}><summary>{tr("Used by")}</summary>
  {mats.filter(m=>links.users.has(m.id)).map(m=><Button key={m.id} title={m.path} onClick={()=>open(m)}>{m.name}</Button>)}
  {uses.map(([path,slot],i)=><div key={path+i}>{path} / {tr("Slot")} {slot}</div>)}
  </details>}
  {page===0&&<><b>{tr("Material tree")}</b>
  <div className="ue-tree">
   <Button aria-pressed={!slot} onClick={()=>{pick("");search("")}}>
   {src&&<img src={src} alt=""/>}<span><b>{g.class}</b>{material.name}</span></Button>
   {mats.find(m=>m.id===fields[slot])&&<Button onClick={()=>open(mats.find(m=>m.id===fields[slot])!)}>{tr("Edit nested material")}</Button>}
   {refs.map(([k,v])=>{
    const child=mats.find(m=>m.id===v);
    const map=tex(child?.graph.texture??String(v));
    return <Button key={k} aria-pressed={slot===k} onClick={()=>{pick(k);search("");requestAnimationFrame(()=>document.getElementById("ue-"+k)?.scrollIntoView({block:"nearest"}))}} onDoubleClick={()=>child&&open(child)}>
    {map&&<img src={textureUrl(map)} alt=""/>}<span><b>{k}</b>{child?.name??map?.name??v}</span></Button>
   })}
  </div>
  <input type="search" placeholder={tr("Search properties")} aria-label={tr("Search properties")} value={filter} onChange={e=>search(e.target.value)}/>
  <fieldset disabled={busy} className="ue-fields">
   {entries.filter(([k])=>k.toLowerCase().includes(filter.toLowerCase())).map(([k,v])=>
    <label key={k} id={"ue-"+k} title={[k,tr(previewLimitation(k))].filter(Boolean).join(" - ")} className={slot===k?"selected":""}
     onDragOver={e=>{if(schema[k]==="")e.preventDefault()}} onDrop={e=>{
      e.preventDefault();const key=e.dataTransfer.getData("application/x-l2-texture");
      if(!busy&&schema[k]===""&&tex(key))change(k,key);
     }}>
     <span>{previewLimitation(k)&&<strong style={{color:"#ffc492"}} aria-label={tr(previewLimitation(k))}>! </strong>}{k}</span>{input(k,v)}
    </label>)}
  </fieldset></>}
 </>,inspector)}
 </>
}

