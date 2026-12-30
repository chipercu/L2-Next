import test from "node:test";
import assert from "node:assert/strict";
import { assigned, chord, decode, defaults, encode } from "../src/settings.ts";

test("settings round trip", () => {
  const keys = { ...defaults, reload_css: "Shift+K" };
  assert.deepEqual(decode(encode(keys)), keys);
  assert.equal(assigned(keys,"Shift+K"),"reload_css");
  assert.equal(assigned(keys,""),undefined);
});

test("reject missing, duplicated and invalid assignments", () => {
  const raw = encode(defaults);
  for (const bad of ["", raw + "rotate=\n", raw.replace("settings=", "reload_css="),
    raw.replace("settings=", "settings=F8"), raw.replace("F8", "F13"),
    raw.replace("F8", "A=B"), raw.replace("F8", "Ctrl+Ctrl+K")]) {
    assert.equal(decode(bad), null);
  }
});

test("physical key mapping ignores auto-repeat and composition", () => {
  const e = { code: "KeyK", shiftKey: true, ctrlKey: true };
  assert.equal(chord(e), "Ctrl+Shift+K");
  assert.equal(chord({ ...e, repeat: true }), "");
  assert.equal(chord({ ...e, isComposing: true }), "");
  assert.equal(chord({ code: "Digit5", metaKey: true }), "Super+5");
  assert.equal(chord({ code: "AltLeft" }), "");
});

import { assetKey, bindings, textureUrl, findAssets, parent, parseLibrary } from "../src/api.ts";
import { layout, consoleHeight, decodeProfiles } from "../src/layout.ts";

test("reset and damaged profiles stay isolated", () => {
  assert.deepEqual(decodeProfiles(null), {});
  assert.deepEqual(decodeProfiles('{"world":{},"model":{"consoleBelow":true}}'),
    { world: {}, model: { consoleBelow: true } });
  assert.deepEqual(decodeProfiles('{"world":null,"model":{"right":295,"left":-1,"consoleBelow":"no"}}'),
    { world: {}, model: { right: 295 } });
  assert.deepEqual(decodeProfiles("{"), {});
});

test("compact fallback leaves the saved console split intact", () => {
  const pinned = { consoleBelow: true, consoleHeight: 450 };
  assert.equal(consoleHeight({}, 1440, 900), 0);
  assert.equal(consoleHeight(pinned, 460, 900), 0);
  assert.equal(consoleHeight(pinned, 800, 390), 0);
  assert.equal(consoleHeight(pinned, 800, 520), 240);
  assert.equal(consoleHeight(pinned, 1440, 900), 450);
});

test("layout respects the viewport, handles invalid preferences and tiny screens", () => {
  assert.deepEqual(layout({}, 1440, 900), { left: 230, right: 317, bottom: 216 });
  assert.deepEqual(layout({}, 2560, 1440), { left: 240, right: 320, bottom: 240 });
  const custom = {left: 300, right: 440, bottom: 310};
  assert.deepEqual(layout(custom, 1920, 1080), custom);
  assert.deepEqual(layout({left: NaN, right: -1}, 1440, 900), layout({}, 1440, 900));
  assert.deepEqual(layout({}, 320, 280), {left: 0, right: 0, bottom: 0});
  for (const width of [600, 900, 1200, 1920]) {
    const current = layout({left: 9999, right: 9999, bottom: 9999}, width, 640);
    assert.ok(width - current.left - current.right >= 260);
    assert.ok(current.bottom <= 352);
  }
});

test("catalog distinguishes empty folders, scoped search and duplicate names", () => {
  const model = { id: "a", name: "Куб", path: "models/group/a.glb", bytes: 128, modified: false,
    vertices: 4, triangles: 2, sections: 1 };
  const parse = (...models: unknown[]) => parseLibrary({version: 2, folders: ["models","models/group","textures"], models});
  const other = { ...model, id: "b", path:"models/b.glb" };
  const { models } = parse(model, other);
  assert.equal(parent("models/group"), "models");
  assert.deepEqual(findAssets(models,"models",""), [other]);
  assert.deepEqual(findAssets(models,"textures",""), []);
  assert.deepEqual(findAssets(models,"models/group"," КУБ "), [model]);
  assert.deepEqual(findAssets(models,"","куб"), models);
  assert.deepEqual(parseLibrary({version:2,folders:[],models:[]}).models, []);
  assert.throws(() => parseLibrary({version:2,folders:["missing/child"],models:[]}));
  assert.throws(() => parse(model, model));
  assert.throws(() => parse({ ...model, id: "../asset" }));
  assert.throws(() => parse({ ...model, path: "unknown/a.glb" }));
  assert.throws(() => parse({ ...model, triangles: 0 }));
});

