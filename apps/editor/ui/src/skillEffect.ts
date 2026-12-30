export type PawnLight={enabled:boolean;rgba:number[];duration:number;radius:number;effect:number};
type ClientLight=Omit<PawnLight,"enabled">&{kind:number;coord:number;pawnType:number};
export function degrees(link:SkillLink){
 return link.rotation??(link.params.RelativeRotation??[0,0,0]).map(v=>((v+32768)&65535)*360/65536-180);
}
export function lightFor(link:SkillLink):PawnLight|undefined{
 if(link.lightOverride)return link.lightOverride;
 const raw=link.params.light;
 if(!raw||raw.kind!==1||!(raw.radius>0)||![12,17].includes(raw.effect))return;
 return {enabled:!!link.params.bPawnLight,rgba:raw.rgba,radius:raw.radius,duration:raw.duration,effect:raw.effect};
}
type TimedLayer={event:number;time:number;stop?:number;flight?:Flight;layer:{count:number;rate:number;params:{InitialDelay?:number;LifetimeRange:number[];Strip?:string;PointLifeTime?:number;RespawnDeadParticles?:boolean}}};
export function layerDuration({layer:l,flight,time,stop}:TimedLayer){
 const count=Math.min(l.count,128);
 const duration=flight?flightEnd(flight.duration,l.params,count,l.rate):(l.params.InitialDelay??0)+(count-1)/l.rate+Math.max(...l.params.LifetimeRange);
 if(stop===undefined)return duration;
 const remaining=Math.max(0,stop-time);
 return !flight&&l.params.RespawnDeadParticles?remaining:Math.min(remaining,duration);
}
// PawnLightParam belongs to the launch, even when it has many child layers.
export function lightCues(links:SkillLink[],stage:Stage,layers:TimedLayer[]){
 if(!stage.bones||stage.mode==="none")return [];
 const plan=schedule(links,stage);
 const spans=new Map<number,number>();
 for(const l of layers)spans.set(l.event,Math.max(spans.get(l.event)??0,layerDuration(l)));
 return plan.flatMap(({index,event,time,stop,slot,chain})=>{
  const link=links[index],light=lightFor(link);
  if(!link.enabled||!light?.enabled||time>600||!spans.has(event))return [];
  const duration=Math.min(light.duration||Math.min(600,spans.get(event)!),stop===undefined?600:stop-time);
  if(duration<=0)return [];
  return [{slot:chain&&!onTarget(link,stage.variant,stage.swapRoles)?Math.max(0,slot-1):slot,time,duration,rgba:light.rgba,effect:light.effect,radius:light.radius,target:(chain&&slot>0||onTarget(link,stage.variant,stage.swapRoles))&&stage.mode!=="self"}];
 });
}

