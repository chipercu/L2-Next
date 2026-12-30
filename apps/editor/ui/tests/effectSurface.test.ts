import test from "node:test";
import assert from "node:assert/strict";
import {renderSections} from "../src/effectSurface.ts";
import type {Graph} from "../src/api.ts";

const texture="tex-"+"1".repeat(32),mask="tex-"+"2".repeat(32);
function node(id:string,name:string,fields:Graph["fields"]){
 return {id,graph:{class:"Engine."+name,fields,texture:"",mode:"blend",uv:0} as Graph};
}
test("effect compiles an indirect env panner and independent opacity map",()=>{
 const graphs=[node("shader","Shader",{Diffuse:"mix",Opacity:mask}),
  node("mix","Combiner",{Material1:mask,Material2:"env",CombineOperation:3}),
  node("env","TexEnvMap",{Material:"pan"}),node("pan","TexPanner",{Material:texture})];
 const slots=renderSections([{name:"ice",slot:3,texture:"",graphs}]);
 const plan=slots?.[0].binding?.plan;
 assert.deepEqual(plan?.ids,[mask,texture]);
 assert.deepEqual(plan?.ops.map(o=>o.op),["map","color","mix","map","mix"]);
 assert.deepEqual(slots?.[0].environment,{texture,camera:false,speed:[1,0],add:true});
 assert.equal(plan?.ops.at(-1)?.alpha,4);
 assert.equal(plan?.partial,true);
 assert.equal("graphs" in slots![0],false);
});
test("broken particle input falls back to the section without affecting its neighbours",()=>{
 const slot={name:"a",slot:0,texture};
 const slots=renderSections([{...slot,graphs:[node("a","Shader",{Diffuse:"a"})]}, {...slot,slot:1,animation:{frames:[texture,mask],loopStart:0,fps:8}}])!;
 assert.equal(slots[0].binding,undefined);
 assert.equal(slots[0].texture,texture);
 assert.equal(slots[1].animation?.fps,8);
});

test("camera space reflection and nested texture clocks use the compiled indices",()=>{
 const graphs=[node("env","TexEnvMap",{Material:texture,EnvMapType:1})];
 const seq={frames:[texture,mask],fps:5,loopStart:0};
 const [section]=renderSections([{slot:0,name:"ice",texture,graphs,sequences:{[texture]:seq,[mask]:seq}}])!;
 assert.deepEqual(section.environment,{texture,camera:true,speed:[0,0],add:false});
 assert.deepEqual(section.sequences,{"0":seq});
});

test("a cube on a particle keeps face order including repeated textures",()=>{
 const faces=[texture,mask,mask,texture,mask,texture];
 const graphs=[node("env","TexEnvMap",{Material:"cube",EnvMapType:1}),
   node("cube","Cubemap",Object.fromEntries(faces.map((id,i)=>["Face"+i,id])))];
 const [section]=renderSections([{slot:0,name:"ice",texture,graphs}])!;
 assert.deepEqual(section.environment,{texture,faces,camera:true,speed:[0,0],add:false});
 assert.equal(section.binding?.plan.ops[0].op,"color");
});

test("ice keeps its opacity path when a masked cube is connected to Specular",()=>{
 const ice="tex-"+"3".repeat(32);
 const graphs=[node("ice","Shader",{Diffuse:ice,Opacity:ice,Specular:"env",SpecularityMask:mask}),
  node("env","TexEnvMap",{Material:"cube"}),
  node("cube","Cubemap",Object.fromEntries(Array.from({length:6},(_,i)=>["Face"+i,texture])))];
 const [section]=renderSections([{slot:0,name:"ice",texture:ice,graphs}])!;
 assert.deepEqual(section.environment,{texture,faces:Array(6).fill(texture),camera:false,speed:[0,0],add:true,mask,specular:true});
 assert.deepEqual(section.binding?.plan.ids,[ice,texture,mask]);
 assert.equal(section.binding?.plan.ops.at(-1)?.alpha,4);
});

test("panning specular uses the mesh UV and preserves a separate mask",()=>{
 const graphs=[node("hammer","Shader",{Diffuse:mask,Specular:"pan",SpecularityMask:mask}),
  node("pan","TexPanner",{Material:texture,PanRate:0.2,PanDirection:16384})];
 const [slot]=renderSections([{slot:0,name:"hammer",texture,graphs}])!;
 assert.ok(slot.environment&&"meshUv" in slot.environment&&slot.environment.meshUv);
 assert.ok(Math.abs(slot.environment.speed[1]-0.2)<1e-6);
 assert.equal(slot.binding?.plan.ops.length,1);
 assert.deepEqual(slot.binding?.plan.ids,[mask,texture]);
});
test("cubic adds static specular color using remapped indices and leaves alpha intact",()=>{
 const color="tex-"+"3".repeat(32);
 const graphs=[node("cubic","Shader",{Diffuse:mask,Specular:"sum"}),
  node("sum","Combiner",{Material1:color,Material2:"env",CombineOperation:3}),
  node("env","TexEnvMap",{Material:texture})];
 const [slot]=renderSections([{slot:0,name:"cubic",texture,graphs}])!;
 assert.equal(slot.environment?.texture,texture);
 const p=slot.binding!.plan;
 assert.deepEqual(p.ids,[mask,color,texture]);
 assert.equal(p.ops[1].index,1);
 assert.equal(p.ops[2].alpha,3);
 assert.equal(p.ops[2].rgb,3);
 const masked=[node("cubic","Shader",{Diffuse:mask,Specular:"sum",SpecularityMask:mask}),...graphs.slice(1)];
 const [fallback]=renderSections([{slot:0,name:"unsupported",texture,graphs:masked}])!;
 assert.equal(fallback.environment,undefined);
 assert.equal(fallback.binding?.plan.ops.length,1);
});

test("Salvation shader and framebuffer enums resolve independently of base alpha",()=>{
 const modes=(name:string,field:string,n:number)=>renderSections(Array.from({length:n},(_,i)=>({
  name,slot:i,texture,graphs:[node("root",name,{[field]:i,[name==="Shader"?"Diffuse":"Material"]:texture})]
 })))!.map(s=>s.blend);
 assert.deepEqual(modes("Shader","OutputBlending",7),[undefined,"mask","modulate2x","screen","invisible","add","darken"]);
 assert.deepEqual(modes("FinalBlend","FrameBufferBlending",10),["opaque","modulate2x","blend","multiply","screen","darken","add","invisible","add",undefined]);
 const raw=renderSections([{slot:0,name:"raw",texture}])![0];
 assert.equal(raw.blend,undefined);
});
