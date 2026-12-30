import {useState,useEffect,useRef} from "react";
import {request} from "./sources";
import type {Socket} from "./api";
type Frame={center:number[];scale:number;frames:number[][][]};
type Camera={yaw:number;pitch:number;distance:number};
type Props={id:string;camera:React.RefObject<Camera>;socket:Socket;bone:number;mode:number;update:(s:Socket)=>void};
const colors=["#ff605e","#72ed95","#53adff"];
const dot=(a:number[],b:number[])=>a.reduce((s,x,i)=>s+x*b[i],0);
const identity=[[1,0,0],[0,1,0],[0,0,1],[0,0,0]];
export function SocketGizmo({id,camera,socket,mode,bone,update}:Props){
 const [frame,set]=useState<Frame>();
 const [error,fail]=useState(false);
 const svg=useRef<SVGSVGElement>(null);
 const [view,refresh]=useState({...camera.current,width:0,height:0});
 const drag=useRef<{axis:number;x:number;y:number;dx:number;dy:number;start:Socket;rate:number}|null>(null);
 useEffect(()=>{
   let alive=true;
   request<Frame>("socketFrame",{id}).then(f=>{if(alive)set(f)}).catch(()=>{if(alive)fail(true)});
   return ()=>{alive=false};
 },[id]);
 useEffect(()=>{
   let task=0,prev="";
   function tick(){
     const c=camera.current,width=svg.current?.clientWidth??0,height=svg.current?.clientHeight??0;
     const key=[c.yaw,c.pitch,c.distance,width,height].join(",");
     if(prev!==key){prev=key;refresh({...c,width,height})}
     task=requestAnimationFrame(tick);
   }
   tick();return ()=>cancelAnimationFrame(task);
 },[camera]);
 const {yaw,pitch,distance,width,height}=view;
 const m=bone<0?identity:frame?.frames[bone];
 const f=height/(2*Math.tan(Math.PI/8));
 const sy=Math.sin(yaw),cy=Math.cos(yaw),sp=Math.sin(pitch),cp=Math.cos(pitch);
 const right=[cy,0,-sy],up=[-sy*sp,cp,-cy*sp],back=[sy*cp,sp,cy*cp];
 const p=frame&&m?frame.center.map((v,i)=>(m[3][i]-v+socket.position.reduce((sum,x,j)=>sum+x*m[j][i],0))*frame.scale):[0,0,0];
 const depth=distance-dot(p,back);
 const x=width/2+f*dot(p,right)/depth,y=height/2-f*dot(p,up)/depth;
 const valid=frame&&m&&depth>0.01&&Number.isFinite(x+y)&&width>0;
 const field=mode===1?"position":mode===2?"rotation":"scale";
 return <svg ref={svg} style={{position:"absolute",inset:0,width:"100%",height:"100%",pointerEvents:"none",overflow:"hidden"}}>
 {error&&<text x={18} y={122} fill="#ff917e">{document.documentElement.lang==="en"?"Socket frame unavailable":"Не удалось получить координаты сокета"}</text>}
 {valid&&<g transform={`translate(${x},${y})`}>
 <circle r={5} fill="white" stroke="#111"/>
 {colors.map((color,i)=>{
   const a=m[i].slice(0,3);
   const vx=dot(a,right)+dot(p,right)*dot(a,back)/depth;
   const vy=-dot(a,up)-dot(p,up)*dot(a,back)/depth;
   const length=Math.hypot(vx,vy);
   if(length<0.035)return null;
   const dx=vx/length,dy=vy/length;
   const size=57+10*i;
   const rate=mode===1?depth/(f*frame.scale*length):mode===2?1:0.01;
   return <g key={i} data-axis={"XYZ"[i]} style={{pointerEvents:"all",cursor:"grab",touchAction:"none"}}
    onPointerDown={e=>{
      if(e.button!==0||!e.isPrimary)return;
      e.stopPropagation();e.currentTarget.setPointerCapture(e.pointerId);
      drag.current={axis:i,x:e.clientX,y:e.clientY,dx,dy,start:socket,rate};
    }}
    onPointerMove={e=>{
      const d=drag.current;if(!d||d.axis!==i||!e.currentTarget.hasPointerCapture(e.pointerId))return;
      const delta=((e.clientX-d.x)*d.dx+(e.clientY-d.y)*d.dy)*d.rate;
      const value=Number((d.start[field][i]+delta).toFixed(5));
      update({...d.start,[field]:d.start[field].map((a,j)=>j===i?(mode===3?Math.max(0.001,value):value):a)});
    }}
    onLostPointerCapture={()=>{drag.current=null}}>
    <title>{socket.name} · {"XYZ"[i]} · {socket[field][i]}</title>
    <line x2={dx*size} y2={dy*size} stroke="transparent" strokeWidth={14}/>
    <line x2={dx*size} y2={dy*size} stroke={color} strokeWidth={3}/>
    <g transform={`translate(${dx*size},${dy*size}) rotate(${Math.atan2(dy,dx)*180/Math.PI})`}>
     {mode===1?<path d="M10 0 L-5 -6 L-5 6 Z" fill={color}/>:mode===2?<circle r={7} stroke={color} fill="none" strokeWidth={3}/>:<rect x={-5} y={-5} width={10} height={10} fill={color}/>}
    </g>
    <text x={dx*(size+20)} y={dy*(size+20)+4} textAnchor="middle" fontWeight="bold" stroke="#121622" strokeWidth={3} paintOrder="stroke" fill={color}>{"XYZ"[i]}</text>
   </g>
 })}
 </g>}
 </svg>
}