export type ChargeHand={hand:number;name:string;left:number;right:number};
type ChargeSide="right"|"left";
type ChargeForm={form:number;path:string;simple?:string|null};
export type NpcModel={id:number;class:string;mesh:string;model:string|null;surfaces:(string|null)[];half:number;radius:number;drawScale:number};
export type SkillLink={
 npc?:NpcModel|null;
 charges?:ChargeForm[];
 rotation?:number[]|null;lightOverride?:PawnLight|null;
 origin:string; reference:number; name:string; child:string; simple?:string|null;
 enabled:boolean; delay:number; scale:number; rawScale:number|null; offset:number[];
 bone?:string; params:{light?:ClientLight;bAbsolute?:boolean;Action?:string;FlyingTime?:number;AttachOn:string;bSpawnOnTarget:boolean;bRelativeToCylinder:boolean;
 bAdjustLifeTime?:boolean;bAsyncLifeTime?:boolean;bShotAndDrain?:boolean;bHermiteInterpolation?:boolean;ControlPointOffset?:number[][];bOnMultiTarget?:boolean;bChaining?:boolean;bChanneling?:boolean;
 EffectPawnClassID?:number;bEffectPawnIsNpc?:boolean;SequenceName?:string;AnimStartFrame?:number;AnimEndFrame?:number;
 EtcEffect?:number;EtcEffectInfo?:number;BR_Tag?:string;bChangeHand?:boolean;bBezierCurve?:boolean;bPawnLight?:boolean;RelativeRotation?:number[];BR_ForceLifeTime?:number}
};
export type SkillVariant={
 castStyle?:number;levels?:[number,number,number][];id:number;min:number;max:number;code:string;cast:number;recovery:number;range:number;aliases:string[];slot:number;
};
type ClipChoice={id:string;name:string};
export type TimedMotion={rate:number;frames:number;events?:[number,string,number][];notifications?:Record<string,{kind:string}>};
export type ShotMode=number|"all";
export type Timing={hasPre?:boolean;hasChannel?:boolean;shots?:number[];mode?:ShotMode;durations:number[];shot:number;pre:number;channel:number;total:number;marked:boolean};
export type CastSlots=Record<number,Record<number,string>>;
export type PawnMotions={clips:Record<string,number[]>;slots:CastSlots};
const castSlot:Record<string,number>={
 castshort:66,castmid:67,castlong:68,castend:69,magicthrow:70,magicshot:71,magicnotarget:72,
 castshort2:87,castmid2:88,castlong2:89,castend2:90
};
export function resolveCombo(v:SkillVariant|undefined,profile:string,hand:number,menu:ClipChoice[],pawn:Record<string,number[]>,slots:CastSlots={},previewShot=false){
 const result:ClipChoice[]=[],missing:string[]=[];
 const lookup=new Map(menu.map(x=>[x.name.toLowerCase(),x]));
 const suffix="_"+profile.toLowerCase();
 const rows=Object.entries(pawn).flatMap(([name,weapons])=>{
  const lower=name.toLowerCase(),choice=lookup.get(lower);
  if(!choice||!lower.endsWith(suffix))return [];
  const stem=lower.slice(0,-suffix.length);
  return [{choice,stem,weapons}];
 });
 // Only a projectile with no declared sequence may use a labelled preview pose.
 const substitute=previewShot&&!v?.aliases.length;
 for(const alias of substitute?["MagicThrowAnimName"]:v?.aliases??[]){
  const stem=alias.toLowerCase().replace(/animname$/,"");
  const table=slots[castSlot[stem]];
  if(table){
   const all=new Set(Object.values(table));
   const name=table[hand]??(all.size===1?table[0]??[...all][0]:undefined);
   const match=name&&lookup.get(name.toLowerCase());
   if(match)result.push(match);
   else missing.push(alias);
   continue;
  }
  const matches=rows.filter(x=>x.stem===stem||x.stem.replace(/_(hand|1hs|2hs|dual|pole|bow|bowgun|dual_dagger|dagger|crossbow|fist|staff|2hb|rapier|dual_fist)$/,"")===stem);
  const preferred=matches.filter(x=>x.weapons.includes(hand));
  const valid=preferred.length?preferred:matches;
  if(valid.length===1)result.push(valid[0].choice);
  else missing.push(alias);
 }
 return {result,missing,substitute:substitute&&result.length===1};
}
export function timing(v:SkillVariant|undefined,clips:TimedMotion[],automatic=true):Timing {
 const durations=clips.map(c=>c.frames/c.rate);
 const events=clips.flatMap((clip,i)=>(clip.events??[]).flatMap(([fraction,,ref])=>{
  const kind=clip.notifications?.[String(ref)]?.kind;
  return kind&&fraction>=0&&fraction<=1?[{kind,i,fraction}]:[];
 }));
 events.sort((a,b)=>a.i-b.i||a.fraction-b.fraction);
 const cue=(kind:string)=>events.find(x=>x.kind===kind);
 const sum=(count:number)=>durations.slice(0,count).reduce((a,b)=>a+b,0);
 const stamp=(e:typeof events[number])=>sum(e.i)+durations[e.i]*e.fraction;
 const hit=cue("AttackShot"),channel=cue("Channeling"),pre=cue("AttackPreShot");
 // Keep relative clip lengths while aligning the first attack notify to the DAT hit time.
 if(automatic&&v&&v.cast>0&&hit&&stamp(hit)>0){
  const scale=v.cast/stamp(hit);
  for(let i=0;i<=hit.i;i++)durations[i]*=scale;
 }
 const shot=hit?stamp(hit):v?.cast??0;
 const shots=[...new Set(events.filter(e=>e.kind==="AttackShot").map(stamp))];
 return {durations,shot,shots,hasPre:!!pre,hasChannel:!!channel,pre:pre?stamp(pre):shot,channel:channel?stamp(channel):shot,
  total:Math.max(sum(clips.length),shot+(v?.recovery??0)),marked:!!hit};
}
// Preview only. An AttackShot may belong to a weapon combo rather than the skill.
// Keep the first marker by default and never retime the pose when choosing another.
export function shotTiming(clock:Timing,mode:ShotMode,recovery=0):Timing {
 const shots=clock.shots;
 if(!shots||shots.length<2)return clock;
 const i=mode==="all"?0:mode;
 if(shots[i]===undefined)return clock;
 const shot=shots[i],last=mode==="all"?shots[shots.length-1]:shot;
 return {...clock,mode,shot,pre:clock.hasPre?clock.pre:shot,channel:clock.hasChannel?clock.channel:shot,total:Math.max(clock.total,last+recovery)};
}
export function actionTime(action:string|undefined,flight:number|undefined,t:Timing|undefined){
 if(!t)return action==="ExplosionAction"?Math.max(0,flight??0):0;
 switch(action){
  case "ChannelingAction":return t.channel;
  case "PreshotAction":return t.pre;
  case "UnionTargetAction":case "ShotAction":return t.shot;
  case "ExplosionAction":return t.shot+Math.max(0,flight??0);
  default:return 0;
 }
}

