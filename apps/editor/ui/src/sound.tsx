import {useRef} from "react";
import type {Sound,SoundSettings} from "./api";
import {useState,useEffect} from "react";
import {Volume2} from "lucide-react";
import {tr} from "./locale.ts";

export function SoundPlayer({src,name}:{src:string;name:string}){
 const [loop,repeat]=useState(false),[error,fail]=useState(false);
 return <div style={{display:"grid",gap:12,padding:14,width:"100%",maxWidth:480,boxSizing:"border-box",margin:"auto",minWidth:0}}>
 <Volume2 size={36} color="#17e5c8"/>
 <strong style={{overflowWrap:"anywhere"}}>{name}</strong>
 <audio src={src} controls preload="metadata" loop={loop} title={tr("Listen to recording")} style={{width:"100%",minWidth:0}} onError={()=>fail(true)}/>
 <label title={tr("Repeat playback")}><input type="checkbox" checked={loop} onChange={e=>repeat(e.target.checked)}/> {tr("Repeat playback")}</label>
 {error&&<span role="alert">{tr("Cannot play recording")}</span>}
 </div>
}

export function SourceSound({load,name}:{load:()=>Promise<{data:string;mime:string}>;name:string}){
 const [src,set]=useState(""),[error,fail]=useState("");
 useEffect(()=>{
 let live=true,url="";
 const timer=setTimeout(()=>load().then(({data,mime})=>{
 if(!live)return;
 const bytes=Uint8Array.from(atob(data),c=>c.charCodeAt(0));
 url=URL.createObjectURL(new Blob([bytes],{type:mime}));set(url);
 }).catch(e=>{if(live)fail(String(e))}),160);
 return ()=>{live=false;clearTimeout(timer);if(url)URL.revokeObjectURL(url)};
 },[]);
 return src?<SoundPlayer src={src} name={name}/>:<p>{error||tr("Loading…")}</p>
}

export function SoundEditor({sound,save,changes}:{changes:React.MutableRefObject<{dirty:boolean;busy:boolean}>;sound:Sound;save:(s:SoundSettings)=>Promise<void>}){
 const [p,set]=useState(sound.settings),[msg,status]=useState(""),[busy,wait]=useState(false);
 useEffect(()=>{
   changes.current={dirty:JSON.stringify(p)!==JSON.stringify(sound.settings),busy};
   return ()=>{changes.current={dirty:false,busy:false}};
 },[changes,p,sound.settings,busy]);
 const [distance,move]=useState(1),[pan,turn]=useState(0);
 const audio=useRef<HTMLAudioElement>(null);
 const graph=useRef<{ctx:AudioContext;gain:GainNode;pos:PannerNode;spatial:boolean}|null>(null);
 const invalid=p.near>=p.far||p.near<0.1||p.far>10000;
 const apply=()=>{
   const el=audio.current;
   if(el){el.preservesPitch=false;el.playbackRate=p.pitch}
   const g=graph.current;if(!g)return;
   if(g.spatial!==p.spatial){g.gain.disconnect();g.gain.connect(p.spatial?g.pos:g.ctx.destination);g.spatial=p.spatial}
   g.gain.gain.value=p.volume;
   const angle=pan*Math.PI/180,r=p.spatial?distance:0;
   g.pos.positionX.value=r*Math.sin(angle);g.pos.positionZ.value=-r*Math.cos(angle);
   g.pos.refDistance=Math.max(.1,p.near);g.pos.maxDistance=Math.max(p.near+.1,p.far);
   g.pos.rolloffFactor=p.spatial?1:0;
 };
 useEffect(apply,[p,distance,pan]);
 useEffect(()=>()=>{void graph.current?.ctx.close()},[]);
 function play(){
  if(!graph.current){
   const ctx=new AudioContext(),gain=ctx.createGain(),pos=ctx.createPanner();
   pos.distanceModel="linear";pos.panningModel="HRTF";
   ctx.createMediaElementSource(audio.current!).connect(gain).connect(pos).connect(ctx.destination);
   graph.current={ctx,gain,pos,spatial:true};
  }
  void graph.current.ctx.resume();apply()
 }

 const [src,url]=useState("");
 useEffect(()=>{
  let live=true,object="";
  const abort=new AbortController();
  fetch("/assets/audio/"+sound.id,{signal:abort.signal}).then(async r=>{
   if(!r.ok)throw Error();const data=await r.blob();if(live){object=URL.createObjectURL(data);url(object)}
  }).catch(()=>{if(live)status("Cannot play recording")});
  return ()=>{live=false;abort.abort();if(object)URL.revokeObjectURL(object)}
 },[sound.id]);
 function field(k:keyof SoundSettings,label:string,min:number,max:number,step:number){
 return <label title={tr(label)}>{tr(label)} · {String(p[k])}
 <input aria-label={tr(label)} style={{width:"100%"}} type="range" {...{min,max,step}} value={Number(p[k])} onChange={e=>set({...p,[k]:e.target.valueAsNumber})}/></label>
 }
 return <section style={{margin:"auto",padding:18,width:"min(100%,520px)",display:"grid",gap:10}}>
 <strong>{sound.name}</strong>
 <audio ref={audio} src={src||undefined} controls loop={p.repeat} onPlay={play} onError={()=>status("Cannot play recording")} style={{width:"100%"}}/>
 <label>{tr("Category")} <select value={p.category} onChange={e=>set({...p,category:e.target.value})}>{["effect","music","voice","ambient"].map(k=><option value={k} key={k}>{tr(k)}</option>)}</select></label>
 <label>{tr("Client loading")} <select value={p.loading} onChange={e=>set({...p,loading:e.target.value})}>{["stream","memory"].map(k=><option value={k} key={k}>{tr(k)}</option>)}</select></label>
 {field("volume","Sound volume",0,1,.01)}{field("pitch","Pitch",.25,4,.05)}{field("priority","Priority",0,255,1)}
 <label><input type="checkbox" checked={p.repeat} onChange={e=>set({...p,repeat:e.target.checked})}/> {tr("Repeat playback")}</label>
 <label><input type="checkbox" checked={p.spatial} onChange={e=>set({...p,spatial:e.target.checked})}/> {tr("Spatial sound")}</label>
 {p.spatial&&<>
 {field("near","Full volume radius (m)",.1,100,.1)}{field("far","Silence radius (m)",1,1000,1)}
 <label>{tr("Test distance (m)")} · {distance}<input type="range" min="0" max={p.far} step=".1" value={distance} onChange={e=>move(e.target.valueAsNumber)}/></label>
 <label>{tr("Test angle")} · {pan}°<input type="range" min="-180" max="180" value={pan} onChange={e=>turn(e.target.valueAsNumber)}/></label>
 </>}
 <button disabled={busy||invalid} onClick={async()=>{wait(true);try{await save(p);status("Saved")}catch(e){status(String(e))}finally{wait(false)}}}>{tr("Save")}</button>
 <small role="status">{tr(invalid?"Invalid sound settings":msg)}</small>
 </section>
}
