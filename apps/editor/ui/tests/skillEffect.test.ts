import {test} from "node:test";
import assert from "node:assert/strict";
import {npcKey,pawnCues,cameraCues,shakeAt,commandsOf,shotTiming,launchTimeline,layerDuration,schedule,degrees,lightCues,flightEnd,resolveCombo,timing,actionTime,launches,defaultStage,separateTarget,boneFor} from "../src/skillEffect.ts";
const link={origin:"Skill",reference:1,name:"A",child:"Fire",simple:"Small",enabled:true,delay:2,scale:0.6,rawScale:0.6,offset:[1,0,-1],params:{AttachOn:"AM_Trail",bRelativeToCylinder:true,bSpawnOnTarget:true}};
test("repeated child references have independent launch clocks and emitter links",()=>{
 const result=launches(["root"],[link,{...link,delay:0},{...link,enabled:false}],{Fire:["A","B"]},{...defaultStage,distance:200});
 assert.deepEqual(result.map(x=>[x.layer,x.event,x.time]),[["root",0,0],["A",1,2],["B",1,2],["A",2,0],["B",2,0]]);
 assert.deepEqual(result[1].offset,[225,0,-90]);
 assert.equal(result[1].scale,0.6);
});
test("simple mode selects only SimpleEffectClass and skips missing assets",()=>{
 const stage={...defaultStage,simple:true,distance:300};
 const l={...link,params:{...link.params,bSpawnOnTarget:false,bRelativeToCylinder:false}};
 assert.deepEqual(launches([],[l],{Fire:["A"],Small:null},stage),[]);
 assert.deepEqual(launches([],[l],{Small:["B"]},stage)[0].offset,[1,0,-1]);
});

test("target mode and attachment use active client launches without double translation",()=>{
 assert.equal(separateTarget("auto",[{...link,enabled:false}]),false);
 assert.equal(separateTarget("auto",[link]),true);
 assert.equal(separateTarget("self",[link]),false);
 assert.equal(separateTarget("other",[]),true);
 const bones=["root","Bip01 L Hand"];
 assert.equal(boneFor({...link,params:{...link.params,AttachOn:"AM_LH"}},bones),1);
 const [item]=launches([],[link],{Fire:[1]},{...defaultStage,bones,height:23,radius:7});
 assert.deepEqual(item.offset,[7,0,-23]);
 assert.equal(item.actor,true);
});

const variant={id:11052,min:1,max:7,code:"CAL14",cast:1.5,recovery:0,range:1100,aliases:["CASTmid_FAnimname","CASTEND_FAnimname","MagicThrow_FAnimname"],slot:1};
test("automatic cast uses the profile animation and client weapon column",()=>{
 const menu=["CASTmid_F_FDarkElf","CASTEND_F_FDarkElf","MagicThrow_F_FDarkElf","MagicThrow_F_MFighter"].map((name,i)=>({id:String(i),name}));
 const pawn=Object.fromEntries(menu.map(x=>[x.name,[0]]));
 const r=resolveCombo(variant,"FDarkElf",1,menu,pawn);
 assert.deepEqual(r.result.map(x=>x.id),["0","1","2"]);
 assert.equal(resolveCombo(variant,"FDarkElf",1,menu,{}).missing.length,3);
 const options=["SpAtk01_Hand_FDarkElf","SpAtk01_1HS_FDarkElf"].map((name,i)=>({id:String(i),name}));
 assert.equal(resolveCombo({...variant,aliases:["SpAtk01AnimName"]},"FDarkElf",1,options,Object.fromEntries(options.map((x,i)=>[x.name,[i]]))).result[0].id,"1");
});
test("channeling, shot, flight and per-launch delay share the player's clock",()=>{
 const t=timing(variant,[
 {frames:36,rate:30,notifications:{"1106":{kind:"Channeling"}},events:[[0.916,"None",1106]]},
 {frames:11,rate:30},
 {frames:46,rate:30,notifications:{"1358":{kind:"AttackShot"}},events:[[0.59,"None",1358]]}]);
 assert.ok(Math.abs(t.shot-1.5)<1e-6);
 assert.ok(t.channel>0&&t.channel<t.shot);
 assert.equal(actionTime("CastingAction",0,t),0);
 assert.equal(actionTime("ExplosionAction",.2,t),t.shot+.2);
 assert.equal(actionTime("ShotAction",0,timing(variant,[])),1.5);
 assert.equal(launches([],[{...link,params:{...link.params,Action:"ShotAction"}}],{Fire:[1]},{...defaultStage,timing:t})[0].time,t.shot+link.delay);
 assert.equal(separateTarget("auto",[],variant),true);
 assert.equal(separateTarget("self",[link],variant),false);
});

