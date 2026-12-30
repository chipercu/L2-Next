import {mirrorCaster,npcKey,type NpcModel,shotTiming,type ShotMode,pawnCues,pawnName,type PawnMotion,type SkillLink,resolveCombo,timing,type PawnMotions,type TimedMotion,type SkillVariant,type Timing} from "./skillEffect";
import {useEffect,useMemo,useState} from "react";
import {request} from "./sources";
import type {Engine} from "./surface";
import {surface,bindings,parseLibrary,type Texture} from "./api";
import {characterBase,equipmentFor,assembleSlots,type Avatar} from "./character";
import {wardrobe,outfitSelection,uncoveredParts,garmentIndex,bodyWing,shoulderParts,armor,targets,type Piece,type CharacterData} from "./wardrobe";

type Menu={clips:{id:string;name:string}[]};
type Motion=TimedMotion&{id:string;sequence:string};
type Profile=CharacterData["profiles"][number];
const text=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
type Catalog={catalogRevision:string;version:number;folders:string[];materials?:import("./api").Material[];textureModes?:import("./api").Library["textureModes"]};
function sharedData(){
 return Promise.all([request<{rows:Texture[]}>("textureSnapshot",{cursor:""}),request<CharacterData>("characterData")]);
}
async function loadActor(profile:number,shared:ReturnType<typeof sharedData>){
 const [context,{rows,outfits},[{rows:images},dimensions]]=await Promise.all([
  request<Catalog>("libraryContext",{ids:[],profile}),equipmentFor(profile),shared
 ]);
 const library=parseLibrary(context),base=characterBase(library,profile),body=base?.profile;
 const frame=dimensions?.profiles[profile];
 if(!base||!body||!frame||!outfits?.sets.create)throw Error(text("Не найден персонаж или комплект создания","Profile or creation set missing"));
 const assets=[...(library.materials??[]),...images.filter(x=>x.digest)];
 const byCode=new Map(wardrobe(rows,profile,library.models,assets).map(x=>[x.code,x]));
 const outfit=outfits.sets.create;
 const selected=outfit.saved??outfitSelection(outfit.initial,byCode);
 const resolve=garmentIndex(library.models,assets);
 const under=uncoveredParts(outfits,selected,byCode,resolve);
 const hidden=new Set<number>(),extra:Piece[]=[];
 for(const key of Object.keys(under.parts) as (keyof typeof armor)[]){
  for(const n of body[key])hidden.add(n);
  extra.push(under.parts[key]!);
 }
 for(const code of new Set(Object.values(selected))){
  const item=byCode.get(code);
  if(!item?.parts||item.slot==="hair1"||item.slot==="hair2"||item.slot==="cloak")continue;
  for(const slot of targets(item))if(slot in armor)for(const n of body[slot as keyof typeof armor])hidden.add(n);
  extra.push(...item.parts);
 }
 const wing=bodyWing(body.body,library.models,images);
 const shoulders=shoulderParts(byCode.get(selected.chest??"")?.gear,resolve);
 const parts:Piece[]=[{id:base.id,sections:Array.from({length:base.sections},(_,i)=>i).filter(i=>!hidden.has(i)),surfaces:{}},
  ...(wing?[wing]:[]),...shoulders.parts,...extra];
 const [skin,menu,pawn]=await Promise.all([request<Avatar>("character",{id:base.id,parts}),request<Menu>("meshMotion",{id:base.id}),request<PawnMotions>("effectEditor",{action:"pawnAnimations",profile:frame.name})]);
 const candidates=menu.clips.filter(c=>/^(cast|magic|skill|atk|wait|shot|spatk|exatk|s_magic|air_|drag|dash)/i.test(c.name));
 const idle=candidates.find(c=>/^wait_1hs_/i.test(c.name))??candidates.find(c=>/^wait_/i.test(c.name));
 const weapon=byCode.get(selected.weapon??"");
 const hand=weapon?.gear?.hand??0;
 const mountedHand=weapon?.parts?.length?hand:0;
 if(!idle)throw Error(text("Нет анимаций персонажа","No character animations"));
 // Share requests while rapidly moving back and forth. Evict failures for retry.
 const cache=new Map<string,Promise<Motion>>();
 const motion=(clip:string)=>{
  const cached=cache.get(clip);
  if(cached){
   cache.delete(clip);
   cache.set(clip,cached);
   return cached;
  }
  const pending=request<Motion>("meshMotion",{id:base.id,clip,skillPreview:true,wing:skin.wing,skirt:skin.skirt});
  if(cache.size>=8)cache.delete(cache.keys().next().value!);
  cache.set(clip,pending);
  pending.catch(()=>{if(cache.get(clip)===pending)cache.delete(clip)});
  return pending;
 };
 const pose=await motion(idle.id);
 // Keep the catalog without the full profile's model list. The host can
 // then send only model details for an NPC when the revision still matches.
 const {catalogRevision,version,folders,materials,textureModes}=context;
 const catalog={catalogRevision,version,folders,materials,textureModes};
 return {catalog,profile,frame,profiles:dimensions.profiles,skin,bones:base.bones??[],motion,candidates,menu:menu.clips,pawn,hand,mountedHand,idle,wait:pose,

  slots:bindings({...base,slots:assembleSlots(parts,library,images)},library.materials)};
}
type Loaded=Awaited<ReturnType<typeof loadActor>>;
// The inspection surface is shared with the target and caster. Bind one
// NPC skin at a time and keep its Bevy template for every matching launch.
function useNpcActors(engine:Engine,shared:ReturnType<typeof sharedData>|undefined,links:SkillLink[],catalog:Catalog|undefined){
 const requested=new Map<string,[NpcModel,string]>();
 for(const l of links){
  const key=npcKey(l);
  if(key&&l.enabled&&l.npc?.model)requested.set(key,[l.npc,l.params.SequenceName!]);
 }
 const signature=JSON.stringify([...requested].slice(0,24));
 type Batch={signature:string;shared:typeof shared;motions:Map<string,PawnMotion>;issues:Map<string,string>};
 const [batch,setBatch]=useState<Batch>(),[binding,setBinding]=useState(false);
 // Keep Bevy templates across changes of skill, even through skills without
 // NPCs. Only a cold bind takes the inspection surface away from the caster.
 useEffect(()=>()=>engine.skill_npc("",""),[engine]);
 useEffect(()=>{
  setBinding(false);
  if(!shared||!catalog||signature==="[]"){setBatch(undefined);return}
  const list=JSON.parse(signature) as [string,[NpcModel,string]][];
  const motions=new Map<string,PawnMotion>(),issues=new Map<string,string>();
  const remember=(key:string,npc:NpcModel,sequence:string,seconds:number)=>{
   motions.set(key,{clip:0,name:npc.mesh.split(".").at(-1)+" · "+sequence,seconds});
  };
  // Touch hits before adding anything to the bounded cache so a partial
  // hit cannot evict another template needed by this cast.
  const missing=list.filter(([key,[npc,sequence]])=>{
   const seconds=engine.skill_npc_seconds(key);
   if(seconds>0)remember(key,npc,sequence,seconds);
   return !(seconds>0);
  });
  const result={signature,shared,motions,issues};
  if(!missing.length){setBatch(result);return}
  setBatch(undefined);setBinding(true);
  let cancelled=false,preparing="";
  async function bind(){
   const ids=[...new Set(missing.map(([, [n]])=>n.model!))];
   const menus=new Map<string,Promise<Menu>>();
   const fetchMotion=async([key,[npc,sequence]]:typeof missing[number])=>{
    const id=npc.model!;
    try{
     if(!menus.has(id))menus.set(id,request<Menu>("meshMotion",{id}));
     const menu=await menus.get(id)!;
     if(cancelled)return;
     const choice=menu.clips.find(c=>c.name.toLowerCase()===sequence.toLowerCase());
     if(!choice)throw Error(text("Не найден клип","Missing clip")+" "+sequence);
     return await request<Motion>("meshMotion",{id,clip:choice.id,npcPreview:true});
    }catch(e){issues.set(key,String(e))}
   };
   // Overlap network requests, but keep only a small window of unbound skins.
   const pending=new Map<number,Promise<Motion|undefined>>();
   const fill=(i:number)=>{if(i<missing.length)pending.set(i,fetchMotion(missing[i]))};
   for(let i=0;i<3;i++)fill(i);
   const [context,[{rows:images}]]=await Promise.all([request<{reuse?:boolean}>("libraryContext",{ids,catalogRevision:catalog!.catalogRevision}),shared!]);
   if(cancelled)return;
   const lib=parseLibrary(context.reuse?{...catalog,...context}:context),materials=lib.materials??[];
   for(const [i,[key,[npc,sequence]]] of missing.entries()){
    const motion=await pending.get(i);
    if(cancelled)return;
    pending.delete(i);fill(i+3);
    if(!motion)continue;
    const id=npc.model!;
    try{
     const model=lib.models.find(m=>m.id===id);
     if(!model||npc.half<=0)throw Error(text("Нет модели или размеров NPC","Missing NPC model or dimensions"));
     const slots=model.slots?.map((original,i)=>{
      const slot=model.slot_numbers?.[i]??i,asset=npc.surfaces[slot];
      if(!asset||model.assignments?.[slot])return original;
      return surface(asset,materials,images,lib.textureModes)?.graph??original;
     });
     preparing=key;
     if(!engine.preview_character(id,bindings({...model,slots},materials),"{}",npc.half*2,0,npc.half)||
        !engine.load_motion(JSON.stringify({...motion,id,fabric:[]})))
       throw Error(text("Не удалось привязать скелет NPC","Invalid NPC skeleton"));
     engine.skill_npc(key,id);
     const start=performance.now();
     while(!engine.skill_npc_ready()){
      if(performance.now()-start>15000)throw Error(text("Сцена не загрузила NPC","NPC loading timed out"));
      await new Promise(resolve=>setTimeout(resolve,32));
      if(cancelled)return;
     }
     remember(key,npc,sequence,motion.frames/motion.rate);
    }catch(e){
     if(cancelled)return;
     engine.skill_npc(key,"");
     issues.set(key,String(e));
    }
   }
  }
  bind().catch(e=>{for(const [key] of missing)issues.set(key,String(e))}).finally(()=>{
   if(!cancelled){preparing="";setBatch(result);setBinding(false)}
  });
  return ()=>{
   cancelled=true;
   if(preparing){engine.skill_npc(preparing,"");engine.load_motion("");engine.preview_model("","[]","{}")}
  };
 },[engine,shared,signature,catalog]);
 const current=batch?.signature===signature&&batch.shared===shared?batch:undefined;
 return {binding,ready:signature==="[]"||!!current,motions:current?.motions,issues:current?.issues};
}

