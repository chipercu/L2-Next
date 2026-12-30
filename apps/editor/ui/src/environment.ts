// Reflection vector for an orthographic view of a unit sphere.
// Project onto a 2:1 panorama, or use a square mirror-ball map.
export function reflectionUV(x:number,y:number,panorama:boolean){
 const z=Math.sqrt(Math.max(0,1-x*x-y*y));
 if(!panorama)return [.5+x/2,.5+y/2];
 const rx=2*x*z,ry=2*y*z,rz=2*z*z-1;
 return [(.5+Math.atan2(rx,rz)/(2*Math.PI))%1,.5+Math.asin(Math.max(-1,Math.min(1,ry)))/Math.PI];
}
