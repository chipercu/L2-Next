const deg=180/Math.PI;
export function angles([x,y,z,w]:number[]){
 const f=2/(x*x+y*y+z*z+w*w);
 const sinY=f*(w*y-z*x);
 if(Math.abs(sinY)>1-1e-12)return [2*Math.atan2(x,w)*deg,Math.sign(sinY)*90,0];
 return [Math.atan2(f*(w*x+y*z),1-f*(x*x+y*y)),Math.asin(Math.max(-1,Math.min(1,f*(w*y-z*x)))),Math.atan2(f*(w*z+x*y),1-f*(y*y+z*z))].map(v=>v*deg)
}
export function rotation(a:number[]){
 const [x,y,z]=a.map(v=>Math.sin(v/deg/2)),[X,Y,Z]=a.map(v=>Math.cos(v/deg/2));
 return [x*Y*Z-X*y*z,X*y*Z+x*Y*z,X*Y*z-x*y*Z,X*Y*Z+x*y*z]
}

export function moveKey(v:{t:number[];q:number[][];p:number[][]},i:number,dest:number){
 if(i<=0||i>=v.t.length||dest<=0)return;
 const j=v.t.indexOf(dest);
 if(j>=0){for(const arr of [v.q,v.p])if(arr.length>1)[arr[i],arr[j]]=[arr[j],arr[i]]}
 else{v.t.splice(i,1);const n=v.t.filter(x=>x<dest).length;v.t.splice(n,0,dest);for(const arr of [v.p,v.q])if(arr.length>1)arr.splice(n,0,arr.splice(i,1)[0])}
}

// Keys wrap at the end of a looping clip, as in the scene sampler.
export function turnKey<T extends {t:number[];q:number[][];p:number[][]}>(
 track:T,frame:number,frames:number,axis:number,radians:number,auto:boolean
):T{
 const out=structuredClone(track);
 let k=out.t.findIndex(f=>Math.abs(f-frame)<0.0001);
 if(k<0){
  if(!auto)throw Error("Missing key");
  k=out.t.filter(f=>f<frame).length;
  const next=k%out.t.length;
  const u=(frame-out.t[k-1])/((out.t[k]??frames)-out.t[k-1]);
  const a=out.q[k-1],b=out.q[next];
  const dot=a.reduce((sum,x,i)=>sum+x*b[i],0);
  const theta=Math.acos(Math.min(1,Math.abs(dot)));
  const weight=(t:number)=>theta<1e-5?t:Math.sin(theta*t)/Math.sin(theta);
  const q=a.map((x,i)=>x*weight(1-u)+(dot<0?-1:1)*b[i]*weight(u));
  out.q.splice(k,0,q);
  if(out.p.length>1)out.p.splice(k,0,out.p[k-1].map((x,i)=>x+(out.p[next][i]-x)*u));
  out.t.splice(k,0,frame);
 }
 const q=out.q[k],len=Math.hypot(...q);
 if(!len)throw Error("Missing rotation");
 const [x,y,z,w]=q.map(v=>v/len);
 const [a,b,c]=[0,1,2].map(i=>axis===i?Math.sin(radians/2):0);
 const d=Math.cos(radians/2);
 out.q[k]=[w*a+x*d+y*c-z*b,w*b-x*c+y*d+z*a,w*c+x*b-y*a+z*d,w*d-x*a-y*b-z*c];
 return out;
}

// Shift the occupied destination block back toward the vacated frames.
export function rangeEdit<T extends {t:number[];q:number[][];p:number[][]}>(
 track:T,lo:number,hi:number,delta:number|null,frames:number
):T{
 if(lo<1||hi<lo||hi>=frames||lo+(delta??0)<1||hi+(delta??0)>=frames)throw RangeError();
 const v=structuredClone(track),width=hi-lo+1;
 const order=v.t.map((f,i)=>{
  let time=f;
  if(f>=lo&&f<hi+1)time=delta===null?-1:f+delta;
  else if(delta&&delta>0&&f>=hi+1&&f<hi+1+delta)time-=width;
  else if(delta&&delta<0&&f>=lo+delta&&f<lo)time+=width;
  return {time,i}
 }).filter(x=>x.time>=0).sort((a,b)=>a.time-b.time);
 v.t=order.map(x=>x.time);
 v.q=order.map(x=>track.q[x.i]);
 if(v.p.length>1)v.p=order.map(x=>track.p[x.i]);
 return v
}
