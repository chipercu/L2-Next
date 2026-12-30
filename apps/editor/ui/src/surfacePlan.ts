import type {Graph,Material,Fields} from "./api.ts";
type UV=Record<string,unknown>;
export type Plan={replacement?:string;fallback?:boolean;triggered?:boolean;channel?:number;ids:string[];ops:Record<string,unknown>[];partial:boolean};
// Resolve each reference with its own UV path. Source textures are shared even
// if two layers sample the same image with different coordinates.
export function surfacePlan(root:Graph, materials:Pick<Material,"id"|"graph">[]=[]):Plan{
 const ids:string[]=[],ops:Plan["ops"]=[];
 const byId=new Map(materials.map(m=>[m.id,m.graph]));
 const stack=new Set<Graph>();
 let partial=false,triggered=false,fallback=false;
 let replacement:string|undefined,visits=0;
 let channel:number|undefined;
 function push(op:Record<string,unknown>){
  if(ops.length>=96)throw Error("Material too complex");
  return ops.push(op)-1;
 }
 function register(id:string){
  if(!/^tex-[a-f0-9]{32}$/.test(id))throw Error("No surface input");
  if(!ids.includes(id))ids.push(id);
  if(ids.length>64)throw Error("Material too complex");
  return ids.indexOf(id);
 }
 function map(id:string,uv:UV[],second:boolean){
  if(uv.length>32)throw Error("Material too complex");
  const gates=uv.flatMap((v,i)=>v.stop===undefined?[]:[[i,v.stop]]);
  return push({op:"map",...(gates.length?{gates}:{}),index:register(id),...(second?{second}:{}),pixels:uv.flatMap((v,i)=>v.pixels?[i]:[]),uv});
 }
 function mix(a:number,b:number,rgb:number,alpha=3,mask?:number,gain=1,invert=false){
  return push({op:"mix",a,b,rgb,alpha,mask,gain,invert});
 }
 function visit(g:Graph,path:UV[],inherited=0):number{
  if(stack.has(g)||stack.size>=32)throw Error("Circular material reference");
  if(++visits>384)throw Error("Material too complex");
  stack.add(g);
  const start=ops.length,images=ids.length,oldChannel=channel,oldPartial=partial,oldTrigger=triggered,oldFallback=fallback,oldReplacement=replacement;
  const rollback=()=>{
   ops.length=start;ids.length=images;channel=oldChannel;partial=oldPartial;
   triggered=oldTrigger;fallback=oldFallback;replacement=oldReplacement;
  };
  const missing=(e:unknown)=>e instanceof Error&&(e.message==="No surface input"||e.message==="Missing cube faces");
  try{
   return primary(g,path,inherited);
  }catch(error){
   if(!missing(error))throw error;
   for(const name of ["FallbackMaterial","DefaultMaterial"]){
    const id=g.fields?.[name];
    if(!id||typeof id!=="string")continue;
    rollback();
    try{
     const child=byId.get(id);
     const top=g===root||oldReplacement!==undefined&&byId.get(oldReplacement)===g;
     if(top)replacement=id;
     fallback=true;
     if(child)return visit(child,path,inherited);
     channel=Math.max(channel??0,inherited);
     return map(id,path,inherited===1);
    }catch(reason){
     if(!missing(reason))throw reason;
    }
   }
   rollback();
   throw error;
  }finally{stack.delete(g)}
 }
 function primary(g:Graph,path:UV[],inherited:number):number{
  const f:Fields=g.fields??{};
  const p=g.program;
  const kind=g.class.split(".").at(-1)!;
  const n=(k:string,d=0)=>Number(f[k]??d);
  const ref=(k:string)=>String(f[k]??"");
  const color=(s:string)=>[1,3,5].map(i=>parseInt(s.slice(i,i+2),16)).concat(n("Alpha",255));
  const source=kind==="TexCoordSource"?n("SourceChannel",g.uv??0):g.uv||inherited;
  if(source!==0&&source!==1)throw Error("Unsupported UV channel");
  const layers=p?.layers??[];
  const uv=path.slice();
  const turn=(k:string)=>n(k)/65536;
  if(p?.omitted.length||(g!==root&&lightingKeys.some(k=>f[k]))||f.BumpOffsetScaleFactor||f.GlowColor||n("OutputBlending")>1||n("FrameBufferBlending")>2||/VertexColor|FireTexture|WetTexture|TexEnvMap|UserDefinableMaterial|Triggered/.test(kind))partial=true;
  let replace=false;
  if(/^Tex(Scaler|Panner|Rotator|Oscillator)/.test(kind)&&Object.keys(f).length){
   replace=!!layers[0]?.transforms.length;
   const offset=[n("UOffset"),n("VOffset")];
   if(kind==="TexScaler"){
    if(!n("UScale",1)||!n("VScale",1))throw Error("Invalid UV scale");
    uv.push({type:"scale",scale:[1/n("UScale",1),1/n("VScale",1)],offset,pixels:true});
   }else if(kind.startsWith("TexPanner")){
    const theta=turn("PanDirection")*2*Math.PI;
    uv.push({type:"pan",speed:[Math.cos(theta)*n("PanRate",1),Math.sin(theta)*n("PanRate",1)]});
   }else if(kind==="TexRotator"){
    uv.push({type:"spin",pivot:offset,mode:n("TexRotationType"),turn:turn("Rotation"),rate:turn("OscillationRate"),amplitude:turn("OscillationAmplitude"),phase:turn("OscillationPhase"),pixels:true});
   }else{
    uv.push({type:"wave",pixels:true,axes:["U","V"].map((a,i)=>({pivot:offset[i],mode:n(a+"OscillationType"),rate:n(a+"OscillationRate",1),amplitude:n(a+"OscillationAmplitude",1),phase:n(a+"OscillationPhase")}))});
   }
  }
  if(kind.endsWith("Triggered")&&uv.length){
    triggered=true;
    uv[uv.length-1]={...uv[uv.length-1],stop:Math.max(0,n("StopAfterPeriod"))};
  }
  function input(key:string,index?:number,coords=uv){
   const layer=index===undefined?undefined:layers[index];
   const id=key in f?ref(key):layer?.texture??(index===0?g.texture:"");
   if(!id)return -1;
   const child=byId.get(id);
   if(child)return visit(child,coords,source);
   const c=kind==="TexCoordSource"?source:layer?.channel??source;
   channel=channel===undefined?c:Math.max(channel,c);
   const chain=layer?.transforms.slice(replace&&index===0?1:0)??[];
   const op=map(id,coords.concat(chain),c===1);
   if(kind==="Texture"&&index===0&&(f.UClampMode||f.VClampMode))
    ops[op].clamp=[f.UClampMode===1,f.VClampMode===1];
   return op;
  }
  const main=kind==="UserDefinableMaterial"?["Material","Diffuse","BackGroundTexture","OnlyTestTexture"].find(k=>f[k])??"":["Texture","Material","Diffuse","Material1","Material0","Face0","SourceTexture"].find(k=>k in f)??"";
  let a=-1;
  if(kind==="VertexColor"){
    a=push({op:"vertex"});
  }else if(kind==="FireTexture"){
    const ramp=ref("Material")||g.texture;
    a=push({op:"fire",heat:n("Heat",255),render:n("RenderHeat",255),effect:[n("FX_Area",64),n("FX_Frequency",n("SparksLimit")),n("FX_Phase")],palette:ramp?register(byId.get(ramp)?.texture??ramp):undefined});
  }else if(kind==="WetTexture"){
    const id=ref("SourceTexture")||g.texture;
    a=map(byId.get(id)?.texture??id,uv,source===1);
    ops[a].ripple=n("WaveAmp",1);
    channel=Math.max(channel??0,source);
  }else if(kind==="Cubemap"){
    const faces=Array.from({length:6},(_,i)=>("Face"+i) in f?ref("Face"+i):layers[i]?.texture);
    if(faces.some(id=>!id))throw Error("Missing cube faces");
    a=push({op:"environment",faces:faces.map(id=>register(byId.get(id)?.texture??id))});
  }else if(kind==="TexEnvMap"){
    const id=ref("Material")||g.texture;
    const child=byId.get(id);
    if(child?.class==="Engine.Cubemap")a=visit(child,uv);
    else if(child&&!child.texture){
      // A modifier may only carry a Material link. Preserve its own UV
      // transform instead of trying to register an empty texture id.
      partial=true;
      a=visit(child,uv,source);
    }
    else{
     const faces=layers.length===6&&id===layers[0].texture?layers.map(l=>register(l.texture)):[register(child?.texture??id)];
     a=push({op:"environment",faces});
    }
    if(ops[a].op==="environment"&&n("EnvMapType")===1)ops[a].camera=true;
    if(ops[a].op==="map")ops[a].envCamera=n("EnvMapType")===1;
  }else if(kind==="MaterialSequence"||p?.sequence.length){
    const steps=[];
    for(let i=0;i<8;i++){
     const s=p?.sequence[i],key="Material"+i;
     if(!(key in f)&&!s)continue;
     const layer=input(key,s?.layer);
     if(layer>=0)steps.push({layer,seconds:n("Seconds"+i,s?.seconds??1),fade:f["Fade"+i]??s?.fade??false});
    }
    const action=n("TriggerAction");
    if(action)triggered=true;
    if(steps.length)a=push({op:"sequence",steps,action,looping:f.Loop??p?.looping??true});
  }else if(kind==="ConstantColor"||kind==="FadeColor"){
    const first=color(ref("Color")||ref("Color1")||"#ffffff");
    a=push({op:"color",a:first,b:ref("Color2")?color(ref("Color2")):first,
     period:kind==="FadeColor"?n("FadePeriod",1):0,phase:n("FadePhase"),sine:!!f.ColorFadeType});
  }else{
    a=input(main,0);
    if(a>=0&&(p?.combine||kind==="Combiner")){
     const c=p?.combine;
     const b=input("Material2",1),m=input("Mask",c?.mask??undefined);
     const rgb=n("CombineOperation",c?.rgb??2),alpha=n("AlphaOperation",c?.alpha??3);
     if(b<0||((rgb>=5||!alpha)&&m<0))throw Error("No surface input");
     a=mix(a,b,rgb,alpha,m<0?undefined:m,"Modulate2X" in f?f.Modulate4X?4:f.Modulate2X?2:1:c?.gain,Boolean(f.InvertMask??c?.invert));
    }
  }
  if(a<0)throw Error("No surface input");
  if(ref("Color")&&kind==="ColorModifier"){
    const tint=color(ref("Color"));
    a=mix(a,push({op:"color",a:tint,b:tint,period:0,phase:0,sine:false}),2,1);
  }
  const detail=input("Detail",undefined,[...uv,{type:"scale",scale:[n("DetailScale",1),n("DetailScale",1)],offset:[0,0]}]);
  if(detail>=0)a=mix(a,detail,2,3,undefined,2);
  const glow=input("SelfIllumination");
  if(glow>=0){
   const m=input("SelfIlluminationMask");
   a=mix(a,glow,5,3,m<0?undefined:m);
  }
  const op=input("Opacity",p?.opacity??undefined);
  if(op>=0)a=mix(a,op,0,4);
  return a;
 }
 visit(root,[]);
 return {ops,ids,partial,...(fallback?{fallback:true}:{}),...(replacement?{replacement}:{}),...(triggered?{triggered}:{}),...(channel?{channel}:{})};
}