export type TargetMode="auto"|"self"|"other"|"none";
// Skillgrp CastStyle 4 (drain) starts the shot at the victim, including attached flashes.
// Keep this on the selected variant: multiple skills can use the very same launch graph.
function drainShot(link:SkillLink,variant?:SkillVariant){
 return variant?.castStyle===4&&link.params.Action==="ShotAction";
}
// Invert the resolved role once, after applying client phase and flight flags.
export function onTarget(link:SkillLink,variant?:SkillVariant,swapRoles=false){
 return (link.params.bSpawnOnTarget||drainShot(link,variant))!==swapRoles;
}
export function separateTarget(mode:TargetMode,links:SkillLink[],variant?:SkillVariant,projectiles?:Projectiles,simple=false,swapRoles=false){
 return mode==="other"||mode==="auto"&&((variant?.range??0)>0||links.some(l=>l.enabled&&(l.params.bChaining||onTarget(l,variant,swapRoles)||projectiles?.[simple&&l.simple||l.child])));
}
export function boneFor(link:SkillLink,bones:string[]){
 const names:Record<string,string>={AM_LH:"Bip01_L_Hand",AM_RH:"Bip01_R_Hand",AM_RA:"Bip01_R_Forearm",AM_LA:"Bip01_L_Forearm",AM_Wing:"Wing"};
 const name=names[link.params.AttachOn]??link.bone;
 if(!name)return;
 const key=(n:string)=>n.replace(/[ _]/g,"").toLowerCase();
 const i=bones.findIndex(b=>key(b)===key(name));
 return i<0?undefined:i;
}
type Participant={hand?:number;radius:number;height:number;bones?:string[];projected?:number};
export type Stage=Participant&{casterMotion?:string;pawns?:PawnCue[];pawnRelative?:boolean;chargeHands?:ChargeHand[];chargeType?:number;targets?:number;chainDelay?:number;hold?:number;swapRoles?:boolean;ribbonJoint?:number;casting?:number;target?:Participant;projectiles?:Projectiles;variant?:SkillVariant;timing?:Timing;mode:TargetMode;simple:boolean;distance:number};
export const defaultStage:Stage={mode:"auto",simple:false,distance:120,radius:25,height:90};
export function chargeWeapon(link:SkillLink,stage:Stage){
 const owner=participant(stage,onTarget(link,stage.variant,stage.swapRoles));
 const hand=stage.chargeType??(stage.mode==="none"?1:owner.hand);
 return stage.chargeHands?.find(w=>w.hand===hand);
}
export function chargePlan(link:SkillLink,stage:Stage){
 const rule=chargeWeapon(link,stage);
 if(!rule||!link.charges?.length)return [];
 return (["right","left"] as const).flatMap(side=>{
  const form=rule[side];
  const fx=form&&link.charges?.find(c=>c.form===form);
  return fx?[{side,path:stage.simple&&fx.simple||fx.path}]:[];
 });
}
export const childPath=(link:SkillLink,stage:Stage)=>stage.simple&&link.simple||link.child||chargePlan(link,stage)[0]?.path||"";

