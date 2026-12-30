import {maskedPreview} from "./maskedPreview";
import {useEffect,useRef,useState} from "react";
import {reflectionUV} from "./environment";
import {ZoomView} from "./zoomView";
import {Button} from "./button";
import {tr} from "./locale.ts";
import {textureUrl,type Fields,type Graph,type Material,type Texture} from "./api";
import {effectiveGraph,surfacePlan,channelPlan,lightingKeys,type Plan} from "./surfacePlan";
export type Engine=typeof import("../../../../target/editor-web/editor.js");

export function Sample({channel,engine,graph:g,src,fields,materials=[],images=[],sourceIds=[],sources=[]}:{
 channel?:string;engine?:Engine;graph:Graph;src:string;fields?:Fields;materials?:Material[];images?:Texture[];sourceIds?:string[];sources?:string[]
}){
 const canvas=useRef<HTMLCanvasElement>(null);
 const [[width,height],size]=useState([0,0]);
 const [sphere,shape]=useState(false);
 const [status,set]=useState("");
 const [moving,animate]=useState(false);
 const rootTrigger=g.class.endsWith("Triggered");
 const firedAt=useRef<number|null>(null);
 const stop=rootTrigger?Number((fields??g.fields)?.StopAfterPeriod??0):0;
 const [paused,pause]=useState(rootTrigger);
 const clock=useRef(0);
 const slider=useRef<HTMLInputElement>(null);
 const label=useRef<HTMLOutputElement>(null);
 const sequenceTrigger=useRef<((t:number)=>void)|null>(null);
 const draw=useRef<((t:number)=>void)|null>(null);
 const stopped=useRef(rootTrigger);
 let plan:Plan|undefined,issue="";
 const values=fields??g.fields??{};
 const [face,chooseFace]=useState("");
 const cube=g.class==="Engine.Cubemap"&&!channel;
 const selected=channel&&values[channel]?channel:cube&&face&&values[face]?face:"";
 try{plan=selected?channelPlan(g,String(values[selected]),materials):surfacePlan({...g,fields:fields??g.fields},materials)}
 catch(e){issue=e instanceof Error?e.message:String(e)}
 const effective=effectiveGraph(g,plan,materials);
 const flags=plan?.replacement?effective.fields??{}:values;
 const triggered=rootTrigger||plan?.triggered;
 const env=!selected&&plan?.ops.at(-1)?.op==="environment";
 const json=JSON.stringify(plan);
 const urls=plan?.ids.map(id=>{
   const i=sourceIds.length?sourceIds.indexOf(id):g.program?.layers.findIndex(l=>l.texture===id)??-1;
   const image=images.find(t=>t.id===id);
   return sources[i]||(id===g.texture&&src)||(image?textureUrl(image):"/assets/textures/"+id+".png");
 })??[];
 const inputs=JSON.stringify(urls);
 const duration=g.program?.sequence.reduce((a,s)=>a+s.seconds,0)||Array.from({length:8},(_,i)=>fields?.["Material"+i]?Number(fields["Seconds"+i]):0).reduce((a,b)=>a+b,0)||Number(fields?.FadePeriod)||10;
 useEffect(()=>{
  if(!engine||!json)return;
  const controller=new AbortController();
  let timer=0;
  let gpu:ReturnType<typeof maskedPreview>;
  let render:InstanceType<Engine["SurfacePreview"]>|undefined;
  set(tr("Loading\u2026"));animate(false);
  const out=canvas.current!;
  const ctx=out.getContext("2d")!;
  async function load(bevy:Engine){
    const preview=new bevy.SurfacePreview(json);
    render=preview;
    for(const url of urls){
      const response=await fetch(url,{signal:controller.signal});
      if(!response.ok)throw Error(tr("Missing file"));
      const bytes=new Uint8Array(await response.arrayBuffer());
      if(controller.signal.aborted)return;
      if(!preview.add_png(bytes))throw Error(tr("Invalid PNG"));
    }
    const animated=preview.moving();
    const x=preview.width(),y=preview.height();
    size(sphere?[360,360]:[x,y]);
    const scale=Math.min(1,(animated&&!paused?384:4096)/Math.max(x,y),Math.sqrt(4194304/(x*y)));
    const w=Math.max(1,Math.round(preview.width()*scale)),h=Math.max(1,Math.round(preview.height()*scale));
    out.width=sphere?360:w;out.height=sphere?360:h;
    const frame=ctx.createImageData(out.width,out.height);
    const projection:number[]=[];
    if(sphere)for(let y=0;y<360;y++)for(let x=0;x<360;x++){
      const u=(x-180)/180,v=(y-180)/180,z=1-u*u-v*v;
      if(z<=0)continue;
      const [s,t]=env?reflectionUV(u,v,true):[.5+Math.atan2(u,Math.sqrt(z))/(2*Math.PI),.5+Math.asin(v)/Math.PI];
      projection.push((y*360+x)*4,4*(Math.min(h-1,Math.floor(t*h))*w+Math.min(w-1,Math.floor(s*w))));
    }
    if(!sphere&&!selected&&effective.mode==="opaque"&&flags.OutputBlending!==4&&flags.FrameBufferBlending!==7)
      gpu=maskedPreview(preview,w,h);
    function paint(t:number){
      const elapsed=rootTrigger?t:firedAt.current===null?0:Math.max(0,t-firedAt.current);
      if(gpu?.paint(ctx,t)){
        out.dataset.renderer="gpu";
      }else{
        out.dataset.renderer="cpu";
        paintCpu(t,elapsed);
      }
      if(slider.current)slider.current.value=String(t>duration?t%duration:t);
      if(label.current)label.current.value=t.toFixed(2);
    }
    function paintCpu(t:number,elapsed:number){
      const d=preview.frame(w,h,t,elapsed);
      if(!d)throw Error(tr("Preview unavailable"));
      for(let i=3;i<d.length;i+=4){
        if(selected){
          if(/Mask$|^Opacity$/.test(selected))d[i-3]=d[i-2]=d[i-1]=d[i];
          d[i]=255;
          continue;
        }
        if(effective.mode==="opaque")d[i]=255;
        if(effective.mode==="mask")d[i]=d[i]>=(effective.alphaRef??128)?255:0;
        if(flags.OutputBlending===4||flags.FrameBufferBlending===7)d[i]=0;
      }
      if(sphere){
        for(let i=0;i<projection.length;i+=2){
          const dst=projection[i],src=projection[i+1];
          for(let k=0;k<4;k++)frame.data[dst+k]=d[src+k];
        }
      }else frame.data.set(d);
      ctx.putImageData(frame,0,0);
    }
    paint(clock.current);
    sequenceTrigger.current=t=>preview.trigger_sequences(t);
    draw.current=paint;set("");animate(animated);
    let last=performance.now();
    if(animated)timer=window.setInterval(()=>{
      const now=performance.now();
      if(!stopped.current&&!document.hidden){
       clock.current+=(now-last)/1000;
       if(stop>0&&clock.current>=stop){clock.current=stop;stopped.current=true;pause(true)}
       paint(clock.current);
      }
      last=now;
    },50);
  }
  load(engine).catch(e=>{if(!controller.signal.aborted)set(String(e))});
  return ()=>{controller.abort();clearInterval(timer);gpu?.dispose();sequenceTrigger.current=null;draw.current=null;render?.free()};
 },[env,paused,selected,inputs,json,engine,sphere,effective.mode,effective.alphaRef,flags.OutputBlending,flags.FrameBufferBlending,duration]);
 function seek(t:number){clock.current=t;draw.current?.(t)}
 const message=issue?tr(issue):!engine?tr("Starting WebGPU\u2026"):status;
 return <>
  <ZoomView kind="mat-sample" width={width} height={height} tools={<><Button aria-pressed={!sphere&&!face} onClick={()=>{chooseFace("");shape(false)}}>{tr(cube?"Panorama":"Plane")}</Button>
  <Button aria-pressed={sphere} onClick={()=>{chooseFace("");shape(true)}}>{tr("Sphere")}</Button>
  {cube&&<select aria-label={tr("Cube face")} title={tr("Inspect the original face texture")} value={face} onChange={e=>{chooseFace(e.target.value);shape(false)}}>
   <option value="">{tr("All faces")}</option>
   {Array.from({length:6},(_,i)=><option key={i} value={"Face"+i} disabled={!values["Face"+i]}>{tr("Face")} {i}</option>)}
  </select>}
  {selected&&!cube?<small>{selected}</small>:lightingKeys.some(k=>values[k])&&<small>{tr("Lighting maps on model")}</small>}
  {plan?.fallback&&<small>{tr("Using fallback")}</small>}{env&&sphere&&<small>{tr("Reflection preview")}</small>}{plan?.channel===1&&<small>UV1</small>}{plan?.partial&&<small>{tr("Partial surface preview")}</small>}</>}>
  <canvas ref={canvas} hidden={!!message}/>{message&&<span role="status">{message}</span>}</ZoomView>
  {moving&&!message&&<div className="sc-actions mat-time">
    {triggered&&<Button onClick={()=>{sequenceTrigger.current?.(clock.current);if(rootTrigger)seek(0);else firedAt.current=clock.current;stopped.current=false;pause(false)}}>{tr("Trigger")}</Button>}
    <Button onClick={()=>{stopped.current=!paused;pause(!paused)}}>{tr(paused?"Resume preview":"Pause preview")}</Button>
    <Button onClick={()=>seek(0)}>{tr("Restart preview")}</Button>
    <input type="range" title={tr("Animation time")} aria-label={tr("Animation time")} min={0} max={duration} step={0.01} ref={slider} onInput={e=>{stopped.current=true;pause(true);seek(e.currentTarget.valueAsNumber)}}/>
    <output ref={label}>{clock.current.toFixed(2)}</output>
  </div>}
 </>;
}