export function effectiveGraph(g:Graph,plan:Plan|undefined,materials:Pick<Material,"id"|"graph">[]):Graph{
 const id=plan?.replacement;
 if(!id)return g;
 return materials.find(m=>m.id===id)?.graph??{...g,class:"Engine.Texture",fields:{Texture:id},texture:id,mode:"opaque",twoSided:true,alphaRef:undefined,program:undefined};
}

export const lightingKeys=["NormalMap","Specular","SpecularMap","SpecularityMask"];
export function channelPlan(root:Graph,id:string,materials:Material[]){
 return surfacePlan({...root,class:"Engine.Texture",texture:id,fields:{Texture:id},program:undefined},materials);
}
export function lightingPlans(root:Graph,materials:Material[]=[]):{normal?:Plan;specular?:Plan;mask?:Plan;emissive?:Plan;glow?:number[];power?:number;strength?:number}{
 const byId=new Map(materials.map(m=>[m.id,m.graph]));
 let g:Graph|undefined=root;
 const f:Fields={};
 const seen=new Set<Graph>();
 while(g){
   if(seen.has(g)||seen.size>=32)throw Error("Circular material reference");
   seen.add(g);
   const fields:Fields=g.fields??{};
   for(const k of [...lightingKeys,"SpecularPower","SpecularScale","SelfIllumination","SelfIlluminationMask","GlowColor","GlowScale"]){
     if(!(k in f)&&fields[k]!==undefined)f[k]=fields[k];
   }
   if(g.class==="Engine.GlowModifier")f.GlowColor??="#ffffff";
   g=byId.get(String(fields.Material??""));
 }
 const power=Number(f.SpecularPower??0),strength=Number(f.SpecularScale??0);
 if(!lightingKeys.some(k=>f[k])&&!power&&!strength&&!f.GlowColor&&!f.SelfIllumination)return {};
 const single=(id:Fields[string])=>id?channelPlan(root,String(id),materials):undefined;
 const specular=f.Specular&&f.SpecularMap
  ?surfacePlan({...root,class:"Engine.Combiner",program:undefined,fields:{
    Material1:f.Specular,Material2:f.SpecularMap,CombineOperation:2,AlphaOperation:3
  }},materials):single(f.Specular||f.SpecularMap);
 const emissive=f.SelfIllumination&&f.SelfIlluminationMask
  ?surfacePlan({...root,class:"Engine.Combiner",program:undefined,fields:{Material1:f.SelfIllumination,Material2:f.SelfIlluminationMask,CombineOperation:2,AlphaOperation:3}},materials)
  :single(f.SelfIllumination);
 const tint=String(f.GlowColor||"#ffffff");
 const glow=[1,3,5].map(i=>(parseInt(tint.slice(i,i+2),16)/255)**2.2*Math.max(0,Number(f.GlowScale??1)));
 return {...(emissive||f.GlowColor?{emissive,glow}:{}),normal:single(f.NormalMap),specular,mask:single(f.SpecularityMask),power,strength};
}