export function bladeJoint(bones:string[],right:boolean){
 const normalized=bones.map(n=>n.replace(/[ _]/g,"").toLowerCase());
 const weapon=normalized.indexOf(right?"weaponrbone":"weaponlbone");
 return weapon>=0?weapon:normalized.indexOf(right?"bip01rhand":"bip01lhand");
}

export type Projectiles=Record<string,{speed:number;acceleration:number}>;
type Flight={duration:number;distance:number;reverse:boolean;controls:number[][];hermite:boolean;acceleration_share:number};
export function flightEnd(duration:number,params:{Strip?:string;PointLifeTime?:number;RespawnDeadParticles?:boolean;InitialDelay?:number;LifetimeRange:number[]},count:number,rate:number){
 if(params.Strip==="trail")return duration+Math.max(0,params.PointLifeTime??0);
 if(params.Strip||params.RespawnDeadParticles)return duration;
 const delay=params.InitialDelay??0;
 const emitted=Math.min(count,Math.ceil((duration-delay)*rate));
 if(emitted<=0)return duration;
 return Math.max(duration,delay+(emitted-1)/rate+Math.max(...params.LifetimeRange));
}
export function participant(stage:Stage,target:boolean):Participant{
 return target&&stage.mode!=="self"&&stage.mode!=="none"&&stage.target?stage.target:stage;
}
// Apply one profile multiplier to the child, without changing the authored ScaleSize.
export function profileFactor(link:SkillLink,stage:Stage){
 if(stage.mode==="none")return 1;
 return (onTarget(link,stage.variant,stage.swapRoles)?participant(stage,true).projected:stage.casting)??1;
}
function projectile(link:SkillLink,stage:Stage):Flight|undefined{
 const p=link.params,prop=stage.projectiles?.[childPath(link,stage)];
 if(!prop||stage.mode==="self")return;
 const distance=stage.distance;
 let duration=p.FlyingTime??0,acceleration_share=0;
 if(duration<=0){
  // Positive root of d = v*t + a*t²/2, stable when a is near zero.
  const a=Math.max(0,prop.acceleration),v=Math.max(0,prop.speed);
  duration=2*distance/(v+Math.sqrt(v*v+2*a*distance));
  if(!(duration>0&&duration<=600))return;
  acceleration_share=Math.min(1,0.5*a*duration*duration/distance);
 }
 const reverse=p.bShotAndDrain?!stage.swapRoles:onTarget(link,stage.variant,stage.swapRoles);
 // Mirror flight.rs. Only the incoming handle of a cubic is destination-relative.
 const controls=p.bBezierCurve?(p.ControlPointOffset??[]).map((point,i,all)=>
  scaledOffset(point,p.bRelativeToCylinder,participant(stage,all.length===2&&i===1?!reverse:reverse))):[];
 return {duration,distance,reverse,controls,hermite:!!p.bHermiteInterpolation,acceleration_share};
}
export function scaledOffset(offset:number[],relative:boolean,stage:Participant){
 return offset.map((v,j)=>relative?v*(j===2?stage.height:stage.radius):v);
}
export function targetCount(links:SkillLink[],stage:Stage){
 if(stage.mode==="none"||!separateTarget(stage.mode,links,stage.variant,stage.projectiles,stage.simple,stage.swapRoles))return 1;
 return links.some(l=>l.enabled&&(l.params.bOnMultiTarget||l.params.bChaining))?Math.max(1,Math.min(3,Math.trunc(stage.targets??1))):1;
}
export function supported(l:SkillLink){return !!l.params.bChanneling||l.params.Action==="ChannelingAction"}
export function schedule(links:SkillLink[],stage:Stage){
 const count=targetCount(links,stage);
 // Same spacing as skill_actors::placement. Travel time follows the actual lane.
 const lane=(slot:number)=>({...stage,distance:Math.hypot(stage.distance,(slot-(count-1)/2)*125)});
 const flights=links.map(link=>projectile(link,lane(0)));
 // One shared explosion group, even for paired/multiple shots.
 const arrivals=links.flatMap((link,i)=>link.params.Action==="ShotAction"&&flights[i]?[link.delay+flights[i]!.duration]:[]);
 const hit=stage.mode==="self"?0:arrivals.length?Math.min(...arrivals):undefined;
 const clock=stage.timing;
 const first=typeof clock?.mode==="number"?clock.mode:0;
 // Drain projectiles without their own binding share the preceding trail's pivot
 // at the same shot time. Resolve it once per group, before duplicating shot markers.
 const trails=new Map<number,SkillLink>();
 const plan=links.map((link,i)=>{
  const {params:p,delay}=link;
  const flight=flights[i];
  let origin:SkillLink|undefined;
  if(drainShot(link,stage.variant)&&!link.bone){
   if(link.enabled&&p.AttachOn==="AM_Trail"&&!stage.projectiles?.[childPath(link,stage)])trails.set(delay,link);
   if(flight&&p.AttachOn==="AM_None"&&link.offset.every(v=>v===0))origin=trails.get(delay);
  }
  const base=actionTime(p.Action,hit??p.FlyingTime,stage.timing);
  const time=base+delay;
  // Salvation stores an explicit duration on some launches. For ordinary
  // casting visuals, the best client-side end cue is the release marker.
  const force=p.BR_ForceLifeTime??0;
  const shot=stage.timing?.shot??0;
  const cast=p.Action==="CastingAction"||p.Action==="ChannelingAction"||p.Action==="PreshotAction";
  let stop=force>0?time+Math.min(force,600):
   !flight&&cast&&p.bAdjustLifeTime&&!p.bAsyncLifeTime&&shot>time?shot:undefined;
  if(supported(link)){
   const duration=stage.hold??(shot>time?shot-time:undefined);
   if(duration!==undefined)stop=Math.min(stop??Infinity,time+duration);
  }
  const repeat=p.Action==="ShotAction"||p.Action==="ExplosionAction";
  const ordinal=repeat?first:0;
  return {time,flight,origin,stop,slot:0,chain:!!p.bChaining,index:i,event:ordinal*links.length+i+1,ordinal,repeat};
 });
 // Preserve the first block in inspector order. Repeated launches need distinct
 // IDs for linked emitters and lights, even when two shots use the same asset.
 if(clock?.mode==="all"&&clock.shots){
 const repeat=plan.filter(x=>x.repeat);
 clock.shots.forEach((shot,ordinal)=>{
  if(!ordinal)return;
  const delta=shot-clock.shot;
  for(const x of repeat){
   plan.push({...x,ordinal,event:ordinal*links.length+x.index+1,time:x.time+delta,
    stop:x.stop===undefined?undefined:x.stop+delta});
  }
 });
 }
 // Preserve a single caster group. Extra slots get their own emitter namespace.
 const primary=plan.slice();
 const chainPhases=new Set(links.filter(l=>l.enabled&&l.params.bChaining).map(l=>l.params.Action));
 let event=Math.max(0,...primary.map(x=>x.event));
 for(let slot=1;slot<count;slot++){
  const view=lane(slot);
  const arrivals=links.flatMap(l=>{
   if(!l.enabled||!l.params.bOnMultiTarget||l.params.Action!=="ShotAction")return [];
   const f=projectile(l,view);
   return f?[l.delay+f.duration]:[];
  });
  for(const x of primary){
   const l=links[x.index];
   if(!l.enabled||!(x.chain||l.params.bOnMultiTarget&&(onTarget(l,stage.variant,stage.swapRoles)||x.flight)))continue;
   // Target flashes in the same phase follow their beam, retaining SpawnDelay.
   const step=x.chain||chainPhases.has(l.params.Action)&&!x.flight;
   const delta=step?slot*(stage.chainDelay??0.12):
    l.params.Action==="ExplosionAction"&&arrivals.length&&hit!==undefined?Math.min(...arrivals)-hit:0;
   plan.push({...x,slot,event:++event,time:x.time+delta,flight:projectile(l,view),
    stop:x.stop===undefined?undefined:x.stop+delta});
  }
 }
 return plan;
}