export function useSkillActors(engine:Engine,enabled:boolean,distance:number,variant?:SkillVariant,previewShot=false,retainCaster=false,targets=1,links:SkillLink[]=[],swapRoles=false,pawnRelative=false,shotSelection?:{clock:Timing;mode:ShotMode},chainDelay?:number){
 // A child effect owns the viewport temporarily. Keep the caster data in memory
 // while releasing its Bevy actors and motions just like a normal scene change.
 const loadCaster=enabled||retainCaster;
 const [profile,pick]=useState(3),[error,fail]=useState(""),[clip,select]=useState("");
 const [profiles,list]=useState<Record<number,Profile>>({});
 const [actor,set]=useState<Loaded>();
 const [count,update]=useState(0);
 const [targetProfile,pickTarget]=useState<number|null>(null);
 const [target,setTarget]=useState<Loaded>(),[targetError,failTarget]=useState("");
 const distinct=enabled&&targetProfile!==null&&targetProfile!==profile&&
  (distance>0||target?.profile===targetProfile)?targetProfile:undefined;
 const [shared,resources]=useState<ReturnType<typeof sharedData>>();
 useEffect(()=>{
  if(!loadCaster)return;
  resources(sharedData());
  return ()=>resources(undefined);
 },[loadCaster]);
 useEffect(()=>{
  if(!loadCaster||!shared)return;
  let cancelled=false;
  fail("");set(undefined);
  loadActor(profile,shared).then(a=>{if(!cancelled){list(a.profiles);select("");set(a)}}).catch(e=>{if(!cancelled)fail(String(e))});
  return ()=>{cancelled=true;set(undefined)};
 },[profile,loadCaster,shared]);
 // The inspection surface binds one skin at a time. Retain the idle target in
 // Bevy before mounting the caster. Distance and clip changes reuse both skins.
 useEffect(()=>{
  failTarget("");setTarget(undefined);
  if(distinct===undefined||!shared)return;
  let cancelled=false,timer:number|undefined;
  const clear=()=>{engine.load_motion("");engine.preview_model("","[]","{}")};
  let preparing=false;
  loadActor(distinct,shared).then(a=>{
   if(cancelled)return;
   const {skin,slots,frame,wait}=a;
   preparing=true;
   if(!engine.preview_character(skin.id,slots,"{}",frame.half*2,0,frame.half)||
      !engine.load_motion(JSON.stringify({...wait,id:skin.id,joints:skin.joints,weights:skin.weights,fabric:skin.fabric})))
    throw Error(text("Ошибка модели цели","Invalid target model"));
   engine.skill_target(skin.id);
   const start=performance.now();
   timer=window.setInterval(()=>{
    if(engine.skill_target_ready()){
     clearInterval(timer);preparing=false;setTarget(a);
    }else if(performance.now()-start>20000){
     clearInterval(timer);engine.skill_target("");clear();failTarget(text("Не удалось привязать цель","Target binding failed"));
    }
   },100);
  }).catch(e=>{if(!cancelled){if(preparing)clear();failTarget(String(e))}});
  return ()=>{cancelled=true;clearInterval(timer);engine.skill_target("");if(preparing)clear();setTarget(undefined)};
 },[distinct,engine,shared]);
 const canBind=enabled&&(distinct===undefined||target?.profile===distinct);
 const npcs=useNpcActors(engine,canBind?shared:undefined,links,actor?.catalog);
 const active=canBind&&!npcs.binding&&actor?.profile===profile?actor:undefined;
 useEffect(()=>{
  update(0);
  if(!active)return;
  const {frame,skin,slots,wait}=active;
  // Upload the skin once. All skill phases use this model's idle bind pose.
  if(!engine.preview_character(skin.id,slots,"{}",frame.half*2,0,frame.half)||
     !engine.load_motion(JSON.stringify({...wait,id:skin.id,joints:skin.joints,weights:skin.weights,fabric:skin.fabric}))){
   fail(text("Ошибка модели или скелета","Invalid model or skeleton"));
   return;
  }
  return ()=>{
   engine.skill_actors("",0,1,"",new Float32Array(),"[]");
   engine.load_motion("");engine.preview_model("","[]","{}");
  };
 },[active,engine]);
 // Parameter edits can reschedule a clip without fetching the motion again.
 const namesKey=JSON.stringify([...new Set(links.map(pawnName).filter(Boolean))]);
 const selection=useMemo(()=>({active,clip,variant,previewShot,namesKey}),[active,clip,variant,previewShot,namesKey]);
 type Playback={pawns:Map<string,PawnMotion>;selection:typeof selection;extra:string;durations:number[];clock:Timing;names:string[];missing:string[];substitute:boolean};
 const [prepared,loaded]=useState<Playback>();
 useEffect(()=>{
  const {active,clip,variant,previewShot}=selection;
  if(!active){loaded(undefined);return}
  let cancelled=false;fail("");
  const automatic=!clip||clip==="client";
  const combo=automatic?resolveCombo(variant,active.frame.name,active.hand,active.menu,active.pawn.clips,active.pawn.slots,previewShot&&!clip):undefined;
  const manual=active.candidates.find(x=>x.id===clip);
  const selected=manual?[manual]:combo?.result??[];
  const missing=combo?.missing??[];
  // Do not concatenate an incomplete combo into a different animation.
  const useIdle=missing.length>0||!selected.length;
  const list=useIdle?[active.idle]:selected;
  const extra=(JSON.parse(selection.namesKey) as string[]).slice(0,4).map(async key=>{
   const name=key+"_"+active.frame.name.toLowerCase();
   const choice=active.menu.find(c=>c.name.toLowerCase()===name);
   if(!choice)return;
   try{return {key,name:choice.name,motion:await active.motion(choice.id)}}catch{return}
  });
  Promise.all([Promise.all(list.map(x=>active.motion(x.id))),Promise.all(extra)]).then(([motions,actors])=>{
   if(cancelled)return;
   const {skin}=active;
   const clock=timing(variant,useIdle?[]:motions,automatic);
   const strip=(c:Motion)=>({...c,id:skin.id,fabric:[],joints:[],weights:[]});
   const phases=useIdle&&!actors.some(Boolean)?[]:motions.map(strip);
   const pawns=new Map<string,PawnMotion>();
   for(const a of actors){
    if(!a||phases.length>=7)continue;
    const clip=phases.push(strip(a.motion));
    pawns.set(a.key,{clip,seconds:a.motion.frames/a.motion.rate,name:a.name});
   }
   loaded({selection,pawns,clock,durations:automatic||clock.marked?clock.durations:[],extra:JSON.stringify(phases),names:list.map(x=>x.name),missing,substitute:!!combo?.substitute});
  }).catch(e=>{if(!cancelled)fail(String(e))});
  return ()=>{cancelled=true};
 },[selection]);
 // Ignore stale results, but leave the existing scene mounted while a clip is fetched.
 const playback=prepared?.selection===selection?prepared:undefined;
 const ready=playback&&npcs.ready?active:undefined;
 const other=ready&&distance>0?(distinct===undefined?ready:target):undefined;
 const pawns=useMemo(()=>playback&&ready&&(playback.pawns.size||npcs.motions?.size||links.some(mirrorCaster))?pawnCues(links,new Map([...playback.pawns,...(npcs.motions??[])]),{
  casterMotion:playback.names.join(" → "),timing:shotTiming(playback.clock,shotSelection?.clock===playback.clock?shotSelection.mode:0,variant?.recovery),targets,chainDelay,
  radius:ready.frame.radius,height:ready.frame.half,target:other?{radius:other.frame.radius,height:other.frame.half}:undefined,
  mode:distance?"other":"self",distance,variant,swapRoles,pawnRelative,simple:false
 }):undefined,[playback,ready,links,distance,other,variant,swapRoles,pawnRelative,npcs.motions,shotSelection,targets,chainDelay]);
 useEffect(()=>{
  if(!ready||!playback)return;
  engine.skill_actors(ready.skin.id,distance*0.01,targets,playback.extra,new Float32Array(playback.durations),JSON.stringify(pawns??[]));
  const start=performance.now();
  let frame=requestAnimationFrame(check);
  function check(){
   const n=engine.skill_actor_count();
   if(n===(distance>0?targets+1:1))update(n);
   else if(performance.now()-start>20000)fail(text("Не удалось привязать персонажа","Actor binding failed"));
   else frame=requestAnimationFrame(check);
  }
  return ()=>cancelAnimationFrame(frame);
 // Reconfigure after releasing a separate target even if the caster and clip
 // are unchanged: the engine must bind the second instance to the caster skin.
 },[ready,engine,distance,playback,distinct,targets,pawns]);
 return {npcIssues:npcs.issues,npcLoading:!npcs.ready,pawns,profile,pick,targetProfile,pickTarget,other,profiles,clip,select,ready,count,options:active?.candidates??[],error:targetError||error,playback:ready?playback:undefined};
}
