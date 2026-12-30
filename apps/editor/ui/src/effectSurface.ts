import type {Material} from "./api.ts";
import {surfacePlan,effectiveGraph,type Plan} from "./surfacePlan.ts";

export type TextureSequence={ends?:number[];approximate?:boolean;frames:string[];fps:number|null;loopStart:number|null};
export type Section={slot:number;texture:string;name:string;mode?:string|null;cutoff?:number|null;missing?:string|null;
 sequences?:Record<string,TextureSequence>;graphs?:Pick<Material,"id"|"graph">[];animation?:TextureSequence};

// Compile the unlit color path for both animation events and the standalone player.
// Compilation never writes derived data into the editable layer.
export function particleBinding(section:Section){
 const nodes=section.graphs;
 if(!nodes?.length)return;
 try{
  const root=nodes[0].graph,plan=surfacePlan(root,nodes);
  const graph=effectiveGraph(root,plan,nodes);
  const fb=Number(graph.fields?.FrameBufferBlending),ob=Number(graph.fields?.OutputBlending);
  const mode=graph.mode==="mask"?"mask":fb===8||fb===6||ob===5?"add":fb===1||ob===2?"multiply":graph.mode;
  return {plan,mode,twoSided:true,alphaRef:graph.alphaRef,triggered:!!plan.triggered};
 }catch{
  return;
 }
}

// Extract an independent reflective color term only when removing the term
// leaves the original opacity path intact. Keep complex graphs on the evaluator.
function reflection(plan:Plan){
 const ops=plan.ops;
 const i=ops.findIndex(o=>o.op==="environment"||typeof o.envCamera==="boolean");
 if(i<0)return;
 const op=ops[i],faces=op.faces as number[]|undefined;
 if(faces&&faces.length!==1&&faces.length!==6)return;
 const uv=(op.uv??[]) as {type:string;speed:number[]}[];
 if(uv.some(t=>t.type!=="pan")||uv.length>1||(op.gates as unknown[])?.length)return;
 const texture=plan.ids[faces?.[0]??Number(op.index)];
 if(!texture)return;
 const direct=ops.length===1;
 const mix=ops[i+1],mask=ops[i+2];
 if(!direct&&(!mix||mix.op!=="mix"||mix.b!==i||mix.a===i||mix.gain!==1||mix.alpha!==3||
   (mix.rgb!==2&&mix.rgb!==3)||mix.mask!=null||
   (ops.length!==i+2&&!(ops.length===i+4&&mask.op==="map"&&ops[i+3].op==="mix"&&ops[i+3].a===i+1&&ops[i+3].rgb===0&&ops[i+3].alpha===4))))return;
 const value=direct||mix.rgb===2?255:0;
 const a=[value,value,value,255];
 ops[i]={op:"color",a,b:a,period:0,phase:0,sine:false};
 return {texture,...(faces?.length===6?{faces:faces.map(index=>plan.ids[index])}:{}),camera:Boolean(op.camera??op.envCamera),speed:uv[0]?.speed??[0,0],add:!direct&&mix.rgb===3};
}
// Some client shaders use the environment in the specular slot. Keep diffuse
// and opacity untouched, and register extra texture inputs on the same clock.
function specularReflection(plan:Plan,nodes:NonNullable<Section["graphs"]>){
 if(!nodes.length)return;
 const graph=effectiveGraph(nodes[0].graph,plan,nodes);
 const fields=graph.fields;
 if(graph.class!=="Engine.Shader"||!fields?.Specular||fields.SpecularMap)return;
 const source=nodes.find(n=>n.id===fields.Specular);
 if(!source)return;
 const mask=fields.SpecularityMask;
 if(mask!=null&&(typeof mask!=="string"||!/^tex-[a-f0-9]{32}$/i.test(mask)))return;
 try{
  const spec=surfacePlan(source.graph,nodes);
  const [base,second,blend]=spec.ops;
  const combined=spec.ops.length===3&&!mask&&base.op==="map"&&second.op==="environment"&&
    blend.op==="mix"&&blend.a===0&&blend.b===1&&blend.rgb===3&&blend.alpha===3&&blend.gain===1&&blend.mask==null;
  if(spec.ops.length!==1&&!combined)return;
  const meshUv=spec.ops.length===1&&base.op==="map"&&base.envCamera==null;
  if(meshUv&&(base.second||base.clamp||base.ripple!=null||(base.pixels as number[])?.length))return;
  // A normal UV highlight can use the same panner clock without reflecting the view ray.
  const env=reflection(meshUv?{...spec,ops:[{...base,envCamera:false}]}:spec);
  if(!env)return;
  const ids=[...new Set([...plan.ids,...spec.ids,...(mask?[String(mask)]:[])])];
  if(ids.length>64)return;
  if(combined){
   // Unmasked additive color belongs to the base graph. Preserve diffuse alpha.
   const b=plan.ops.length;
   if(b>94||base.second)return;
   plan.ops.push({...base,index:ids.indexOf(spec.ids[Number(base.index)])},
    {op:"mix",a:b-1,b,rgb:3,alpha:3,gain:1,invert:false});
  }
  plan.ids=ids;
  return {...env,...(meshUv?{meshUv:true}:{}),add:true,...(mask?{mask}:{}),specular:true};
 }catch{return;}
}
// EFrameBufferBlending and EOutputBlending are distinct enums in Engine.u.
// Keep this override separate from the base graph mode used by the model renderer.
function clientBlend(s:Section,binding:ReturnType<typeof particleBinding>){
 if(!binding||!s.graphs?.length)return;
 const g=effectiveGraph(s.graphs[0].graph,binding.plan,s.graphs);
 const f=g.fields;
 if(g.class==="Engine.FinalBlend"&&f?.FrameBufferBlending!=null){
  const fb=Number(f.FrameBufferBlending);
  if(fb===0&&g.mode==="mask")return "mask";
  return ["opaque","modulate2x","blend","multiply","screen","darken","add","invisible","add"][fb];
 }
 if(g.class==="Engine.Shader"&&f?.OutputBlending!=null){
  return [undefined,"mask","modulate2x","screen","invisible","add","darken"][Number(f.OutputBlending)];
 }
}
export function renderSections(sections?:Section[]){
 return sections?.map(s=>{
  const binding=particleBinding(s);
  const environment=binding&&(reflection(binding.plan)??specularReflection(binding.plan,s.graphs??[]));
  const sequences=binding&&s.sequences?Object.fromEntries(binding.plan.ids.flatMap((id,i)=>s.sequences?.[id]?.fps?[[i,s.sequences[id]]]:[])):undefined;
  return {texture:s.texture,mode:s.mode,blend:clientBlend(s,binding),cutoff:s.cutoff,animation:s.animation,binding,environment,sequences};
 });
}