// Standalone preview anchors are in UE centimetres. Axis conversion is done once in Bevy.
export function launches<L>(layers:L[],links:SkillLink[],children:Record<string,L[]|null>,stage:Stage){
 const plan=schedule(links,stage);
 let extraEvent=plan.reduce((id,e)=>Math.max(id,e.event),0);
 const result=layers.map((layer,index)=>({layer,chargeSide:undefined as ChargeSide|undefined,slot:0,chain:false,rotation:[0,0,0],flight:undefined as Flight|undefined,stop:undefined as number|undefined,event:0,index,ordinal:0,time:0,scale:1,offset:[0,0,0],actor:undefined as boolean|undefined,bone_index:undefined as number|undefined,fixed:false,absolute:false}));
 plan.forEach(({index,ordinal,event,flight,origin,time,stop,slot,chain})=>{
  const link=links[index];
  if(!link.enabled)return;
  const target=flight?.reverse??onTarget(link,stage.variant,stage.swapRoles);
  if(stop!==undefined&&stop<=time)return;
  if(stage.mode==="self"&&stage.projectiles?.[childPath(link,stage)])return;
  const owner=participant(stage,target);
  const pivot=origin??link;
  const offset=launchOffset(pivot,links,stage,owner);
  if(!flight&&!stage.bones&&target&&(separateTarget(stage.mode,links,stage.variant,stage.projectiles,stage.simple,stage.swapRoles)||stage.mode==="none"&&plan.some(x=>x.flight)))offset[0]+=stage.distance;
  const actor=stage.bones?target:undefined;
  const bone_index=owner.bones?boneFor(link,owner.bones):undefined;
  const rotation=degrees(link).slice();
  // Moving a caster-authored flash to the victim does not change its facing.
  const faceCaster=flight?.reverse??(link.params.bSpawnOnTarget!==!!stage.swapRoles);
  if(!link.params.bAbsolute&&faceCaster&&separateTarget(stage.mode,links,stage.variant,stage.projectiles,stage.simple,stage.swapRoles))rotation[1]+=180;
  const fixed=["AM_BoneLocation","AM_AliasLocation"].includes(link.params.AttachOn);
  // Each hand needs an independent event for linked emitters. A command may
  // coexist with an ordinary EffectClass on the same client launch.
  const groups:{path:string;side?:ChargeSide}[]=[];
  const ordinary=stage.simple&&link.simple||link.child;
  if(ordinary)groups.push({path:ordinary});
  groups.push(...chargePlan(link,stage));
  groups.forEach(({path,side},i)=>{
   const id=i?++extraEvent:event;
   const joint=side&&owner.bones?bladeJoint(owner.bones,side==="right"):bone_index;
   if(side&&joint!==undefined&&joint<0)return;
   for(const layer of children[path]??[]){
    result.push({layer,chargeSide:side,slot,chain,rotation,index,ordinal,event:id,time,flight,stop,scale:link.scale*profileFactor(link,stage),offset,actor,bone_index:joint,fixed,absolute:!!link.params.bAbsolute});
   }
  });
 });
 return result;
}

