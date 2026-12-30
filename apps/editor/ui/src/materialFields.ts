import type {Fields,Graph,Material,Texture} from "./api";

const order=["Diffuse","Opacity","Specular","SpecularityMask","SelfIllumination","SelfIlluminationMask","Detail","DetailScale","OutputBlending","TwoSided","Wireframe","PerformLightingOnSpecularPass","TreatAsTwoSided","ZWrite","AlphaTest","AlphaRef","NormalMap","BumpOffsetScaleFactor","BumpOffsetBiasFactor","SpecularMap","SpecularPower","SpecularScale"];
function primary(f:Fields){
 return ["Texture","Material","Diffuse","BackGroundTexture","OnlyTestTexture","Material1","Material0","Face0","SourceTexture"].find(k=>k in f);
}
export function properties(g:Graph,schema:Fields):Fields {
 const f:Fields={};
 if(g.class==="Engine.Shader")for(const k of order)if(k in schema)f[k]=schema[k];
 Object.assign(f,schema);
 const p=g.program;
 const id=(i?:number|null)=>i==null?"":p?.layers[i]?.texture??"";
 const first=primary(f);
 if(first&&g.class!=="Engine.UserDefinableMaterial")f[first]=g.texture;
 if("Opacity" in f)f.Opacity=id(p?.opacity)||(g.opacity?g.texture:"");
 if(p?.combine&&"Material2" in f)Object.assign(f,{Material2:id(1),Mask:id(p.combine.mask),CombineOperation:p.combine.rgb,AlphaOperation:p.combine.alpha,InvertMask:p.combine.invert,Modulate2X:p.combine.gain===2,Modulate4X:p.combine.gain===4});
 if(p?.sequence.length&&"Loop" in f){
  f.Loop=p.looping;
  p.sequence.forEach((s,i)=>Object.assign(f,{["Material"+i]:id(s.layer),["Seconds"+i]:s.seconds,["Fade"+i]:s.fade}));
 }
 for(const k of ["TwoSided","RenderTwoSided","bTwoSided"])if(k in f)f[k]=g.twoSided;
 if("AlphaRef" in f)f.AlphaRef=g.alphaRef??0;
 for(const k of ["AlphaTest","bMasked"])if(k in f)f[k]=g.mode==="mask";
 if("FrameBufferBlending" in f)f.FrameBufferBlending=g.mode==="blend"?2:0;
 if("bAlphaTexture" in f)f.bAlphaTexture=g.mode==="blend";
 if("OutputBlending" in f)f.OutputBlending=g.mode==="blend"&&!f.Opacity?3:0;
 return {...f,...g.fields};
}

export function connect(g:Graph,fields:Fields,images:Texture[],materials:Material[]):Graph{
 const first=g.class==="Engine.UserDefinableMaterial"?["Material","Diffuse","BackGroundTexture","OnlyTestTexture"].find(k=>fields[k]):primary(fields);
 const target=first?String(fields[first]):"";
 const texture=images.find(t=>t.id===target)??materials.find(m=>m.id===target)?.graph;
 const id=texture?("texture" in texture?texture.texture:texture.id):target===g.texture?g.texture:"";
 const input=texture?("input" in texture?texture.input:texture.source):id?g.input:"";
 const mode:Graph["mode"]=fields.AlphaTest||fields.bMasked||fields.OutputBlending===1?"mask":
 fields.bAlphaTexture||fields.Opacity||fields.AlphaBlend||fields.OutputBlending||fields.FrameBufferBlending?"blend":"opaque";
 const next={...g,uv:g.class==="Engine.TexCoordSource"?Number(fields.SourceChannel??0):g.uv,fields,texture:id,input,mode,opacity:!!fields.Opacity,
   twoSided:Boolean(fields.TwoSided??fields.bTwoSided??fields.RenderTwoSided??g.twoSided),
   alphaRef:mode==="mask"?Number(fields.AlphaRef??128):undefined};
 if(g.program){
   const resolve=(key:string)=>materials.find(m=>m.id===key)?.graph.texture??key;
   const p=structuredClone(g.program);
   p.layers[0].texture=id;p.layers[0].input=input;
   if(g.class==="Engine.Cubemap")p.layers.forEach((l,i)=>{const face=fields["Face"+i];if(face)l.texture=resolve(String(face))});
   if(p.combine&&fields.Material2){
     p.layers[1].texture=resolve(String(fields.Material2));
     Object.assign(p.combine,{rgb:fields.CombineOperation,alpha:fields.AlphaOperation,gain:fields.Modulate4X?4:fields.Modulate2X?2:1,invert:fields.InvertMask});
   }
   if(p.sequence.length&&"Loop" in fields){
     p.looping=!!fields.Loop;
     p.sequence.forEach((s,i)=>{s.seconds=Number(fields["Seconds"+i]);s.fade=!!fields["Fade"+i];p.layers[s.layer].texture=resolve(String(fields["Material"+i]))});
   }
   next.program=p;
 }
 return next;
}

const storedOnly=new Set(["PerformLightingOnSpecularPass","BumpOffsetScaleFactor","BumpOffsetBiasFactor",
 "RetriggerAction","TexCoordSource","OverrideTexModifier","SparkType"]);
export function previewLimitation(key:string){
 if(storedOnly.has(key))return "Saved without preview";
 if(key==="SparksLimit")return "Frequency takes priority";

 return "";
}