test("manual clips keep their natural cue and fall back to DAT when unmarked",()=>{
 const clip:Parameters<typeof timing>[1][number]={frames:30,rate:30,events:[[0.4,"None",1]],notifications:{"1":{kind:"AttackShot"}}};
 assert.equal(timing(variant,[clip],false).shot,0.4);
 assert.equal(timing(variant,[{...clip,events:[]}],false).shot,variant.cast);
});

const missile={...link,delay:0.1,params:{...link.params,bSpawnOnTarget:false,Action:"ShotAction",FlyingTime:0.4,bBezierCurve:true,ControlPointOffset:[[1,-1,1]]}};
const hit={...link,child:"Burst",delay:0.2,params:{...link.params,Action:"ExplosionAction",FlyingTime:0.4}};
const arena={...defaultStage,timing:timing(variant,[]),bones:["root"],projectiles:{Fire:{speed:100,acceleration:200}},radius:7,height:23};
test("projectile class moves, normal flashes stay attached, impact follows the shot",()=>{
 const flash={...missile,child:"Burst"};
 const [f,b,s]=launches([],[missile,hit,flash],{Fire:[1],Burst:[2]},arena);
 assert.equal(f.time,1.6);
 assert.equal(f.flight?.duration,0.4);
 assert.deepEqual(f.flight?.controls,[[7,-7,23]]);
 assert.equal(b.time,2.2);
 assert.equal(b.flight,undefined);
 assert.equal(s.flight,undefined);
 assert.equal(s.time,f.time);
 assert.equal(b.actor,true);
});
test("drain cast style moves only the shot to the victim and returns each projectile",()=>{
 const cast={...missile,child:"Aura",simple:"Glow",params:{...missile.params,Action:"CastingAction"}};
 const flash={...cast,params:{...missile.params}};
 const links=[cast,flash,missile,missile];
 const children={Aura:[1],Glow:[2],Fire:[3],Small:[4]};
 const drain={...variant,range:0,castStyle:4};
 const stage={...arena,variant:drain,casting:2,target:{radius:11,height:36,bones:["root"],projected:0.5},
  projectiles:{...arena.projectiles,Small:arena.projectiles.Fire}};
 assert.equal(separateTarget("auto",[flash],drain),true);
 for(const simple of [false,true]){
  const shots=launches([],links,children,{...stage,simple});
  assert.deepEqual(shots.map(s=>[s.actor,s.flight?.reverse,s.scale]),[
   [false,undefined,1.2],[true,undefined,0.3],[true,true,0.3],[true,true,0.3]]);
  assert.deepEqual(shots[1].offset,[11,0,-36]);
  assert.deepEqual(shots[2].flight?.controls,[[11,-11,36]]);
  assert.equal(shots[3].flight?.duration,0.4);
  assert.notEqual(shots[2].event,shots[3].event);
 }
 const plain=launches([],links,children,{...stage,variant:{...drain,castStyle:2}});
 assert.deepEqual(plain.map(s=>s.actor),[false,false,false,false]);
 assert.equal(plain[2].flight?.reverse,false);
 assert.equal(launches([],links,children,{...stage,mode:"self"}).length,2);
 const empty=launches([],links,children,{...stage,mode:"none",bones:undefined});
 assert.equal(empty[1].offset[0],stage.distance+stage.radius);
 assert.equal(empty[2].flight?.reverse,true);
});
test("unbound drain pair starts at the target flash pivot, with caster-facing axes preserved",()=>{
 const stage={...arena,variant:{...variant,castStyle:4},target:{radius:9,height:31,bones:["root"]},
  projectiles:{...arena.projectiles,Small:arena.projectiles.Fire}};
 const flash={...missile,child:"Burst",simple:"Glow",rotation:[0,15,0],offset:[0,0,1]};
 const shot={...missile,offset:[0,0,0],params:{...missile.params,AttachOn:"AM_None",bRelativeToCylinder:false}};
 const children={Burst:[1],Glow:[2],Fire:[3],Small:[4]};
 const links=[flash,shot,shot,{...flash,offset:[0,0,0]}];
 for(const simple of [false,true]){
  const [a,b,c]=launches([],links,children,{...stage,simple});
  assert.deepEqual(a.rotation,[0,15,0]);
  assert.deepEqual(a.offset,[0,0,31]);
  for(const flight of [b,c]){
   assert.equal(flight.actor,true);
   assert.equal(flight.flight?.reverse,true);
   assert.deepEqual(flight.offset,a.offset);
   assert.deepEqual(flight.rotation,[0,180,0]);
  }
 }
 const [empty,back]=launches([],links,children,{...stage,bones:undefined,mode:"none"});
 assert.deepEqual(empty.offset,[stage.distance,0,stage.height]);
 assert.deepEqual(back.offset,[0,0,stage.height]);
 const run=(l:typeof shot)=>launches([],[flash,l],children,stage)[1].offset;
 assert.deepEqual(run({...shot,offset:[0,0,7]}),[0,0,7]);
 assert.deepEqual(run({...shot,params:{...shot.params,AttachOn:"AM_Trail"}}),[0,0,0]);
 assert.deepEqual(run({...shot,delay:0.5}),[0,0,0]);
 const ordinary=launches([],links,children,{...stage,variant});
 assert.deepEqual(ordinary[1].offset,[0,0,0]);
 assert.equal(ordinary[1].flight?.reverse,false);
});
test("swapping roles moves cast and impact without swapping phase times or client flags",()=>{
 const cast={...link,delay:0,params:{...link.params,Action:"CastingAction",bSpawnOnTarget:false}};
 const impact={...link,delay:0,params:{...link.params,Action:"ShotAction"}};
 const stage={...arena,projectiles:{},swapRoles:true,target:{radius:9,height:31,bones:["root"]}};
 const [a,b]=launches([],[cast,impact],{Fire:[1]},stage);
 assert.deepEqual([a.time,a.actor,a.rotation,a.offset],[0,true,[0,180,0],[9,0,-31]]);
 assert.deepEqual([b.time,b.actor,b.rotation,b.offset],[variant.cast,false,[0,0,0],[7,0,-23]]);
 assert.equal(separateTarget("auto",[cast],undefined,{},false,true),true);
 assert.equal(separateTarget("auto",[impact],undefined,{},false,true),false);
 assert.equal(impact.params.bSpawnOnTarget,true);
 const back={...missile,params:{...missile.params,Action:"ExplosionAction",bShotAndDrain:true}};
 const pair=launches([],[missile,back],{Fire:[1]},{...arena,swapRoles:true});
 assert.deepEqual(pair.map(p=>[p.actor,p.flight?.reverse]),[[true,true],[false,false]]);
 const [drain]=launches([],[missile],{Fire:[1]},{...arena,swapRoles:true,variant:{...variant,castStyle:4}});
 assert.equal(drain.flight?.reverse,false);
});
test("speed and acceleration set arrival for skills without FlyingTime or a DAT match",()=>{
 const a={...missile,delay:0,params:{...missile.params,FlyingTime:0}};
 const b={...hit,delay:0,params:{...hit.params,FlyingTime:0}};
 const [f,s]=launches([],[a,b],{Fire:[1],Burst:[2]},{...arena,distance:200,timing:undefined});
 assert.equal(f.flight?.duration,1);
 assert.equal(f.flight.acceleration_share,0.5);
 assert.equal(s.time,1);
 assert.equal(separateTarget("auto",[a],undefined,arena.projectiles),true);
});
test("self skips flight, drain reverses, simple variant uses its own projectile class",()=>{
 const self=launches([],[missile,hit],{Fire:[1],Burst:[2]},{...arena,mode:"self"});
 assert.equal(self.length,1);
 assert.equal(self[0].time,1.7);
 const back={...missile,params:{...missile.params,Action:"ExplosionAction",bShotAndDrain:true}};
 const r=launches([],[missile,back],{Fire:[1]},arena);
 assert.equal(r[1].flight?.reverse,true);
 assert.equal(r[1].actor,true);
 assert.equal(r[1].time,2.1);
 assert.equal(launches([],[missile],{Small:[1]},{...arena,simple:true})[0].flight,undefined);
});