type VisibleLaunch=TimedLayer&{chargeSide?:ChargeSide;slot?:number;index:number;ordinal:number};
export function launchTimeline(active:VisibleLaunch[],pawns?:PawnCue[]){
 // Several emitters, including a possible trail, can belong to one launch.
 const entries=new Map<number,{pawn?:string;cycle:boolean;chargeSide?:ChargeSide;slot:number;event:number;index:number;ordinal:number;start:number;end:number;arrival?:number;reverse?:boolean}>();
 for(const l of active){
  // Local emitters share Bevy event 0 so references between them still work.
  // Use a separate negative key only in the player.
  const key=l.event||-1-l.index;
  const start=l.time+(l.event?0:l.layer.params.InitialDelay??0);
  if(start>600)continue;
  const end=l.time+layerDuration(l);
  const cycle=!!l.layer.params.RespawnDeadParticles&&l.stop===undefined&&!l.flight;
  const prev=entries.get(key);
  if(prev){prev.end=Math.max(prev.end,end);prev.cycle||=cycle;continue}
  const arrival=l.flight?l.time+l.flight.duration:undefined;
  entries.set(key,{event:key,slot:l.slot??0,chargeSide:l.chargeSide,cycle,index:l.index,ordinal:l.ordinal,start,end,
   arrival:arrival!==undefined&&arrival<=(l.stop??Infinity)?arrival:undefined,reverse:l.flight?.reverse});
 }
 let next=Math.max(0,...entries.keys());
 for(const p of pawns??[]){
  entries.set(++next,{pawn:p.name,event:next,index:p.index,slot:p.slot,ordinal:p.ordinal,start:p.start,end:p.end,cycle:false});
 }
 return [...entries.values()].sort((a,b)=>a.start-b.start||a.index-b.index||a.event-b.event);
}

