import {useEffect,useRef} from "react";
import type {Orbit} from "./jointOverlay";
import type {Engine} from "./surface";
import type {Sheet} from "./clothEditor";
export type View="model"|"mesh"|"springs"|"stress"|"contacts"|"force"|"render";
type Props={id:string;sheet:Sheet;engine:Engine;camera:Orbit;view:View};
type Screen=[number,number,number];

export function ClothOverlay(props:Props){
 const ref=useRef<HTMLCanvasElement>(null),latest=useRef(props);
 latest.current=props;
 useEffect(()=>{
  const canvas=ref.current!,ctx=canvas.getContext("2d")!;
  if(!ctx)return;
  let animation=0;
  const draw=()=>{
   animation=requestAnimationFrame(draw);
   const {engine,id,sheet,view,camera}=latest.current;
   const w=canvas.clientWidth,h=canvas.clientHeight;
   if(canvas.width!==w||canvas.height!==h){canvas.width=w;canvas.height=h}
   ctx.clearRect(0,0,w,h);
   const {yaw,pitch,distance,focus=0,frameHeight}=camera.current;
   if(!frameHeight||!distance)return;
   const scale=240/frameHeight,sy=Math.sin(yaw),cy=Math.cos(yaw),sp=Math.sin(pitch),cp=Math.cos(pitch);
   function project(point:ArrayLike<number>,i=0):Screen|null{
    const x=point[i]*scale,y=(point[i+1]-frameHeight!/200)*scale-focus,z=point[i+2]*scale;
    const r=sy*x+cy*z,depth=distance-sp*y-cp*r,f=h/(2*Math.tan(Math.PI/8)*depth);
    return depth>0.01?[w/2+f*(cy*x-sy*z),h/2-f*(cp*y-sp*r),f*scale]:null;
   }
   const live=engine.cloth_points(id),n=sheet.points.length;
   const points=live.length>=3*n?live:sheet.points.flat();
   const nodes=sheet.points.map((_,i)=>project(points,3*i));
   const line=(a:Screen|null,b:Screen|null,color:string,width=1)=>{
    if(!a||!b)return;
    ctx.beginPath();ctx.moveTo(a[0],a[1]);ctx.lineTo(b[0],b[1]);ctx.strokeStyle=color;ctx.lineWidth=width;ctx.stroke();
   };
   const dot=(a:Screen|null,r:number,c:string)=>{
    if(!a)return;
    ctx.beginPath();ctx.arc(a[0],a[1],r,0,2*Math.PI);ctx.fillStyle=c;ctx.fill();ctx.lineWidth=1;ctx.strokeStyle="#102235";ctx.stroke()
   };
   if(view==="mesh")for(const [a,b,c] of sheet.faces){
    for(const [i,j] of [[a,b],[b,c],[c,a]])line(nodes[i],nodes[j],"#82ddffa6")
   }
   if(view==="springs"||view==="stress"){
    const seen=new Set<number>();
    for(const [a,b,d] of sheet.links){
     const k=Math.min(a,b)*n+Math.max(a,b);
     if(a===b||seen.has(k))continue;seen.add(k);
     const length=Math.hypot(...[0,1,2].map(k=>points[3*a+k]-points[3*b+k]));
     const strain=length/d-1;
     line(nodes[a],nodes[b],view==="springs"?"#8ce2ffbd":strain>0.035?"#ff725f":strain< -0.035?"#6c9dff":"#53ebbc",1.6)
    }
   }
   if(view==="contacts"){
    for(let i=3*n+3;i+6<live.length;i+=7){
     const a=project(live,i),b=project(live,i+3),size=live[i+6];
     if(!a||!b||size<=0)continue;
     const index=(i-3*n-3)/7;
     const caps=sheet.profile.caps[index];
     ctx.lineCap="butt";line(a,b,"#59ccff4d",size*(a[2]+b[2]));
     for(const [end,p] of [a,b].entries()){
      if(!caps[end]||end===1&&sheet.body[index][0]===sheet.body[index][1])continue;
      ctx.beginPath();ctx.arc(p[0],p[1],size*p[2],0,2*Math.PI);
      ctx.fillStyle="#59ccff4d";ctx.fill();ctx.strokeStyle="#79d6ff";ctx.lineWidth=1;ctx.stroke()
     }
     line(a,b,"#d5f3ff");
    }
   }
   for(let i=0;i<n;i++){
    const fixed=sheet.anchors.includes(i);
    dot(nodes[i],fixed?5:2.5,fixed?"#ffbb55":"#dcf6ff");
    if(view==="force"&&!fixed&&live.length>=n*3+3){
     const end=project([0,1,2].map(k=>points[3*i+k]+live[3*n+k]*sheet.profile.sensitivity[i][k]*0.009));
     line(nodes[i],end,"#ffe183",1.8);dot(end,2.5,"#ffa856");
    }
   }
  };
  draw();return ()=>cancelAnimationFrame(animation)
 },[]);
 return <canvas ref={ref} aria-label="Cloth" className="ce-overlay"/>
}
