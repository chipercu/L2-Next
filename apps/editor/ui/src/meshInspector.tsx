import {type Avatar} from "./character";
import {JointOverlay,type Orbit} from "./jointOverlay";
import {useRef,useEffect,useState,type ComponentProps} from "react";
import {MotionPanel} from "./motion";
import {MaterialTile} from "./panels";
import {type Model,type Asset,type Library,textureUrl,parseLibrary} from "./api";
import {request} from "./sources";
import {tr} from "./locale.ts";
type Props=Pick<ComponentProps<typeof MaterialTile>,"engine"|"images">&{
 bone:number;pickBone:(n:number)=>void;sampleControls?:import("react").ReactNode;autoLod:boolean;toggleLod:(on:boolean)=>void;model:Model;base:Model;library:Library;setLevel:(id:string)=>void;setLibrary:(lib:Library)=>void;
 socketIndex:number;pickSocket:(i:number)=>void; dirty:boolean;editSettings:(settings:Model["settings"])=>void;assigning:boolean;saveSlot:(id:string,n:number)=>void;open:(asset:Asset)=>void;
};
export function MeshInspector({bone,pickBone,sampleControls,socketIndex,pickSocket,autoLod,toggleLod,model,base,library,engine,images,setLevel,setLibrary,saveSlot,assigning,editSettings,dirty,open}:Props){
 const [percent,ratio]=useState(50),[busy,work]=useState(false),[error,fail]=useState(""),[over,hover]=useState(-1);
 const [tab,selectTab]=useState(0);
 const materials=library.materials??[];
 const levels=[base,...(base.lods??[]).map(id=>library.models.find(m=>m.id===id)!).filter(Boolean)];
 const last=levels.at(-1)!;
 const mime="application/x-l2-material",tex="application/x-l2-texture";
 async function change(action:string,target=""){
  work(true);fail("");
  try{
   const r=await request<{library:Library;id:string}>("meshLod",{model:base.id,action,target,percent,previous:base.lods??[]});
   setLibrary(parseLibrary(r.library));setLevel(r.id);
  }catch(e){fail(tr(e instanceof Error?e.message:String(e)))}finally{work(false)}
 }
 return <div style={{padding:"6px 10px",display:"grid",gridTemplateColumns:"minmax(0,1fr)",gap:6,fontSize:12,flexShrink:0}}>

 <div className="mesh-tabs" data-active={tab}>
 {[label("Модель","Model"),tr("Materials"),...(base.bones?.length?[tr("Skeleton"),label("Сокеты","Sockets")]:["LOD"])].map((text,i)=>
 <button key={i} title={text} aria-pressed={tab===i} onClick={()=>selectTab(i)}>{text}</button>)}</div>
 {base.bones?.length?<>
 {tab===0&&<> <b>{tr("Detail levels")}</b>
 {[base.id,...(base.settings.skeletal_lods??[])].map((id,i)=>{
 const m=library.models.find(t=>t.id===id);
 return <button key={id} title={m?.path??id} disabled={!m} aria-pressed={model.id===id} onClick={()=>setLevel(id)}>{model.id===id?"✓ ":""}{tr("Original")} LOD {i} · {m?m.triangles:tr("Unavailable")}</button>
 })}
 </>}

 {tab===3&&<Sockets {...{socketIndex,pickSocket}} key={"sockets:"+base.id} base={base} editSettings={editSettings} assigning={assigning}/>}
 {tab===2&&<details open><summary>{tr("Bones")} · {base.bones.length}</summary>
 <div className="bone-list">{base.bones.map((name,i)=><button key={i} title={label("Показать кость","Locate bone")+" · "+name} aria-pressed={bone===i} onClick={()=>pickBone(bone===i?-1:i)}>{i} · {name}</button>)}</div></details>}</>:<>
 {tab===0&&<MeshProperties engine={engine} active={base.id===model.id} key={base.id} base={base} editSettings={editSettings} assigning={assigning}/>}
 {tab===2&&<><b>{tr("Detail levels")}</b>
 <label title={tr("Set and save a distance first")}><input type="checkbox" checked={autoLod} disabled={!base.settings.distances.some((d,i)=>d!==null&&(base.settings.original[i]||base.lods?.[i]))} onChange={e=>toggleLod(e.target.checked)}/> {tr("Auto LOD preview")}</label>
 {base.settings.original.map((id,i)=>{
 if(!id)return null;
 const level=library.models.find(m=>m.id===id);
 return <button key={i} disabled={!level} title={level?.path??id} aria-pressed={model.id===id} onClick={()=>setLevel(id)}>{tr("Original")} LOD {i+1} · {level?level.name+" · "+level.triangles:tr("Unavailable")}</button>
 })}
 {levels.map((m,i)=><button key={m.id} title={m.path} aria-pressed={m.id===model.id} style={{textAlign:"left",background:m.id===model.id?"#176a68":undefined}} onClick={()=>setLevel(m.id)}>
 LOD {i} · {m.vertices} {tr("vertices")} · {m.triangles} {tr("triangles")}</button>)}
 <label title={tr("Percentage of base triangles")}>{tr("Triangle budget")} {percent}% <input style={{width:"100%"}} type="range" min={5} max={95} step={5} value={percent} onChange={e=>ratio(+e.target.value)}/></label>
 <button title={tr("Keep original and create a reduced GLB")} disabled={busy||assigning||dirty} onClick={()=>change("generate")}>{busy?tr("Loading…"):tr("Generate LOD")}</button>
 <select title={tr("Link a model with fewer triangles")} value="" disabled={busy||assigning||dirty} onChange={e=>void change("link",e.target.value)}>
 <option value="" disabled>{tr("Link existing LOD")}</option>
 {(library.choices??[]).filter(m=>m.triangles<last.triangles).map(m=><option key={m.id} value={m.id}>{m.name} · {m.triangles}</option>)}</select>
 {model!==base&&base.lods?.includes(model.id)&&<button disabled={busy||assigning||dirty} title={tr("Keep model in library")} onClick={()=>change("unlink",model.id)}>{tr("Unlink LOD")}</button>}
 </>}</>}
 {error&&<div role="alert" style={{color:"#ff977f"}}>{error}</div>}
 {tab===1&&<>
 {sampleControls}
 <b>{tr(base.bones?.length?"Model defaults":"Materials")}</b><small>{tr("Drop a material or texture and save the model")}</small>
 {Array.from(new Set(model.slot_numbers)).map(n=>{
  const graph=model.slots?.[model.slot_numbers!.indexOf(n)];
  const item=materials.find(m=>m.graph.source===graph?.source);
  const image=images.find(t=>t.id===graph?.texture);
  const target=item??image;
  return <div key={n} data-slot={n} style={{display:"grid",gridTemplateColumns:"58px minmax(0,1fr)",gap:8,alignItems:"center",padding:4,border:"1px solid "+(over===n?"#17e5c8":"#314054"),borderRadius:5}}
   onDragOver={e=>{if(!assigning&&e.dataTransfer.types.some(t=>t===mime||t===tex)){e.preventDefault();hover(n)}}}
   onDragLeave={()=>hover(-1)}
   onDrop={e=>{e.preventDefault();hover(-1);const id=e.dataTransfer.getData(mime)||e.dataTransfer.getData(tex);if(materials.some(m=>m.id===id)||images.some(t=>t.id===id&&t.digest))saveSlot(id,n)}}>
   <button className="mesh-tile" title={target?.path??tr("Neutral material")} onClick={()=>target&&open(target)}>
    {item?<MaterialTile {...{engine,images,materials,item}}/>:image?<img src={textureUrl(image)} alt={image.name}/>:graph?.texture?<img src={"/assets/textures/"+encodeURIComponent(graph.texture)+".png"} alt={graph.object}/>:"—"}
   </button>
   <div style={{overflowWrap:"anywhere"}}><small>{tr("Slot")} {n} · {graph?tr(graph.class==="Engine.Texture"?"Texture":"Material"):tr("None")}</small>
   {!!base.bones?.length&&<><br/><small>{model.source_materials?.[n]?tr("Source material")+" · "+model.source_materials[n]:tr("No source material")}</small>
   {model.assignments?.[n]&&<><br/><small>{tr("Model override")}</small></>}</>}<br/>{target?.name??graph?.object??tr("Neutral material")}
   {graph&&<button disabled={assigning} title={label("Убрать материал из слота","Clear slot")} onClick={()=>saveSlot("none",n)}>×</button>}
   {model.assignments?.[n]&&<button disabled={assigning} title={tr("Restore slot")} onClick={()=>saveSlot("",n)}>↶</button>}</div>
  </div>
 })}
 </>}
 <style>{".mesh-tile{width:58px;height:58px;padding:1px;overflow:hidden}.mesh-tile img{width:100%;height:100%;object-fit:contain}.mesh-tile svg{display:none}"}</style>
 </div>
}

