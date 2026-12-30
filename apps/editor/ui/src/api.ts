export type Fields=Record<string,string|boolean|number>;
export type Program={
 layers:{channel?:number;texture:string;input:string;transforms:Record<string,unknown>[]}[];
 combine:{rgb:number;alpha:number;gain:number;invert:boolean;mask:number|null}|null;
 opacity:number|null;sequence:{layer:number;seconds:number;fade:boolean}[];looping:boolean;omitted:string[];
};
export type DisplaySettings={mode:Graph["mode"];alphaRef:number;twoSided:boolean};
export type TextureDisplay={source:DisplaySettings;custom?:DisplaySettings};
export const defaultDisplay:TextureDisplay={source:{mode:"opaque",alphaRef:128,twoSided:false}};
export function displayProps(value:DisplaySettings){
 return {mode:value.mode,alphaRef:value.mode==="mask"?value.alphaRef:undefined,twoSided:value.twoSided};
}
export type SurfaceRef={kind:"none"}|{kind:"material"|"texture";id:string};
export function surface(id:string,materials:Material[],images:Texture[],modes:Library["textureModes"]):{ref:SurfaceRef;graph:Graph|null}|undefined{
 if(!id)return;
 if(id==="none")return {ref:{kind:"none"},graph:null};
 const material=materials.find(m=>m.id===id);
 if(material)return {ref:{kind:"material",id},graph:material.graph};
 const image=images.find(t=>t.id===id);
 if(image?.digest)return {ref:{kind:"texture",id},graph:{
 source:image.source,input:image.source,file:"",reference:0,object:image.source.split(":").at(-1)??image.name,
 class:"Engine.Texture",texture:id,...displayProps(modes?.[id]?.custom??modes?.[id]?.source??defaultDisplay.source),uv:0,opacity:false
 }};
}
export type Graph = {
  fields?:Fields;program?:Program;source:string; file:string; reference:number; object:string; class:string;
  texture:string; input:string; mode:"mask"|"blend"|"opaque"; twoSided:boolean; cloth?:boolean; uv:number; alphaRef?:number; opacity?:boolean;
};
export type Material = {digest:string;id:string; name:string; path:string; modified:boolean; graph:Graph};
export type Socket={name:string;bone:string|null;position:number[];rotation:number[];scale:number[]};
export type MeshSettings={skeletal_lods?:string[];sockets?:Socket[];collision:"none"|"bounds"|"triangles"|"original";overrides:Record<string,boolean>;hull:number[][][];original:(string|null)[];flags:Record<string,boolean>;numbers:Record<string,number>;distances:(number|null)[]};
export type BodyProfile={column:number;body:string;face:number;hair:number[];chest:number[];legs:number[];feet:number[];hands:number[]};
export type Model = {
  summary?:boolean;boneCount?:number;hasHead?:boolean;
  profile?:BodyProfile;
  bones?:string[];skeleton?:number[][];
  settings:MeshSettings;
  lods?:string[];
  original_slots?:Record<number,Graph|null>;assignments?:Record<number,SurfaceRef>;slot_numbers?:number[];source_materials?:Record<number,string>;
  slots?: (Graph|null)[];
  id: string; name: string; path: string; bytes: number; modified: boolean;
  vertices: number; triangles: number; sections: number;
};
export type Texture = {
  id: string; name: string; path: string; modified: boolean; digest: string; source: string;
};
export type SoundSettings={category:string;volume:number;pitch:number;repeat:boolean;spatial:boolean;near:number;far:number;priority:number;loading:string};
export type Sound={settings:SoundSettings;audio:true;id:string;name:string;source:string;path:string;bytes:number;modified?:boolean};
export type Asset = Model | Texture | Material | Sound;
export function isSound(a:Asset):a is Sound{return "audio" in a}
export function isMaterial(asset: Asset): asset is Material {return "graph" in asset;}
export function isModel(asset: Asset): asset is Model {return "vertices" in asset;}
import {surfacePlan,lightingPlans,effectiveGraph} from "./surfacePlan.ts";
export function bindings(model?: Model,materials:Material[]=[]) {
  // Binding results are valid only within this immutable library snapshot.
  const cache=new Map<string,object>();
  return JSON.stringify((model?.slots??[]).map(s=>{
   if(!s)return null;
   const existing=s.source&&cache.get(s.source);
   if(existing)return existing;
   try{
    const original=s,plan=surfacePlan(s,materials);
    s=effectiveGraph(s,plan,materials);
    const light=lightingPlans(s,materials);
    const fb=Number(s.fields?.FrameBufferBlending??0),ob=Number(s.fields?.OutputBlending??0);
    const mode=fb===7||ob===4?"hidden":s.mode==="mask"?"mask":fb===8||fb===6||ob===5?"add":fb===1||ob===2?"multiply":s.mode;
    const maps=[plan,light.normal,light.specular,light.mask,light.emissive];
    const channels=maps.map(p=>p?.channel===1);
    const result={plan,...light,...(original.cloth?{cloth:true}:{}),...(s.fields?.Wireframe?{wireframe:true}:{}),...(maps.some(p=>p?.triggered)?{triggered:true}:{}),...(channels.some(Boolean)?{channels}:{}),mode,zWrite:s.fields?.ZWrite,zTest:s.fields?.ZTest,twoSided:s.twoSided||!!s.fields?.TreatAsTwoSided,alphaRef:s.alphaRef};if(original.source)cache.set(original.source,result);return result;}
   catch{return null}
  }));
}
export function isTexture(asset: Asset): asset is Texture { return "digest" in asset && !isMaterial(asset); }
export function assetKey(asset: Asset) { return isTexture(asset) ? "texture:"+asset.id : isMaterial(asset) ? "material:"+asset.id : asset.id; }
export function textureUrl(asset: Texture) {
  return `/assets/textures/${encodeURIComponent(asset.id)}.png?v=${encodeURIComponent(asset.digest)}`;
}
export type Clip={version:number;frames:string[];timing:Record<string,unknown>[];fps:number|null;loopStart:number|null};
export type Library = {modelCount?:number;soundCount?:number;choices?:{id:string;name:string;triangles:number}[];textureModes?:Record<string,TextureDisplay>;sounds?:Sound[]; textureAnimations?:Record<string,Clip>; materialSchema?:Record<string,Fields>; folders: string[]; models: Model[]; materials?:Material[] };
export function parent(path: string) {
  return path.slice(0, Math.max(0, path.lastIndexOf("/")));
}