import { translate, initialLanguage } from "../src/locale.ts";

test("Russian is the default even with unavailable storage",()=>{
  assert.equal(initialLanguage(),"ru");
  assert.equal(translate("Source Catalog","ru"),"Каталог ресурсов");
  assert.equal(translate("Disconnect","ru"),"Отключить");
  assert.equal(translate("Настройки","en"),"Settings");
  assert.equal(translate("Engine.StaticMesh","ru"),"Engine.StaticMesh");
  assert.equal(translate("constructor","ru"),"constructor");
});

import { packageTree } from "../src/packageTree.ts";

test("package tree keeps host indices, nested folders and unreadable packages",()=>{
  const input=["Textures/A10.utx","Textures/a2.utx","Maps/X.unr","Textures/Sub/a2.utx","Root.u"].map(file=>({file,direct:false}));
  const groups=packageTree(input,"");
  assert.equal(groups.flatMap(([,rows])=>rows).length,5);
  const rows=groups.find(([folder])=>folder==="Textures")![1];
  assert.equal(rows[0],input[1]);
  assert.equal(input[0].file,"Textures/A10.utx");
  assert.equal(packageTree(input," A2 ")[0][1][0],input[1]);
  assert.equal(packageTree(input,"textures\\sub")[0][1][0],input[3]);
  assert.equal(packageTree(input,"absent").length,0);
});

test("model and texture documents keep separate identities across index updates", () => {
  const mesh = {id:"abc", name:"Wall", path:"models/Wall.glb", modified:false,
    vertices:3, triangles:1, sections:1, bytes:100};
  const image = {id:"abc", name:"Wall", path:"textures/Wall.png", modified:false,
    digest:"001", source:"Textures/Wall.utx"};
  const edited = {...image, digest:"002", modified:true};
  assert.notEqual(assetKey(mesh), assetKey(image));
  assert.equal(assetKey(image), assetKey(edited));
  assert.notEqual(textureUrl(image), textureUrl(edited));
  assert.deepEqual(findAssets([mesh,image],"textures",""), [image]);
  assert.deepEqual(findAssets([mesh,image],"","wall"), [mesh,image]);
});

test("model bindings preserve missing slots and source alpha thresholds", () => {
  const graph={source:"A#Tree",file:"A.utx",reference:9,object:"A.Tree",class:"Engine.Shader",
    texture:"tex-"+"1".repeat(32),input:"A#Leaf",mode:"mask" as const,twoSided:true,uv:0,alphaRef:10};
  const model={id:"mesh",name:"tree",modified:false,path:"models/tree.glb",vertices:3,
    triangles:1,sections:2,bytes:1024,slots:[null,graph]};
  assert.deepEqual(JSON.parse(bindings(model)), [null,{plan:{ids:[graph.texture],ops:[{op:"map",index:0,pixels:[],uv:[]}],partial:false},mode:"mask",twoSided:true,alphaRef:10}]);
  assert.equal(bindings(), "[]");
});

import {properties,connect,previewLimitation} from "../src/materialFields.ts";
import type {Graph,Texture} from "../src/api.ts";
test("shader inputs keep their roles when keys are sorted",()=>{
 const graph={class:"Engine.Shader",texture:"old",input:"src",mode:"opaque",twoSided:false} as Graph;
 const image={id:"new",source:"updated"} as Texture;
 const f=properties(graph,{Detail:"",Diffuse:"",Opacity:"",Specular:"",TwoSided:false,AlphaTest:false});
 assert.equal(f.Diffuse,"old");
 assert.equal(f.Detail,"");
 const edited=connect(graph,{...f,Diffuse:"new",AlphaTest:true},[image],[]);
 assert.equal(edited.texture,"new");
 assert.equal(edited.input,"updated");
 assert.equal(edited.mode,"mask");
 assert.equal(graph.texture,"old");
});

