export function stepZoom(scale:number,increase:boolean){
 const steps=[1/64,1/32,1/16,1/8,.25,.5,.75,1,1.25,1.5,2,3,4,6,8,12,16,24,32];
 return increase?steps.find(s=>s>scale)??scale:steps.reverse().find(s=>s<scale)??scale;
}