function MeshProperties({base,editSettings,assigning,engine,active}:Pick<Props,"base"|"editSettings"|"assigning"|"engine">&{active:boolean}){
 const p=base.settings;
 const [show,toggle]=useState(false);
 useEffect(()=>{
 engine?.show_collision(active&&show?["none","bounds","triangles","original"].indexOf(p.collision):0,new Float32Array(p.collision==="original"?p.hull.flat(2):[]));
 return ()=>engine?.show_collision(0,new Float32Array());
 },[engine,show,active,p.collision,p.hull]);
 const update=(change:Partial<Model["settings"]>)=>editSettings({...p,...change});
 return <details open><summary title={base.path}>{tr("Model settings")}</summary>
 <fieldset disabled={assigning} style={{display:"grid",minWidth:0,margin:0,padding:4,gap:6,border:0}}>
 <label title={tr("Collision shape")}>{tr("Collision shape")} <select value={p.collision} onChange={e=>update({collision:e.target.value as typeof p.collision})}>
 {(["none","bounds","triangles"] as const).map((v,i)=><option key={v} value={v}>{tr(["Disabled","Bounding box","Mesh triangles"][i])}</option>)}{p.hull.length>0&&<option value="original">{tr("Original")} USX · {p.hull.length}</option>}</select></label>
 <label title={tr("Base mesh only")}><input type="checkbox" disabled={!active||p.collision==="none"} checked={active&&show&&p.collision!=="none"} onChange={e=>toggle(e.target.checked)}/> {tr("Show collision")}</label>
 {p.distances.map((v,i)=><label key={i} title={tr("LOD range")} style={{display:"flex",gap:6}}>LOD {i+1} · {tr("Distance")}<input type="number" min="0" step="any" style={{minWidth:0,width:90}} value={v??""} placeholder={String(p.numbers["LodRange0"+(i+1)]??"—")} onChange={e=>update({distances:p.distances.map((x,j)=>i===j?e.target.value===""?null:+e.target.value:x)})}/></label>)}
 <details><summary>{tr("Mesh flags")}</summary>
 <small>{tr("Saved as resource settings")}</small>
 {Object.entries({bStaticMeshLod:"Enable source LOD",bStaticMeshLodBlend:"LOD blending",UseSimpleBoxCollision:"Box queries",UseSimpleLineCollision:"Line queries",UseSimpleKarmaCollision:"Karma queries",UseVertexColor:"Vertex colors",bMakeTwoSideMesh:"Double sided",bSwayObject:"Sway",bUseBillBoard:"Billboard"}).map(([key,label])=>
 <label key={key} title={key} style={{display:"grid",gridTemplateColumns:"1fr auto",alignItems:"center",marginTop:5}}>{tr(label)}
 <select value={String(p.overrides[key]??"")} onChange={e=>{const overrides={...p.overrides};if(e.target.value==="")delete overrides[key];else overrides[key]=e.target.value==="true";update({overrides})}}>
 <option value="">{tr("Source value")} · {p.flags[key]===undefined?"—":tr(p.flags[key]?"On":"Off")}</option>
 <option value="true">{tr("On")}</option><option value="false">{tr("Off")}</option>
 </select></label>)}</details>
 <details><summary>{tr("Source properties")}</summary>{Object.entries({...p.flags,...p.numbers}).map(([k,v])=><div key={k}>{k} · {String(v)}</div>)}</details>
 </fieldset></details>
}