import {surfacePlan,lightingPlans} from "../src/surfacePlan.ts";
import type {Material} from "../src/api.ts";
test("nested UV, shared texture and independent mask",()=>{
 const tex="tex-"+"a".repeat(32);
 const child={id:"mat-pan",graph:{class:"Engine.TexPanner",texture:tex,fields:{Material:tex,PanRate:2}}} as unknown as Material;
 const root={class:"Engine.Combiner",texture:tex,fields:{Material1:child.id,Material2:tex,Mask:tex,CombineOperation:5}} as Graph;
 const plan=surfacePlan(root,[child]);
 assert.deepEqual(plan.ids,[tex]);
 assert.deepEqual(plan.ops[0].uv,[{type:"pan",speed:[2,0]}]);
 assert.deepEqual(plan.ops[1].uv,[]);
 assert.equal(plan.ops[3].mask,2);
 child.graph.fields!.Material=child.id;
 assert.throws(()=>surfacePlan(root,[child]),/Circular/);
});
test("imported layer transformations are retained and UV zero is rejected",()=>{
 const tex="tex-"+"b".repeat(32);
 const g={class:"Engine.Shader",texture:tex,program:{layers:[{texture:tex,transforms:[{type:"pan",speed:[0.5,0]}]}],sequence:[],omitted:[]}} as unknown as Graph;
 assert.deepEqual(surfacePlan(g).ops[0].uv,g.program!.layers[0].transforms);
 assert.throws(()=>surfacePlan({...g,class:"Engine.TexScaler",fields:{UScale:0}}),/UV/);
});

test("separate normal, specular tint and alpha mask bindings",()=>{
 const a="tex-"+"1".repeat(32),b="tex-"+"2".repeat(32);
 const root={class:"Engine.Shader",texture:a,fields:{Diffuse:a}} as Graph;
 assert.deepEqual(lightingPlans(root),{});
 const parts=lightingPlans({...root,fields:{Diffuse:a,NormalMap:b,Specular:a,SpecularMap:b,
  SpecularityMask:a,SpecularScale:1.5,SpecularPower:64}});
 assert.deepEqual(parts.normal?.ids,[b]);
 assert.deepEqual(parts.specular?.ids,[a,b]);
 assert.equal(parts.specular?.ops.at(-1)?.rgb,2);
 assert.deepEqual(parts.mask?.ids,[a]);
 assert.equal(parts.strength,1.5);
 assert.equal(parts.power,64);
});

import {stepZoom} from "../src/zoom.ts";
test("zoom steps from fit and original size stay bounded",()=>{
 assert.equal(stepZoom(.91,true),1);
 assert.equal(stepZoom(1,false),.75);
 assert.equal(stepZoom(1,true),1.25);
 assert.equal(stepZoom(32,true),32);
 assert.equal(stepZoom(1/64,false),1/64);
});

import {reflectionUV} from "../src/environment.ts";
test("reflection direction at center, equator and rim",()=>{
 assert.deepEqual(reflectionUV(0,0,true),[.5,.5]);
 assert.ok(Math.abs(reflectionUV(Math.SQRT1_2,0,true)[0]-.75)<1e-6);
 assert.deepEqual(reflectionUV(1,0,false),[1,.5]);
});
test("UV1 nested reference and mixed surface sampling",()=>{
 const tex="tex-"+"a".repeat(32);
 const child={id:"mat-uv",graph:{class:"Engine.TexCoordSource",texture:tex,fields:{Material:tex,SourceChannel:1}}} as unknown as Material;
 const root={class:"Engine.Shader",texture:tex,fields:{Diffuse:child.id}} as Graph;
 assert.equal(surfacePlan(root,[child]).channel,1);
 const mixed=surfacePlan({...root,fields:{Diffuse:child.id,Opacity:tex}},[child]);assert.equal(mixed.ops[0].second,true);assert.equal(mixed.ops[1].second,undefined);
 const light=lightingPlans({...root,fields:{NormalMap:child.id}},[child]);
 assert.equal(light.normal?.channel,1);
});

test("cube requires all faces and shares repeated sources",()=>{
 const id="tex-"+"3".repeat(32);
 const g={class:"Engine.Cubemap",fields:{Face0:id}} as Graph;
 assert.throws(()=>surfacePlan(g),/Missing cube faces/);
 const plan=surfacePlan({...g,fields:Object.fromEntries(Array.from({length:6},(_,i)=>["Face"+i,id]))});
 assert.equal(plan.partial,false);
 assert.deepEqual(plan.ops,[{op:"environment",faces:[0,0,0,0,0,0]}]);
 assert.deepEqual(plan.ids,[id]);
});
test("fire binds the palette and source parameters",()=>{
 const id="tex-"+"4".repeat(32);
 const p=surfacePlan({class:"Fire.FireTexture",fields:{Material:id,FX_Area:24,FX_Frequency:16,FX_Phase:10}} as Graph);
 assert.deepEqual(p.ids,[id]);
 assert.deepEqual(p.ops[0].effect,[24,16,10]);
 assert.equal(p.ops[0].palette,0);
});
test("fire without an input remains procedural",()=>{
 const plan=surfacePlan({class:"Fire.FireTexture",fields:{Heat:45}} as Graph);
 assert.equal(plan.ops[0].heat,45);
 assert.equal(plan.ids.length,0);
});