// Salvation Engine.u enum order. Preserve unknown indices in the inspector.
const effects=["None","FireCracker","SoulShot","SpiritShot","Cubic","SoundCrystal","JewelShot","PetJewelShot"];
const grades=["None","FireCrackerSmall","FireCrackerMiddle","FireCrackerLarge","GradeNone","GradeD","GradeC","GradeB","GradeA","GradeS","GradeR"];
export function commandsOf({params:p}:SkillLink){
 const names:string[]=[];
 if(p.EffectPawnClassID!==undefined&&p.EffectPawnClassID>=0)names.push([p.bEffectPawnIsNpc?"NPC":"Pawn",p.EffectPawnClassID,p.SequenceName,p.AnimStartFrame??0,"→",p.AnimEndFrame??1].join(" "));
 if(p.EtcEffect)names.push("EET_"+(effects[p.EtcEffect]??p.EtcEffect)+(p.EtcEffectInfo?" · EEP_"+(grades[p.EtcEffectInfo]??p.EtcEffectInfo):""));
 if(p.BR_Tag)names.push("BR_Tag · "+p.BR_Tag);
 if(p.bChangeHand)names.push("bChangeHand");
 return names;
}
type CameraClass={path:string;settings?:{EarthQuakeEffectDist?:number;EarthQuakeInfos?:{StartTimeInSec:number;MaintainTimeInSec:number;ShakeAmplitude:number;Frequency:number}[]}};
export type Commands=Record<string,{CastingCameraEffectInfoClass?:CameraClass;ShotCameraEffectInfoClass?:CameraClass;
 bUseQuake?:boolean;ShakeTime?:number;ShakeIntensity?:number;ShakeVector?:number[];ShakeRange?:number;EQ_InitialDelay?:number}>;
type Shake={vector?:number[];name:string;start:number;duration:number;amplitude:number;frequency:number};
export function cameraCues(links:SkillLink[],stage:Stage,commands?:Commands){
 const cues:Shake[]=[];
 if(!commands||!links.length)return cues;
 const scenario=commands[links[0].origin];
 const clock=stage.timing;
 const add=(camera:CameraClass|undefined,time:number)=>{
  for(const q of camera?.settings?.EarthQuakeInfos??[]){
   cues.push({name:camera!.path,start:time+q.StartTimeInSec,duration:q.MaintainTimeInSec,amplitude:q.ShakeAmplitude,frequency:q.Frequency});
  }
 };
 add(scenario?.CastingCameraEffectInfoClass,0);
 for(const t of clock?.mode==="all"&&clock.shots?.length?clock.shots:[clock?.shot??0])add(scenario?.ShotCameraEffectInfoClass,t);
 for(const x of schedule(links,stage)){
  const l=links[x.index],name=childPath(l,stage),q=commands[name];
  if(l.enabled&&q?.bUseQuake&&q.ShakeTime&&x.slot===0){
   cues.push({name,vector:q.ShakeVector,start:x.time+(q.EQ_InitialDelay??0),duration:q.ShakeTime,amplitude:(q.ShakeIntensity??100)/100,frequency:30});
  }
 }
 return cues;
}
// Bounded, deterministic preview displacement in metres. Recompute on seek.
export function shakeAt(cues:Shake[],time:number){
 let x=0,y=0;
 for(const cue of cues){
  const t=time-cue.start;
  if(t<0||t>=cue.duration)continue;
  const a=0.012*cue.amplitude*(1-t/cue.duration);
  const phase=t*cue.frequency*Math.PI*2;
  x+=a*(cue.vector?cue.vector[0]+0.5*cue.vector[2]:1)*Math.sin(phase*0.71);
  y+=a*(cue.vector?cue.vector[1]+0.5*cue.vector[2]:1)*Math.sin(phase*0.87);
 }
 return [x,y] as const;
}

