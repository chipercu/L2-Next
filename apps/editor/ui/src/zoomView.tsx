import {useLayoutEffect,useRef,useState,type ReactNode} from "react";
import {Button} from "./button";
import {tr} from "./locale.ts";
import {stepZoom} from "./zoom.ts";

export function ZoomView({children,tools,width,height,kind}:{children:ReactNode;tools:ReactNode;width:number;height:number;kind:string}){
 const drag=useRef<number[]|null>(null);
 const view=useRef<HTMLDivElement>(null);
 const [level,set]=useState<number|null>(1);
 const [fit,resize]=useState(1);
 const scale=level??fit;
 const anchor=useRef<number[]|null>(null);
 const w=Math.max(width,1),h=Math.max(height,1);
 useLayoutEffect(()=>{
  const box=view.current!;
  const observer=new ResizeObserver(()=>{
   if(box.clientWidth&&box.clientHeight)resize(Math.min(box.clientWidth/w,box.clientHeight/h));
  });
  observer.observe(box);return ()=>observer.disconnect();
 },[w,h]);
 useLayoutEffect(()=>{
  const box=view.current!;
  const [u,v,x,y]=anchor.current??[.5,.5,box.clientWidth/2,box.clientHeight/2];
  box.scrollLeft=w*scale*u-x;
  box.scrollTop=h*scale*v-y;
  anchor.current=null;
 },[scale,w,h,level]);
 function change(next:number|null,x?:number,y?:number){
  if(next===level)return;
  const box=view.current!,r=box.querySelector("canvas")?.getBoundingClientRect();
  if(next!==null&&r?.width&&r.height){
   const b=box.getBoundingClientRect();
   x??=b.left+box.clientWidth/2;y??=b.top+box.clientHeight/2;
   const clamp=(v:number)=>Math.max(0,Math.min(1,v));
   anchor.current=[clamp((x-r.left)/r.width),clamp((y-r.top)/r.height),x-b.left,y-b.top];
  }
  set(next);
 }
 useLayoutEffect(()=>{
  const box=view.current!;
  function wheel(e:WheelEvent){
   if(!e.deltaY||e.ctrlKey||e.metaKey)return;
   e.preventDefault();
   change(stepZoom(scale,e.deltaY<0),e.clientX,e.clientY);
  }
  box.addEventListener("wheel",wheel,{passive:false});
  return ()=>box.removeEventListener("wheel",wheel);
 });
 return <>
  <div className="texture-tools zoom-tools">{tools}
   <div className="zoom-controls">
    {width>0&&<small>{width} &times; {height}</small>}
    <Button title={tr("Zoom out")} disabled={scale<=1/64} onClick={()=>change(stepZoom(scale,false))}>-</Button>
    <output>{Math.round(scale*1000)/10}%</output>
    <Button title={tr("Zoom in")} disabled={scale>=32} onClick={()=>change(stepZoom(scale,true))}>+</Button>
    <Button title={tr("Original size")} aria-pressed={level===1} onClick={()=>change(1)}>1:1</Button>
    <Button aria-pressed={level===null} onClick={()=>change(null)}>{tr("Fit")}</Button>
   </div>
  </div>
  <div className={kind+" zoom-view"} ref={view} title={tr("Wheel to zoom, drag to pan")}
   onPointerDown={e=>{
    const b=e.currentTarget;
    if(e.button!==0||!e.isPrimary||b.scrollWidth<=b.clientWidth&&b.scrollHeight<=b.clientHeight)return;
    b.setPointerCapture(e.pointerId);
    drag.current=[e.clientX+b.scrollLeft,e.clientY+b.scrollTop];
   }}
   onPointerMove={e=>{
    if(!drag.current||!e.currentTarget.hasPointerCapture(e.pointerId))return;
    e.currentTarget.scrollLeft=drag.current[0]-e.clientX;
    e.currentTarget.scrollTop=drag.current[1]-e.clientY;
   }}
   onLostPointerCapture={()=>{drag.current=null}}>
   <div className="zoom-frame" style={{width:w*scale,height:h*scale,imageRendering:scale>1?"pixelated":"auto"}}>{children}</div>
  </div>
 </>;
}