test("cast family 2 uses pawn slots even when its name differs between profiles",()=>{
 const v={...variant,code:"L2",aliases:["CastEnd2AnimName","MagicThrowAnimName"]};
 for(const [profile,end] of [["FDarkElf","CastEnd_FDarkElf"],["FKamael","CastEnd_a_FKamael"]]){
  const menu=["CastEnd_"+profile,end,"MagicThrow_"+profile].map((name,i)=>({id:String(i),name}));
  const slots={69:{1:menu[0].name},90:{1:end},70:{1:menu[2].name}};
  const r=resolveCombo(v,profile,1,menu,{},slots);
  assert.deepEqual(r.result.map(x=>x.name),[end,menu[2].name]);
  assert.equal(r.substitute,false);
  assert.deepEqual(r.missing,[]);
  assert.deepEqual(resolveCombo(v,profile,1,menu,{}, {...slots,90:{1:"absent"}},true).missing,["CastEnd2AnimName"]);
 }
});
test("unknown projectiles can preview a profile throw without claiming a skill assignment",()=>{
 const menu=[{id:"m",name:"MagicThrow_FDarkElf"}],slots={70:{1:menu[0].name}};
 for(const v of [undefined,{...variant,aliases:[],code:"None"}]){
  assert.equal(resolveCombo(v,"FDarkElf",1,menu,{},slots,false).result.length,0);
  const r=resolveCombo(v,"FDarkElf",1,menu,{},slots,true);
  assert.equal(r.substitute,true);assert.deepEqual(r.result,menu);
  assert.equal(resolveCombo(v,"FDarkElf",1,[],{},slots,true).substitute,false);
 }
});
test("flight timeline includes only particles born before arrival",()=>{
 const p={InitialDelay:0.28,LifetimeRange:[1.2,1.2],RespawnDeadParticles:false};
 assert.equal(flightEnd(0.4,p,6,200),1.505);
 assert.equal(flightEnd(0.4,p,6,5),1.48);
 assert.equal(flightEnd(0.4,{...p,RespawnDeadParticles:true},6,5),0.4);
 assert.equal(flightEnd(0.4,{...p,InitialDelay:0.4},6,5),0.4);
 assert.equal(flightEnd(0.4,{...p,Strip:"trail",PointLifeTime:0.9},6,5),1.3);
});