function Sockets({base,editSettings,assigning,socketIndex,pickSocket}:Pick<Props,"socketIndex"|"pickSocket"|"base"|"editSettings"|"assigning">){
 const items=base.settings.sockets??[];
 function change(sockets:typeof items){editSettings({...base.settings,sockets})}
 return <fieldset disabled={assigning} style={{padding:5,minWidth:0,display:"grid",gap:5}}>
 <legend>{tr("Sockets")} · {items.length}</legend>
 {items.map((item,i)=>{
  const update=(patch:Partial<typeof item>)=>change(items.map((v,j)=>j===i?{...v,...patch}:v));
  return <div key={i} style={{display:"grid",gap:4,minWidth:0}}>
   <div style={{display:"flex"}}><button title={tr("Move")+" · "+item.name} aria-pressed={socketIndex===i} onClick={()=>pickSocket(i)}>{socketIndex===i?"◉":"◎"}</button><input onFocus={()=>pickSocket(i)} style={{minWidth:0,flex:1}} title={tr("Socket name")} value={item.name} onChange={e=>update({name:e.target.value})}/><button title={tr("Remove socket")} onClick={()=>{pickSocket(-1);change(items.filter((_,j)=>i!==j))}}>×</button></div>
   <select title={tr("Attachment parent")} style={{maxWidth:"100%"}} value={item.bone??""} onChange={e=>update({bone:e.target.value||null})}>
   <option value="">{tr("Model origin")}</option>
   {base.bones?.map((bone,n)=><option value={bone} key={n}>{bone}</option>)}</select>
   {(["position","rotation","scale"] as const).map((k,n)=><div key={k}>{tr(["Local XYZ","Rotation XYZ (degrees)","Scale XYZ"][n])}
    <div style={{display:"flex"}}>{item[k].map((v,j)=><input type="number" key={j} title={"XYZ"[j]} style={{width:"33%",minWidth:0}} step="any" value={Number.isFinite(v)?v:""} onChange={e=>update({[k]:item[k].map((x,a)=>a===j?e.target.valueAsNumber:x)})}/>)}</div></div>)}
  </div>
 })}
 <button onClick={()=>{pickSocket(items.length);change([...items,{name:"Socket_"+(items.length+1),bone:null,position:[0,0,0],rotation:[0,0,0],scale:[1,1,1]}])}}>{tr("Add socket")}</button>
 </fieldset>
}