export function parseLibrary(data: unknown): Library {
  const result = data as Partial<Library> & { version?: number } | null;
  if (result?.version !== 2 || !Array.isArray(result.models) || !Array.isArray(result.folders))
    throw Error(tr("Unsupported library format"));
  const folders = new Set(result.folders);
  if (folders.size !== result.folders.length || result.folders.some(path =>
    typeof path !== "string" || path.includes("\\") || path.split("/").some(part => !part || part.startsWith(".")) ||
    (parent(path) && !folders.has(parent(path))))) throw Error(tr("Invalid folder tree"));
  const ids = new Set<string>();
  for (const model of result.models) {
    if (!model || typeof model.id !== "string" || !/^[a-z0-9-]{1,64}$/.test(model.id) ||
        ids.has(model.id) || typeof model.name !== "string" || !model.name.trim() ||
        typeof model.path !== "string" || !folders.has(parent(model.path)) ||
        typeof model.modified !== "boolean" ||
        ![model.bytes, model.vertices, model.triangles, model.sections].every(n => Number.isSafeInteger(n) && n > 0))
      throw Error(tr("Invalid model metadata"));
    ids.add(model.id);
  }
  for (const material of result.materials ?? []) {
    if (!/^mat-[a-f0-9]{32}$/.test(material.id) || !folders.has(parent(material.path)) ||
        (!material.graph || (material.graph.texture!=="" && !/^tex-[a-f0-9]{32}$/.test(material.graph.texture))) || ids.has(material.id)) throw Error(tr("Invalid material graph"));
    ids.add(material.id);
  }
  return {modelCount:result.modelCount,soundCount:result.soundCount,choices:result.choices,textureModes:result.textureModes,sounds:result.sounds??[],textureAnimations:result.textureAnimations,materialSchema:result.materialSchema,folders: result.folders, models: result.models, materials:result.materials};
}

export async function getLibrary(signal: AbortSignal) {
  const response = await fetch("/api/v1/library", { signal, cache: "no-store" });
  if (!response.ok) throw Error(tr("Content Browser")+" · HTTP " + response.status);
  return parseLibrary(await response.json());
}

export function findAssets(models: Asset[], folder: string, query: string) {
  const term = query.trim().toLowerCase();
  return models.filter(m => term
    ? (!folder || m.path.startsWith(folder + "/")) &&
      [m.name,m.id,m.path].some(s => s.toLowerCase().includes(term))
    : parent(m.path) === folder);
}

import {tr} from "./locale.ts";
