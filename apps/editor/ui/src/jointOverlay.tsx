import {useEffect,useRef,useState} from "react";
import {request} from "./sources";
import type {Model} from "./api";
type Engine=typeof import("../../../../target/editor-web/editor.js");
export type Orbit=React.RefObject<import("./characterCamera").OrbitView>;
type Space={center:number[];scale:number;frames:number[][][]};
export type RigControl={dial?:SVGSVGElement|null;pick?:(i:number)=>void};
export function JointOverlay({camera,engine,model,bone,rig}:{rig:React.RefObject<RigControl>;camera:Orbit;engine?:Engine;model:Model;bone:number}){
 const selected=useRef(bone);
 selected.current=bone;
 const ref=useRef<HTMLCanvasElement>(null);
 const [error,fail]=useState("");
 useEffect(()=>{
  let alive=true,task=0;
  const canvas=ref.current!,ctx=canvas.getContext("2d")!;
  if(!engine)return;
  const api=engine;
  const rest=model.skeleton??[],names=model.bones??[];
  const edges=rest.slice(0,Math.max(0,rest.length-6*names.length)).flat();

  const points:(number[]|null)[]=[];
  function hit(e:PointerEvent){
   if(!rig.current.pick||e.button!==0||e.target!==(canvas.parentElement?.querySelector("canvas:not(.joint-overlay)")))return;
   const box=canvas.getBoundingClientRect();
   let min=10,index=-1;
   points.forEach((p,i)=>{
    if(!p)return;
    const d=Math.hypot(e.clientX-box.left-p[0],e.clientY-box.top-p[1]);
    if(d<min){index=i;min=d}
   });
   if(index>=0){e.stopPropagation();e.preventDefault();rig.current.pick(index)}
  }
  const surface=canvas.parentElement!;
  surface.addEventListener("pointerdown",hit,true);
  function draw(space:Space){
   if(!alive)return;
   const w=canvas.clientWidth,h=canvas.clientHeight;
   if(canvas.width!==w||canvas.height!==h){canvas.width=w;canvas.height=h}
   ctx.clearRect(0,0,w,h);
   const {yaw,pitch,distance,focus=0,frameHeight}=camera.current;
   const center=frameHeight?[0,frameHeight/200,0]:space.center,scale=frameHeight?240/frameHeight:space.scale;
   const sy=Math.sin(yaw),cy=Math.cos(yaw),sp=Math.sin(pitch),cp=Math.cos(pitch);
   const project=(p:ArrayLike<number>,i=0)=>{
    const x=(p[i]-center[0])*scale,y=(p[i+1]-center[1])*scale-focus,z=(p[i+2]-center[2])*scale;
    const r=sy*x+cy*z,depth=distance-sp*y-cp*r;
    const f=h/(2*Math.tan(Math.PI/8)*depth);
    return depth>0.01?[w/2+f*(cy*x-sy*z),h/2-f*(cp*y-sp*r)]:null;
   };
   const live=api.joint_lines(),data=live.length?live:edges;
   ctx.beginPath();
   for(let i=0;i<data.length;i+=6){
    const a=project(data,i),b=project(data,i+3);
    if(a&&b){ctx.moveTo(a[0],a[1]);ctx.lineTo(b[0],b[1])}
   }
   ctx.lineWidth=3;ctx.strokeStyle="#071626bd";ctx.stroke();
   ctx.lineWidth=1.5;ctx.strokeStyle="#3efad4";ctx.stroke();
   for(let i=0;i<names.length;i++){
    const p=live.length?project(live,i*6):space.frames[i]&&project(space.frames[i][3]);
    points[i]=p;
    if(!p)continue;
    ctx.fillStyle="#ccfff7";ctx.beginPath();ctx.arc(p[0],p[1],2,0,Math.PI*2);ctx.fill();
   }
   const bone=selected.current;
   const p=bone<0?null:live.length?project(live,bone*6):space.frames[bone]&&project(space.frames[bone][3]);
   const dial=rig.current.dial;
   if(dial){dial.style.visibility=p?"visible":"hidden";if(p)dial.style.transform="translate("+(p[0]-94)+"px,"+(p[1]-94)+"px)"}
   if(p){
    const [x,y]=p;
    ctx.strokeStyle="#ffbd42";ctx.lineWidth=3;ctx.beginPath();ctx.arc(x,y,8,0,Math.PI*2);ctx.stroke();
    ctx.font="bold 13px Segoe UI";const name=names[bone],width=ctx.measureText(name).width+16;
    const l=Math.max(0,Math.min(w-width,x+(dial?86:15))),t=Math.max(0,Math.min(h-24,y-32));
    ctx.fillStyle="#ffbd42";ctx.fillRect(l,t,width,24);ctx.fillStyle="#141820";ctx.fillText(name,l+8,t+16);
   }
   task=requestAnimationFrame(()=>draw(space));
  }
  request<Space>("socketFrame",{id:model.id}).then(draw).catch(e=>{if(alive)fail(String(e))});
  return ()=>{surface.removeEventListener("pointerdown",hit,true);if(rig.current.dial)rig.current.dial.style.visibility="hidden";alive=false;cancelAnimationFrame(task)};
 },[engine,model.id,camera]);
 return <>{error&&<small role="alert">{error}</small>}<canvas className="joint-overlay" ref={ref} style={{position:"absolute",inset:0,width:"100%",height:"100%",pointerEvents:"none"}}/></>;
}