test("UE angles, target facing and user rotation keep the same pivot",()=>{
 const l={...link,params:{...link.params,RelativeRotation:[49152,16384,32768000]}};
 assert.deepEqual(degrees(l),[-90,90,0]);
 const a=launches([],[l],{Fire:[1]},arena)[0];
 assert.deepEqual(a.rotation,[-90,270,0]);
 assert.deepEqual(a.offset,[7,0,-23]);
 assert.deepEqual(launches([],[{...l,rotation:[15,0,10]}],{Fire:[1]},{...arena,mode:"self",projectiles:{}})[0].rotation,[15,0,10]);
 assert.deepEqual(launches([],[{...l,params:{...l.params,bAbsolute:true}}],{Fire:[1]},arena)[0].rotation,[-90,90,0]);
});
test("one light per launch, lifetime by longest layer, seek independent of visibility toggle",()=>{
 const light={effect:12,kind:1,radius:30,rgba:[1,0,0,1],duration:0,pawnType:2,coord:3};
 const l={...link,params:{...link.params,light,bPawnLight:true,Action:"ShotAction"}};
 const make=(life:number)=>({count:1,rate:10,params:{LifetimeRange:[life,life]}});
 const layers=launches([],[l],{Fire:[make(1),make(2)]},arena);
 const lamps=lightCues([l],arena,layers);
 assert.equal(lamps.length,1);assert.equal(lamps[0].time,3.5);
 assert.equal(lamps[0].duration,2);assert.equal(lamps[0].target,true);
 assert.deepEqual(lightCues([l],{...arena,mode:"none"},layers),[]);
 assert.deepEqual(lightCues([{...l,enabled:false}],arena,layers),[]);
 assert.deepEqual(lightCues([{...l,lightOverride:{...light,enabled:false}}],arena,layers),[]);
 const custom=lightCues([{...l,lightOverride:{...light,enabled:true,duration:0.75}}],{...arena,mode:"self"},layers);
 assert.equal(custom[0].duration,0.75);assert.equal(custom[0].target,false);
});

test("capsule dimensions affect offsets independently of effect scale and absolute rotation",()=>{
 for(const target of [false,true]){
  const l={...link,params:{...link.params,bSpawnOnTarget:target,bAbsolute:true}};
  const make=(radius:number,height:number)=>launches([],[l],{Fire:[1]},{...defaultStage,bones:["root"],radius,height})[0];
  const a=make(7,23.5),b=make(9,18);
  assert.deepEqual(a.offset,[7,0,-23.5]);assert.deepEqual(b.offset,[9,0,-18]);
  assert.equal(a.scale,0.6);assert.equal(a.scale,b.scale);assert.equal(b.absolute,true);
  assert.equal(b.actor,target);
 }
});