export function pawnName(l:SkillLink){
 const p=l.params;
 return p.EffectPawnClassID===0&&p.bEffectPawnIsNpc===false&&p.Action==="CastingAction"?p.SequenceName?.toLowerCase():undefined;
}
// Without a named sequence these caster copies follow the current pose.
// Visibility still belongs to the launch, including its independent delay.
export function mirrorCaster(l:SkillLink){
 const p=l.params;
 return p.EffectPawnClassID===0&&p.bEffectPawnIsNpc===false&&p.Action==="CastingAction"&&!p.SequenceName;
}
// A volley can carry the exact lateral offsets of an unnamed caster formation.
// Keep the projectile height cylinder-relative. Only Y follows the copy units.
export function formationShot(l:SkillLink,links:SkillLink[],stage:Stage){
 return l.params.Action==="ShotAction"&&l.params.bRelativeToCylinder&&!!stage.projectiles?.[childPath(l,stage)]&&l.offset[1]!==0&&
  links.some(c=>mirrorCaster(c)&&c.params.bRelativeToCylinder&&c.offset[1]===l.offset[1]&&c.offset[0]===l.offset[0]&&
   onTarget(c,stage.variant,stage.swapRoles)===onTarget(l,stage.variant,stage.swapRoles));
}
export function launchOffset(l:SkillLink,links:SkillLink[],stage:Stage,owner:Participant){
 const isPawn=mirrorCaster(l)||!!pawnName(l)||!!npcKey(l);
 const result=scaledOffset(l.offset,l.params.bRelativeToCylinder&&(!isPawn||!!stage.pawnRelative),owner);
 if(!stage.pawnRelative&&formationShot(l,links,stage))result[1]=l.offset[1];
 return result;
}
export function npcKey(l:SkillLink){
 const {EffectPawnClassID:id,bEffectPawnIsNpc,SequenceName}=l.params;
 if(!bEffectPawnIsNpc||!id||id<=0||!SequenceName)return;
 // Include slot assignments in the template identity, separate from cue transforms.
 const identity=l.npc?JSON.stringify([id,l.npc.model,l.npc.surfaces]):String(id);
 return identity+":"+SequenceName.toLowerCase();
}
export type PawnMotion={clip:number;seconds:number;name:string};
export type PawnCue={mirror:boolean;npc?:string;slot:number;ordinal:number;index:number;clip:number;start:number;end:number;first:number;last:number;offset:number[];rotation:number[];scale:number;target:boolean;name:string};
export function pawnCues(links:SkillLink[],motions:Map<string,PawnMotion>,stage:Stage){
 const out:PawnCue[]=[];
 for(const {index,slot,ordinal,time:start,stop} of schedule(links,stage)){
  const l=links[index],npc=npcKey(l),key=npc??pawnName(l),mirror=mirrorCaster(l);
  const m=mirror&&stage.casterMotion?{name:stage.casterMotion,clip:0,seconds:(stop??stage.timing?.total??0)-start}:key&&motions.get(key);
  if(!m||!l.enabled||out.length>=24)continue;
  const first=l.params.AnimStartFrame??0,last=l.params.AnimEndFrame??1;
  if(!(first>=0&&last>first&&last<=1))continue;
  const force=l.params.BR_ForceLifeTime??0;
  const end=Math.min(600,start+(force>0?force:m.seconds*(last-first)));
  if(!(end>start))continue;
  const target=onTarget(l,stage.variant,stage.swapRoles);
  const offset=launchOffset(l,links,stage,participant(stage,target));
  const scale=l.npc?.drawScale??0;
  out.push({mirror,npc,slot,ordinal,index,clip:m.clip,name:m.name,start,end,first,last,offset,scale:l.scale*(scale>0?scale:1),rotation:degrees(l),target});
 }
 return out;
}