const label=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
export function ModelView({readonly,avatar,model,engine,library,bone,pickBone,camera,bonesMode,setBonesMode}:Pick<Props,"model"|"base"|"engine"|"library"|"bone"|"pickBone">&{readonly?:boolean;avatar?:Avatar;camera:Orbit;bonesMode:number;setBonesMode:(n:number)=>void}){
 useEffect(()=>{
   engine?.hide_geometry(bonesMode===2);
   return ()=>engine?.hide_geometry(false);
 },[engine,bonesMode]);
 const rig=useRef<import('./jointOverlay').RigControl>({});
 const mesh=bonesMode!==2,bones=bonesMode!==0;
 return <>
 <div className="model-switches">
 <button title={label("Показать или скрыть модель","Toggle model")} aria-pressed={mesh} onClick={()=>setBonesMode(mesh?2:1)}>{label("Модель","Model")}</button>
 <button title={label("Показать или скрыть скелет","Toggle skeleton")} aria-pressed={bones} onClick={()=>{if(bones)pickBone(-1);setBonesMode(bones?0:1)}}>{tr("Skeleton")}</button>
 </div>
 {bones&&<JointOverlay key={"rig:"+model.id} {...{camera,engine,model,bone,rig}}/>}
 <MotionPanel readonly={readonly} avatar={avatar} sounds={library.sounds??[]} rig={rig} pickBone={i=>{pickBone(i);if(i>=0&&!bones)setBonesMode(1)}} key={"player:"+model.id} id={model.id} engine={engine} revision={library.materials}/>
 </>
}

export function PreviewStyles(){
 return <style>{`
.surface:has(.model-save)::before{content:"";position:absolute;inset:0;z-index:1;pointer-events:none;background:radial-gradient(ellipse at center,transparent 48%,#060c193d 100%),linear-gradient(#7499cd25,transparent 35%)}
.surface .joint-overlay{z-index:2}
.surface .motion-panel,.surface .bind-label,.surface .model-save,.surface .model-switches{position:absolute;z-index:4;display:flex;align-items:center;gap:5px;font-size:12px}
.model-switches{top:10px;left:93px}
.model-save{right:12px;top:46px;max-width:70%}
.model-save [role=alert]{background:#28171c;color:#ffb5ab}
.motion-panel,.bind-label{bottom:12px;left:50%;transform:translateX(-50%);background:#101824f5;border:1px solid #35465c;border-radius:7px;padding:7px;flex-wrap:wrap;max-width:96%;width:max-content;justify-content:center}
.motion-panel:has(input){width:min(900px,96%)}
.motion-panel input{flex:1 1 140px;min-width:90px;accent-color:#28e2c5}
.motion-panel select:first-of-type{width:min(235px,45%);min-width:0}
.motion-panel output{font-variant-numeric:tabular-nums;text-align:center;min-width:118px}
.motion-panel button,.model-switches button,.motion-panel select{height:28px;background:#192536;color:#e6effc;border:1px solid #36475b;border-radius:4px;padding:0 8px}
.motion-panel button:hover,.model-switches button:hover{border-color:#2ce8cc}
.model-switches button[aria-pressed=true]{background:#113d3c;color:#36f2d1;border-color:#229889}
.surface:has(.motion-panel,.bind-label) .preview-status{bottom:auto;top:48px}
.bone-list{display:grid;gap:2px}.bone-list button{text-align:left}.bone-list button[aria-pressed=true]{background:#ffbd42;color:#101721}.mesh-tabs{display:flex;flex-wrap:wrap;border-bottom:1px solid #344255;margin-bottom:6px}
.mesh-tabs button{flex:auto;padding:8px 5px;background:transparent;border:0;border-radius:0;color:#b6c5d8}
.mesh-tabs button[aria-pressed=true]{border-bottom:2px solid #2ae5ca;color:#2ae5ca}
.inspector:has(.mesh-tabs[data-active]:not([data-active="0"]))>details,.inspector:has(.mesh-tabs[data-active]:not([data-active="0"]))>.empty,.inspector:has(.mesh-tabs[data-active]:not([data-active="0"])) .properties-header .search{display:none}
`}</style>
}