test("different skeletons, capsule offsets and profile factors are resolved per launch",()=>{
 const stage={...defaultStage,bones:["root","Bip01 L Hand"],radius:7,height:23.5,casting:2,projected:3,
  target:{bones:["root","hip","Bip01 L Hand"],radius:9,height:18,projected:0.5}};
 const hit={...link,params:{...link.params,AttachOn:"AM_LH"}};
 const cast={...hit,params:{...hit.params,bSpawnOnTarget:false}};
 const [a,b]=launches([],[cast,hit],{Fire:[1]},stage);
 assert.deepEqual([a.bone_index,a.offset,a.scale],[1,[7,0,-23.5],1.2]);
 assert.deepEqual([b.bone_index,b.offset,b.scale],[2,[9,0,-18],0.3]);
 const [self]=launches([],[hit],{Fire:[1]},{...stage,mode:"self"});
 assert.deepEqual([self.bone_index,self.offset,self.scale],[1,[7,0,-23.5],link.scale*3]);
 assert.equal(launches([],[hit],{Fire:[1]},{...defaultStage,mode:"none",projected:9})[0].scale,0.6);
 const [drain]=launches([],[{...cast,params:{...cast.params,bShotAndDrain:true,bBezierCurve:true,ControlPointOffset:[[1,1,1],[1,1,1]],FlyingTime:1}}],
  {Fire:[1]},{...stage,projectiles:{Fire:{speed:100,acceleration:0}}});
 assert.deepEqual([drain.actor,drain.bone_index,drain.offset,drain.flight?.controls,drain.scale],[true,2,[9,0,-18],[[9,9,18],[7,7,23.5]],1.2]);
});

test("release controls the casting phase without cutting instant actions or flights",()=>{
 const cast={...link,delay:0.25,params:{...link.params,Action:"CastingAction",bAdjustLifeTime:true}};
 const plan=(params:typeof cast.params&{bAsyncLifeTime?:boolean;BR_ForceLifeTime?:number},shot=1.5)=>schedule([{...cast,params}],{...defaultStage,timing:{shot,total:shot,pre:0,channel:0,marked:false,durations:[]}})[0];
 assert.equal(plan(cast.params).stop,1.5);
 assert.equal(plan(cast.params,0).stop,undefined);
 assert.equal(plan({...cast.params,bAdjustLifeTime:false}).stop,undefined);
 assert.equal(plan({...cast.params,bAsyncLifeTime:true}).stop,undefined);
 assert.equal(plan({...cast.params,Action:"ShotAction"}).stop,undefined);
 assert.equal(plan({...cast.params,BR_ForceLifeTime:3}).stop,3.25);
 assert.equal(plan(cast.params,0.1).stop,undefined);
 assert.equal(plan(cast.params,0.25).stop,undefined);
 assert.equal(plan(cast.params,0.26).stop,0.26);
 const layer={rate:100,count:1,params:{RespawnDeadParticles:true,LifetimeRange:[0.5,0.5]}};
 assert.equal(layerDuration({layer,event:1,time:0.25,stop:1.5}),1.25);
 layer.params.RespawnDeadParticles=false;
 assert.equal(layerDuration({layer,event:1,time:0.25,stop:1.5}),0.5);
});