import {readProgress} from "../src/importProgress.ts";
test("import stream handles partial UTF-8 records and a final report",async()=>{
 const bytes=new TextEncoder().encode('{"step":"objects","name":"\u0410","done":0,"total":1}\n{"digest":"ok","report":{},"files":1}\n');
 const stream=new ReadableStream({start(c){for(const v of bytes)c.enqueue(Uint8Array.of(v));c.close()}});
 const events:string[]=[];
 const result=await readProgress(new Response(stream),p=>events.push(p.name),s=>s);
 assert.deepEqual(events,["\u0410"]);
 assert.equal(result.files,1);
 await assert.rejects(readProgress(new Response('{"error":"blocked"}'),()=>{},s=>s),/blocked/);
 await assert.rejects(readProgress(new Response(""),()=>{},s=>s),/interrupted/);
});

test("vertex color reads mesh data, custom material prefers the background",()=>{
 const id="tex-"+"3".repeat(32), other="tex-"+"4".repeat(32);
 const vertex=surfacePlan({class:"Engine.VertexColor",fields:{}} as Graph);
 assert.equal(vertex.ops[0].op,"vertex");
 const custom=surfacePlan({class:"Engine.UserDefinableMaterial",fields:{BackGroundTexture:id,OnlyTestTexture:other}} as Graph);
 assert.deepEqual(custom.ids,[id]);
 assert.equal(custom.partial,true);
 const wet=surfacePlan({class:"Fire.WetTexture",fields:{SourceTexture:id,WaveAmp:5}} as Graph);
 assert.equal(wet.ops[0].ripple,5);
});

import { reconcileTextures } from "../src/textureIndex.ts";

test("unchanged texture polls preserve preview dependencies and real changes propagate", () => {
  const row = {id:"a",name:"A",source:"pack.A",path:"textures/pack/A.png",modified:false,digest:"1"};
  const current = [row];
  assert.equal(reconcileTextures(current, [{...row}]), current);
  for (const patch of [{digest:"2"}, {modified:true}, {path:"other"}, {source:"pack.B"}, {name:"B"}, {id:"b"}]) {
    const next = [{...row,...patch}];
    assert.equal(reconcileTextures(current, next), next);
  }
  assert.deepEqual(reconcileTextures(current, []), []);
  assert.equal(reconcileTextures([], current), current);
});

test("FinalBlend keeps nested shader lighting, emission and triggered UV timing",()=>{
 const tex="tex-"+"a".repeat(32);
 const pan={id:"pan",graph:{class:"Engine.TexPannerTriggered",fields:{Material:tex,StopAfterPeriod:3}}} as Material;
 const shader={id:"shader",graph:{class:"Engine.Shader",fields:{Diffuse:"pan",Specular:tex,NormalMap:tex,SpecularityMask:tex,SelfIllumination:tex}}} as Material;
 const root={class:"Engine.FinalBlend",fields:{Material:"shader"}} as Graph;
 const light=lightingPlans(root,[shader,pan]);
 for(const p of [light.normal,light.specular,light.mask,light.emissive])assert.deepEqual(p?.ids,[tex]);
 const plan=surfacePlan(root,[shader,pan]);
 assert.equal(plan.triggered,true);
 assert.deepEqual(plan.ops[0].gates,[[0,3]]);
});

import {materialLinks} from "../src/materialLinks.ts";
test("material links traverse shared inputs and nested consumers once",()=>{
 const list=["mat-a","mat-b","mat-c","mat-d"].map((id,i)=>({id,graph:{fields:{Material:["mat-b","mat-c","tex-1","mat-a"][i]}}})) as Material[];
 const result=materialLinks("mat-b",list[1].graph,list);
 assert.deepEqual([...result.inputs],["mat-c","tex-1"]);
 assert.deepEqual([...result.users],["mat-a","mat-d"]);
});