const burstClip:Parameters<typeof timing>[1][number]={
 frames:60,rate:30,events:[[0.75,"",1],[0.25,"",2],[0.25,"",1],[1.1,"",1]],
 notifications:{"1":{kind:"AttackShot"},"2":{kind:"AttackShot"}}
};
test("shots use distinct chronological markers across clips and align to DAT once",()=>{
 const natural=timing(variant,[burstClip,burstClip],false);
 assert.deepEqual(natural.shots,[0.5,1.5,2.5,3.5]);
 const scaled=timing(variant,[burstClip]);
 assert.deepEqual(scaled.shots,[1.5,4.5]);
 const next=shotTiming(scaled,1,3);
 assert.deepEqual([next.shot,next.pre,next.channel,next.total],[4.5,4.5,4.5,7.5]);
 assert.equal(next.durations,scaled.durations);
 assert.equal(shotTiming(scaled,10),scaled);
 const marked=timing(undefined,[{...burstClip,events:[[0.1,"",3],...burstClip.events!],notifications:{...burstClip.notifications,"3":{kind:"AttackPreShot"}}}]);
 assert.equal(shotTiming(marked,1).pre,0.2);
});
test("a volley repeats only the shot and impact groups, preserves launch delays and return flights",()=>{
 const clock=timing(undefined,[burstClip]);
 const cast={...link,child:"Charge",delay:0,params:{...link.params,Action:"CastingAction",bAdjustLifeTime:true}};
 const back={...missile,delay:0,params:{...missile.params,Action:"ExplosionAction",bShotAndDrain:true}};
 const links=[cast,{...missile,delay:0.15},missile,hit,back];
 const single=schedule(links,{...arena,timing:clock});
 const series=schedule(links,{...arena,timing:shotTiming(clock,"all")});
 assert.equal(series.length,9);
 assert.deepEqual(series.slice(0,5),single);
 assert.equal(series[0].stop,0.5);
 assert.deepEqual(series.slice(5).map(x=>[x.index,x.event,+x.time.toFixed(3)]),[[1,7,1.65],[2,8,1.6],[3,9,2.2],[4,10,2]]);
 assert.equal(series[8].flight?.reverse,true);
 const second=schedule(links,{...arena,timing:shotTiming(clock,1)});
 assert.equal(second[0].stop,1.5);
 assert.deepEqual(second.slice(1).map(x=>x.event),[7,8,9,10]);
});
test("a timeline groups layers by launch, keeps tails separate from arrivals and lights each shot once",()=>{
 const stage={...arena,timing:shotTiming(timing(undefined,[burstClip]),"all")};
 const lit={...missile,delay:0,lightOverride:{enabled:true,rgba:[1,0,0,1],radius:25,effect:12,duration:0.2}};
 const layer={count:1,rate:10,params:{LifetimeRange:[1,1]}};
 const active=launches([],[lit,hit],{Fire:[layer,layer],Burst:[layer]},stage);
 assert.deepEqual(launchTimeline(active).map(x=>[x.event,+x.start.toFixed(2),x.arrival,+x.end.toFixed(2)]),
  [[1,0.5,0.9,1.5],[2,1.1,undefined,2.1],[3,1.5,1.9,2.5],[4,2.1,undefined,3.1]]);
 assert.deepEqual(lightCues([lit,hit],stage,active).map(x=>x.time),[0.5,1.5]);
 assert.deepEqual(launchTimeline(launches([],[lit,hit],{Fire:[layer],Burst:[layer]},{...stage,mode:"self"})).map(x=>x.event),[2,4]);
 assert.equal(launchTimeline([{...active[0],stop:0.6}])[0].arrival,undefined);
});

test("local layers keep one simulation event but seek to independent first births and cycle ends",()=>{
 const layer=(delay:number,loop=false)=>({count:3,rate:2,params:{InitialDelay:delay,LifetimeRange:[2,2],RespawnDeadParticles:loop}});
 const active=launches([layer(1,true),layer(0.25),layer(601)],[],{},defaultStage);
 assert.deepEqual(active.map(x=>x.event),[0,0,0]);
 assert.deepEqual(launchTimeline(active).map(x=>[x.event,x.index,x.start,x.end,x.cycle]),[[-2,1,0.25,3.25,false],[-1,0,1,4,true]]);
});
test("auto target follows the chosen simple projectile definition",()=>{
 assert.equal(separateTarget("auto",[missile],undefined,arena.projectiles,true),false);
 assert.equal(separateTarget("auto",[missile],undefined,{Small:{speed:10,acceleration:0}},true),true);
});

test("multi-target slots, chains, and repeated phase entries have independent identities",()=>{
 const multi={...link,params:{...link.params,bOnMultiTarget:true}};
 const caster={...multi,params:{...multi.params,bSpawnOnTarget:false}};
 const chain={...caster,params:{...caster.params,bChaining:true}};
 const view={...defaultStage,bones:[],targets:3,chainDelay:0.25};
 const items=[caster,multi,multi,chain];
 const plan=schedule(items,view);
 assert.equal(plan.length,10);
 assert.equal(new Set(plan.map(p=>p.event)).size,10);
 assert.deepEqual(plan.filter(x=>x.chain).map(x=>[x.slot,x.time]),[[0,2],[1,2.25],[2,2.5]]);
 assert.deepEqual(plan.filter(x=>x.index===1).map(x=>x.time),[2,2.25,2.5]);
 assert.equal(schedule(items,{...view,mode:"self"}).length,4);
 assert.equal(schedule(items,{...view,mode:"none"}).length,4);
 assert.deepEqual(launches([],items,{Fire:[1]},view).filter(x=>x.actor).map(x=>x.slot),[0,0,1,1,2,2]);
});
test("channel phase and explicit channel flag respond to interruption",()=>{
 const items=[{...link,params:{...link.params,Action:"ChannelingAction"}},{...link,params:{...link.params,bChanneling:true}},link];
 assert.deepEqual(schedule(items,{...defaultStage,hold:0.5}).map(x=>x.stop),[2.5,2.5,undefined]);
 assert.equal(launches([],items,{Fire:[1]},{...defaultStage,hold:0}).length,1);
});
test("camera timing is independent of sprite layers, can seek and stops at end",()=>{
 const cues=cameraCues([link],defaultStage,{Skill:{ShotCameraEffectInfoClass:{path:"Shot",settings:{EarthQuakeInfos:[{StartTimeInSec:0.3,MaintainTimeInSec:0.2,ShakeAmplitude:1,Frequency:30}]}}},Fire:{bUseQuake:true,ShakeTime:0.4}});
 assert.deepEqual(cues.map(x=>x.start),[0.3,2]);
 assert.deepEqual(shakeAt(cues,0.29),[0,0]);
 assert.notDeepEqual(shakeAt(cues,0.4),[0,0]);
 assert.deepEqual(shakeAt(cues,2.5),[0,0]);
 assert.deepEqual(commandsOf({...link,params:{...link.params,EffectPawnClassID:-1}}),[]);
 assert.equal(commandsOf({...link,params:{...link.params,EffectPawnClassID:0,EtcEffect:1}}).length,2);
});

test("soulshot rules select both hands with separate event groups and matching simple classes",()=>{
 const charged={...link,delay:0,child:"",simple:null,params:{...link.params,bSpawnOnTarget:false,AttachOn:"AM_RH",EtcEffect:2,EtcEffectInfo:10},
  charges:[{form:1,path:"Long",simple:"Shortened"},{form:-1,path:"Compact"}]};
 const view={...defaultStage,bones:["Weapon_L_Bone","Bip01_R_Hand","Weapon_R_Bone"],hand:3,chargeHands:[
  {hand:0,name:"HAND",right:0,left:0},{hand:3,name:"DUAL",right:1,left:1},{hand:7,name:"DUALFIST",right:-1,left:-1}]};
 const children={Long:["a","b"],Shortened:["s"],Compact:["c"]};
 const group=launches([],[charged],children,view);
 assert.deepEqual(group.map(x=>[x.layer,x.bone_index,x.event]),[["a",2,1],["b",2,1],["a",0,2],["b",0,2]]);
 assert.deepEqual(launches([],[charged],children,{...view,simple:true}).map(x=>x.layer),["s","s"]);
 assert.deepEqual(launches([],[charged],children,{...view,chargeType:7}).map(x=>x.layer),["c","c"]);
 assert.deepEqual(launches([],[charged],children,{...view,hand:0}),[]);
 assert.deepEqual(launches([],[{...charged,enabled:false}],children,view),[]);
});
test("spiritshot follows the actor receiving the charge and preserves a mixed child",()=>{
 const view={...defaultStage,bones:["Weapon_R_Bone"],hand:0,target:{radius:10,height:30,hand:1,bones:["Head","Bip01_R_Hand"]},chargeHands:[{hand:1,name:"1HS",right:1,left:0}]};
 const charged={...link,charges:[{form:1,path:"Spirit"}],params:{...link.params,EtcEffect:3}};
 const result=launches([],[charged],{Fire:[1],Spirit:[2]},view);
 assert.deepEqual(result.map(x=>[x.layer,x.chargeSide,x.bone_index,x.event]),[[1,undefined,undefined,1],[2,"right",1,2]]);
 assert.equal(result[1].time,link.delay);
 assert.deepEqual(launches([],[charged],{Spirit:[2]},{...view,swapRoles:true}),[]);
});