import {readFileSync} from "node:fs";
test("audit material property propagation into model bindings",()=>{
 const schema=JSON.parse(readFileSync(new URL("../../host/src/library/material-fields.json",import.meta.url),"utf8"));
 const images=["a","b"].map(x=>({id:"tex-"+x.repeat(32),source:x} as Texture));
 const missing=new Map<string,number>();
 let total=0;
 for(const [kind,defs] of Object.entries(schema)){
  const g={class:kind,fields:{},texture:"",input:"",source:"audit",mode:"opaque",uv:0,twoSided:false} as Graph;
  const base=properties(g,defs as NonNullable<Graph["fields"]>);
  for(const k in base)if(base[k]==="")base[k]=images[0].id;
  for(const [k,v] of Object.entries(base)){
   total++;
   const fields={...base};
   if(k==="AlphaRef")fields.AlphaTest=true;
   if(k==="Opacity"||k==="AlphaBlend")fields.AlphaTest=false;
   if(k==="TreatAsTwoSided")fields.TwoSided=false;
   if(k==="OnlyTestTexture"||k==="BackGroundTexture"||k==="Diffuse"&&kind==="Engine.UserDefinableMaterial"){
    fields.Material="";if(k!=="Diffuse")fields.Diffuse="";
    if(k==="OnlyTestTexture")fields.BackGroundTexture="";
   }
   if(k==="FallbackMaterial"||k==="DefaultMaterial")for(const key in fields)if(typeof fields[key]==="string"&&String(fields[key]).startsWith("tex-"))fields[key]="";
   function plan(value:string|number|boolean){
    const graph=connect(g,{...fields,[k]:value},images,[]);
    const p=JSON.parse(bindings({slots:[graph]} as import("../src/api.ts").Model))[0];
    if(p)delete p.plan.partial;
    return JSON.stringify(p);
   }
   const alt=typeof v==="boolean"?!v:typeof v==="number"?(v===1?(/SourceChannel/.test(k)?0:2):1):v.startsWith("#")?"#127a48":images[1].id;
   const unchanged=plan(v)===plan(alt);
   if((k==="FallbackMaterial"||k==="DefaultMaterial")&&["Engine.ConstantColor","Engine.FadeColor","Engine.VertexColor","Fire.FireTexture"].includes(kind)){
    assert.notEqual(plan(v),"null");
    assert.ok(unchanged,kind+" must keep a valid procedural surface");
    continue;
   }
   assert.equal(unchanged,!!previewLimitation(k),kind+"."+k);
   if(unchanged)missing.set(k,(missing.get(k)??0)+1);
  }
 }
 console.log("Binding audit",total,JSON.stringify(Object.fromEntries(missing)));
 assert.equal(total,213);
});

test("fallback rolls back failed branches and preserves parent UV",()=>{
 const a="tex-"+"a".repeat(32),b="tex-"+"b".repeat(32);
 const child={id:"mat-x",graph:{class:"Engine.Combiner",fields:{Material1:a,FallbackMaterial:"mat-missing",DefaultMaterial:b}}} as Material;
 const root={class:"Engine.TexPanner",fields:{Material:child.id,PanRate:4}} as Graph;
 const p=surfacePlan(root,[child]);
 assert.deepEqual(p.ids,[b]);
 assert.equal(p.ops.length,1);
 assert.equal(p.fallback,true);
 assert.equal(p.replacement,undefined);
 assert.deepEqual(p.ops[0].uv,[{type:"pan",speed:[4,0]}]);
});
test("fallback precedence, cycle detection, original diagnostic and render flags",()=>{
 const a="tex-"+"a".repeat(32),b="tex-"+"b".repeat(32);
 const root={class:"Engine.Cubemap",source:"original",mode:"mask",fields:{Face0:a,FallbackMaterial:b,DefaultMaterial:a}} as Graph;
 assert.deepEqual(surfacePlan(root).ids,[b]);
 const bound=JSON.parse(bindings({slots:[root]} as import("../src/api.ts").Model))[0];
 assert.equal(bound.mode,"opaque");
 assert.throws(()=>surfacePlan({...root,fields:{FallbackMaterial:"mat-lost"}}),/Missing cube faces/);
 const loop={...root,fields:{FallbackMaterial:"mat-self",DefaultMaterial:b}};
 assert.throws(()=>surfacePlan(loop,[{id:"mat-self",graph:loop} as Material]),/Circular/);
 const good={class:"Engine.Texture",fields:{Texture:a,FallbackMaterial:b}} as Graph;
 assert.deepEqual(surfacePlan(good).ids,[a]);
});

test("texture edge modes survive nested panning without changing detail sampling",()=>{
 const tex="tex-"+"a".repeat(32);
 for(const [UClampMode,VClampMode] of [[1,0],[0,1],[1,1]]){
   const child={id:"mat-texture",graph:{class:"Engine.Texture",fields:{Texture:tex,UClampMode,VClampMode,Detail:tex}}} as Material;
   const plan=surfacePlan({class:"Engine.TexPanner",fields:{Material:child.id,PanRate:2}} as Graph,[child]);
   assert.deepEqual(plan.ops[0].clamp,[!!UClampMode,!!VClampMode]);
   assert.equal(plan.ops[1].clamp,undefined);
   assert.deepEqual(plan.ids,[tex]);
 }
});