test("caster copies share the named motion and seek within the authored window",()=>{
 const copy={...link,child:"",simple:null,params:{...link.params,EffectPawnClassID:0,bEffectPawnIsNpc:false,SequenceName:"SpAtk",Action:"CastingAction",bSpawnOnTarget:false,AnimStartFrame:0.2,AnimEndFrame:0.7}};
 const motions=new Map([["spatk",{clip:2,seconds:2,name:"SpAtk_Race"}]]);
 const list=[copy,{...copy,delay:4},{...copy,enabled:false},{...copy,params:{...copy.params,bEffectPawnIsNpc:true}}];
 const cues=pawnCues(list,motions,defaultStage);
 assert.deepEqual(cues.map(c=>[c.index,c.clip,c.start,c.end]),[[0,2,2,3],[1,2,4,5]]);
 assert.deepEqual(cues[0].offset,copy.offset);
 assert.deepEqual(pawnCues(list,motions,{...defaultStage,pawnRelative:true})[0].offset,[25,0,-90]);
 assert.deepEqual(launchTimeline([],cues).map(x=>[x.start,x.end]),[[2,3],[4,5]]);
 assert.deepEqual(pawnCues(list,new Map(),defaultStage),[]);
});

test("NPCs use their own clip, shot markers and target lanes, even when the caster has a namesake clip",()=>{
 const npc={...link,params:{...link.params,Action:"ShotAction",EffectPawnClassID:42,bEffectPawnIsNpc:true,SequenceName:"SpAtk",bOnMultiTarget:true}};
 const motions=new Map([["spatk",{clip:2,name:"copy",seconds:4}],["42:spatk",{clip:0,name:"npc",seconds:1}]]);
 const timing={marked:true,shot:1,pre:1,channel:1,shots:[1,2],mode:"all" as const,durations:[],total:4};
 const view={...defaultStage,targets:3,timing};
 const cues=pawnCues([npc],motions,view);
 assert.deepEqual(cues.map(c=>[c.clip,c.slot,c.start,c.end]),[[0,0,3,4],[0,0,4,5],[0,1,3,4],[0,1,4,5],[0,2,3,4],[0,2,4,5]]);
 assert.deepEqual(launchTimeline([],cues).map(c=>[c.slot,c.ordinal]),[[0,0],[1,0],[2,0],[0,1],[1,1],[2,1]]);
 assert.equal(pawnCues([npc],motions,{...view,swapRoles:true})[0].target,false);
 motions.delete("42:spatk");
 assert.deepEqual(pawnCues([npc],motions,view),[]);
});

test("unnamed casting copies follow the current pose until release and centre their outgoing arrows",()=>{
 const copy={...link,delay:0.3,child:"",simple:null,offset:[0,-20,0],params:{...link.params,bSpawnOnTarget:false,Action:"CastingAction",EffectPawnClassID:0,bEffectPawnIsNpc:false,bAdjustLifeTime:true}};
 const arrow={...link,offset:[0,-20,0.2],params:{...link.params,Action:"ShotAction",bSpawnOnTarget:false}};
 const view={...defaultStage,mode:"other" as const,casterMotion:"cast",projectiles:{Fire:{speed:100,acceleration:0}},timing:{marked:true,shot:4,pre:3,channel:2,durations:[5],total:5}};
 const list=[copy,arrow];
 const [c]=pawnCues(list,new Map(),view);
 assert.deepEqual([c.mirror,c.clip,c.start,c.end,c.offset],[true,0,0.3,4,[0,-20,0]]);
 assert.deepEqual(launches([],list,{Fire:[1]},view)[0].offset,[0,-20,18]);
 assert.deepEqual(launches([],list,{Fire:[1]},{...view,pawnRelative:true})[0].offset,[0,-500,18]);
 assert.deepEqual(launches([],[arrow],{Fire:[1]},view)[0].offset,[0,-500,18]);
 assert.deepEqual(pawnCues([{...copy,enabled:false}],new Map(),view),[]);
 assert.deepEqual(pawnCues([{...copy,params:{...copy.params,SequenceName:"Missing"}}],new Map(),view),[]);
 assert.deepEqual(pawnCues([{...copy,params:{...copy.params,bEffectPawnIsNpc:true}}],new Map(),view),[]);
});
test("NPC templates share timing edits but not different models, clips or materials",()=>{
 const npc={id:7,class:"NPC",mesh:"M",model:"model",surfaces:["red"],half:42,radius:20,drawScale:-1};
 const base={...link,npc,params:{...link.params,EffectPawnClassID:7,bEffectPawnIsNpc:true,SequenceName:"Cast"}};
 const key=npcKey(base);
 assert.equal(npcKey({...base,delay:8,params:{...base.params,SequenceName:"cast"}}),key);
 assert.notEqual(npcKey({...base,npc:{...npc,surfaces:["blue"]}}),key);
 assert.notEqual(npcKey({...base,npc:{...npc,model:"other"}}),key);
 assert.notEqual(npcKey({...base,params:{...base.params,SequenceName:"wait"}}),key);
});
