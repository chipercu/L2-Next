import {useProfileScales} from "./profileEffects";
import {participant,profileFactor,onTarget} from "./skillEffect";
import {useSkillActors} from "./skillActors";
import {formationShot,launchOffset,mirrorCaster,npcKey,pawnName,type ChargeHand,bladeJoint,chargePlan,chargeWeapon,type Commands,commandsOf,shakeAt,cameraCues,targetCount,supported,type Timing,type ShotMode,shotTiming,launchTimeline,timing,schedule,scaledOffset,layerDuration,lightCues,lightFor,degrees,type PawnLight,type Projectiles,type SkillVariant,separateTarget,boneFor,childPath,launches,defaultStage,type Stage,type SkillLink} from "./skillEffect";
import {useEffect,useRef,useState,useMemo} from "react";
import {createPortal} from "react-dom";
import {Box,Sparkles,Zap,ArrowLeft, Plus, Save, Trash2, Copy, RotateCcw, Play, Pause, Repeat, Focus, X, Search, ChevronLeft, ChevronRight, Eye, EyeOff} from "lucide-react";
import type {Engine} from "./surface";
import {request} from "./sources";

const t=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
import {renderSections,type Section,type TextureSequence} from "./effectSurface";
function sequenceInfo(a?:TextureSequence){
 if(!a)return null;
 return <small className={a.fps?"":"fx-warning"}>{a.frames.length} {t("кадр.","frames")} · {a.fps?(a.approximate?"≈ ":"")+Number(a.fps.toFixed(2))+" FPS":t("Задайте FPS в редакторе текстуры","Set FPS in the texture editor")}</small>
}
function SectionInfo({s,meshBlend,style,i}:{s:Section;meshBlend?:boolean;style:number;i:number}){
 const slot=renderSections([s])?.[0],binding=slot?.binding,plan=binding?.plan,env=slot?.environment;
 const motion=plan?.ops.some(op=>op.op==="sequence"||op.op==="fire"||Array.isArray(op.uv)&&op.uv.length);
 const mode=meshBlend?(slot?.blend??binding?.mode??s.mode):null;
 return <div className="fx-slot">
   {(plan?.ids[0]||s.texture)&&<img src={url(plan?.ids[0]||s.texture)} alt=""/>}
   <div><b>{s.name||t("Только цвет частиц","Particle tint only")}</b>
    <small>{t("Секция","Section")} {i+1} · {t("слот","slot")} {s.slot} · {mode??drawStyles[style]??style}{mode==="mask"&&" · "+t("порог","cutoff")+" "+(binding?.alphaRef??s.cutoff??128)}</small>
    {plan&&<small>{t("Текстур","Textures")} · {plan.ids.length}{motion?" · "+t("Анимация / UV","Animation / UV"):""}{plan.partial?" · "+t("Частично","Partial"):""}</small>}
    {s.graphs?.length&&!plan?<small className="fx-warning">{t("Не удалось собрать материал","Could not resolve material")}</small>:null}
    {s.missing&&<small className="fx-warning">{t("Не найдено","Missing")} · {s.missing}</small>}
    {env&&<small>{"meshUv" in env?t("Блик по UV сетки","Mesh UV highlight"):"TexEnvMap · "+t("Отражение","Reflection")}{env.faces?.length===6?" · Cube":""}{"mask" in env&&env.mask?" · "+t("Маска","Mask"):""}</small>}
    {Object.entries(s.sequences??{}).map(([id,v])=><div key={id}>{sequenceInfo(v)}</div>)}
    {sequenceInfo(s.animation)}
   </div>
 </div>
}
const drawStyles=["Regular","AlphaBlend","Modulated","Translucent","AlphaModulate","Darken","Brighten"];
const coordinateModes=["Independent","Relative","Absolute","RelativeRotation","Spray","RelativePosition","ScreenAbsolute","ScreenRelative"];
function coordinateHint(mode:number){
 return [
  t("При рождении фиксируются позиция и исходный поворот запуска.","Birth position and original launch rotation."),
  t("Частицы следуют за перемещением и поворотом источника.","Particles follow source position and rotation."),
  t("Позиция фиксируется при рождении, оси совпадают с мировыми.","World axes at the birth position."),
  t("Позиция фиксируется при рождении, поворот следует за источником.","Follows rotation at the birth position."),
  t("При рождении фиксируются текущие позиция и поворот сопла.","Each particle keeps the nozzle pose at emission."),
  t("Позиция следует за источником, поворот фиксируется при рождении.","Follows position with rotation fixed at emission."),
  t("Приближение в плоскости камеры у центра кадра.","Approximation on the camera plane at screen center."),
  t("Приближение в плоскости камеры у источника.","Camera plane approximation at the source.")
 ][mode];
}
type Params={
 EmitterRotationRate?:number[];RandomSubdivisionStep?:number;
 ProjectionNormal?:number[];ParticlesPerSecond?:number;ForcedLifeTime?:boolean;
 TextureUSubdivisions?:number;TextureVSubdivisions?:number;SubdivisionStart?:number;SubdivisionEnd?:number;
 BlendBetweenSubdivisions?:boolean;UseRandomSubdivision?:boolean;UseDirectionAs?:number;SoftDistanceCm?:number;
 CoordinateSystem?:number;
 SceneLighting?:boolean;bUseDynamicLights?:boolean;UseParticleColor?:boolean;ScaleGlow?:number;
 AlphaTest?:boolean;AlphaRef?:number;EmitterLight?:number[];FadeInFactor?:number[];FadeOutFactor?:number[];
 EmitterRef?:number;BranchEmitter?:number;BranchEmitterRef?:number;UseBranching?:boolean;LinkupLifetime?:boolean;IgnoreFloor?:boolean;
 BranchProbability?:number[];BranchHFPointsRange?:number[];BranchSpawnAmountRange?:number[];
 Strip?:"beam"|"trail"|"ribbon"|"spark";
 SampleRate?:number;NumPoints?:number;RibbonWidth?:number;PointOriginOffset?:number;MinSampleDist?:number;
 RibbonTextureUScale?:number;RibbonTextureVScale?:number;bLengthBasedTextureU?:boolean;
 LineSegmentsRange?:number[];TimeBeforeVisibleRange?:number[];TimeBetweenSegmentsRange?:number[];
 TrailLocation?:number;TrailShadeType?:number;UseCrossedSheets?:boolean;VelocityMinThreshold?:number;
 RotatingSheets?:number;NoiseDeterminesEndPoint?:boolean;bApllyLFNoiseSmootly?:boolean;bApllyBezierCurve?:boolean;
 DynamicHFNoiseRange?:number[][];HighFrequencyNoiseRange?:number[][];LowFrequencyNoiseRange?:number[][];
 DynamicHFNoisePointsRange?:number[];DynamicTimeBetweenNoiseRange?:number[];ControlPoints?:number[][];RenderingDensity?:number;
 MaxPointsPerTrail?:number;PointLifeTime?:number;DistanceThreshold?:number;HighFrequencyPoints?:number;LowFrequencyPoints?:number;BeamTextureUScale?:number;BeamTextureVScale?:number;DetermineEndPointBy?:number;
 RenderTwoSided?:boolean;UseSectionMaterials?:boolean;UseMeshBlendMode?:boolean;CustomMaterials?:string[];
 LifetimeRange:number[]; StartSizeRange:number[][]; ColorMultiplierRange:number[][]; Opacity:number;
 Acceleration?:number[]; StartLocationOffset?:number[]; StartVelocityRange?:number[][]; VelocityLossRange?:number[][]; StartLocationShape?:number; StartLocationPolarRange?:number[][];
 StartLocationRange?:number[][]; InitialDelay?:number; RespawnDeadParticles?:boolean; UseRevolution?:boolean; RevolutionsPerSecondRange?:number[][]; UniformSize?:boolean; FadeIn?:boolean; FadeOut?:boolean;
 FadeInEndTime?:number; FadeOutStartTime?:number; SpinParticles?:boolean; SpinsPerSecondRange?:number[][];StartSpinRange?:number[][];
 UseColorScale?:boolean; UseSizeScale?:boolean; ColorScale?:number[][]; SizeScale?:number[][];
};
type Layer={animation?:TextureSequence;sections?:Section[];mesh?:string|null;meshSource?:string;name:string;enabled:boolean;texture:string;source:string;count:number;rate:number;style:number;params:Params};
type Effect={chargeHands?:ChargeHand[];commands?:Commands;swapRoles?:boolean;projectiles?:Projectiles;variants?:SkillVariant[];path:string;title:string;revision:string;removed:boolean;imported:boolean;references:number;canReset:boolean;
 links:SkillLink[];children:Record<string,Layer[]|null>;layers:Layer[];others:{name:string;kind:string;source:string}[]};
type SkillLabel={id:number;name:string;icon?:string|null};
type SkillInfo=SkillLabel&{level:number;sublevel:number;description:string;caption:string;extra:string;source:string};
type Entry={skill?:SkillLabel;animation?:TextureSequence;sections?:Section[];texture?:string;path:string;title:string;modified:boolean;package:string};
const api=<T,>(action:string,args:object={})=>request<T>("effectEditor",{action,...args});
const url=(id:string)=>"/assets/textures/"+encodeURIComponent(id)+".png";
function blank():Effect{
 return {path:"",title:"",revision:"",removed:false,imported:false,canReset:false,references:0,layers:[],links:[],children:{},others:[]};
}
function emitter(entry:Entry,n:number):Layer{
 return {name:"SpriteEmitter "+n,enabled:true,animation:entry.animation,texture:entry.path,source:entry.title,count:24,rate:32,style:3,
 params:{CoordinateSystem:1,LifetimeRange:[0.55,1],Opacity:1,StartSizeRange:[[9,16],[9,16],[9,16]],UniformSize:true,
 StartVelocityRange:[[-28,28],[-28,28],[18,65]],Acceleration:[0,0,-30],FadeOut:true,FadeOutStartTime:0.25,
 ColorMultiplierRange:[[1,1],[1,1],[1,1]]}};
}

function modelEmitter(entry:Entry,n:number):Layer{
 return {name:"MeshEmitter "+n,enabled:true,texture:entry.texture??"",source:entry.texture??"",mesh:entry.path,sections:entry.sections,meshSource:entry.title,count:1,rate:1,style:3,
 params:{CoordinateSystem:1,RenderTwoSided:true,UseMeshBlendMode:true,UseParticleColor:true,LifetimeRange:[1,1],Opacity:1,StartSizeRange:[[1,1],[1,1],[1,1]],UniformSize:true,
 ColorMultiplierRange:[[1,1],[1,1],[1,1]]}};
}
const ready=(l:Layer)=>!!(l.mesh??l.texture)||l.params.Strip==="spark"&&!l.source;
export type StudioSection="effects"|"skills";
function Catalog({section="effects",hidden=false,initialSearch="",models=false,textures=false,active,refresh,select,disabled=false}:{section?:StudioSection;hidden?:boolean;initialSearch?:string;models?:boolean;textures?:boolean;active?:string;refresh?:number;select:(row:Entry,id?:number)=>void;disabled?:boolean}){
 const skills=section==="skills";
 const Icon=skills?Zap:Sparkles;
 const [search,query]=useState(initialSearch),[filter,choose]=useState("all"),[offset,page]=useState(0);
 const [data,result]=useState<{items:Entry[];more:boolean}>(),[error,fail]=useState("");
 useEffect(()=>{
  let current=true;
  result(undefined);fail("");
  const timer=setTimeout(()=>api<{items:Entry[];more:boolean}>(models?"meshes":textures?"textures":"list",{section,search,filter,offset})
   .then(rows=>{if(current){if(offset&&!rows.items.length)page(offset-50);else result(rows)}})
   .catch(e=>{if(current)fail(String(e))}),140);
  return ()=>{current=false;clearTimeout(timer)};
 },[section,models,textures,search,filter,offset,refresh]);
 return <div className="fx-catalog" data-section={section} style={hidden?{display:"none"}:undefined}>
  <label className="fx-search"><Search/><input type="search" autoFocus placeholder={models?t("Поиск статической модели","Find static model"):textures?t("Поиск текстуры","Find texture"):skills?t("Имя или ID скилла","Skill name or ID"):t("Поиск эффекта","Find effect")} value={search} onChange={e=>{query(e.target.value);page(0)}}/></label>
  {!textures&&!models&&<div className="fx-tabs">{[["all",t("Все","All")],["playable",t("С превью","Preview")],["project",t("Правки","Edited")],["trash",t("Корзина","Trash")]].map(([id,label])=>
    <button key={id} aria-pressed={filter===id} onClick={()=>{choose(id);page(0)}}>{label}</button>)}</div>}
  <div className="fx-items" key={offset+filter+search}>
   {error||(!data?"…":!data.items.length?t("Ничего не найдено","No results"):null)}
   {data?.items.map(x=><button key={x.path} disabled={disabled} title={textures||models?x.package:x.path} aria-pressed={active===x.path} onClick={()=>select(x,x.skill?.id??(skills&&/^#?[0-9]+$/.test(search.trim())?Number(search.trim().replace("#","")):undefined))}>
    {x.skill?.icon?<img className="fx-skill-icon" loading="lazy" src={url(x.skill.icon)} alt=""/>:models?<Box/>:textures?<img loading="lazy" alt="" src={url(x.path)}/>:<Icon style={{color:x.modified?"#51dec4":undefined}}/>}
    {x.skill?<span className="fx-skill-entry">{x.modified?"● ":""}{x.modified?x.title:x.skill.name||x.title}
     <small>#{x.skill.id} · {x.modified?x.skill.name||x.path:x.path}</small></span>:
     <span>{x.title}<small>{textures||models?x.package:x.modified?x.path:x.package}</small></span>}
   </button>)}
  </div>
  <div className="fx-row"><button disabled={!offset} onClick={()=>page(offset-50)}><ChevronLeft/></button>
   <span>{data?.items.length?offset+1+" – "+(offset+data.items.length):"—"}</span>
   <button disabled={!data?.more} onClick={()=>page(offset+50)}><ChevronRight/></button></div>
 </div>
}

const renderable=(l:Layer)=>l.enabled&&ready(l)&&l.rate>0&&l.params.Opacity>0;
function weaponIndex(bones:string[],right:boolean){const joint=bladeJoint(bones,right);return joint<0?undefined:joint}
function Player({engine,doc,stage,fit,selected,select,ordinal,local}:{ordinal:number;local:boolean;selected:number;select:(i:number,ordinal:number,local:boolean)=>void;engine:Engine;doc?:Effect;stage:Stage;fit:()=>void}){
 const [playing,play]=useState(true),[loop,repeat]=useState(true),[time,show]=useState(0),[live,count]=useState(0);
 const now=useRef(0),[error,fail]=useState(false);
 const [sample,report]=useState<Float32Array>();
 const running=sample?.length===1;
 function stop(){
  engine.effect_benchmark(2);report(undefined);
 }
 function start(){
  seek(0);play(true);repeat(true);report(engine.effect_benchmark(1));
 }
 useEffect(()=>{
  if(!running)return;
  const timer=window.setInterval(()=>report(engine.effect_benchmark(0)),200);
  const hidden=()=>{if(document.hidden)stop()};
  document.addEventListener("visibilitychange",hidden);
  return ()=>{clearInterval(timer);document.removeEventListener("visibilitychange",hidden)};
 },[engine,running]);
 // A relative launch needs the actual capsule. In particular, an offset of -1
 // means the caster's feet, not the default half-height of the empty stage.
 const awaitingActor=!!doc?.links.length&&stage.mode!=="none"&&!stage.bones;
 const layers=useMemo(()=>doc&&!awaitingActor?launches(doc.layers,doc.links,doc.children,stage).filter(x=>renderable(x.layer)):[],[doc?.layers,doc?.links,doc?.children,stage,awaitingActor]);
 const active=useMemo(()=>layers.filter(x=>x.time<=600).slice(0,128),[layers]);
 const [lighting,lightToggle]=useState(true);
 const sceneLight=active.some(({layer:{params:p}})=>p.EmitterLight||p.SceneLighting&&p.bUseDynamicLights!==false);
 const lights=useMemo(()=>lightCues(doc?.links??[],stage,active),[doc?.links,stage,active]);
 const cues=useMemo(()=>cameraCues(doc?.links??[],stage,doc?.commands),[doc?.links,stage,doc?.commands]);
 const [shake,setShake]=useState(false);
 const length=Math.min(600,Math.max(0.25,...(stage.pawns??[]).map(p=>p.end),...cues.map(q=>q.start+q.duration),stage.timing?.total??0,...active.map(l=>Math.min(l.stop??600,l.time+Math.max(layerDuration(l),l.layer.params.EmitterLight?.[1]??0))),...lights.map(l=>l.time+l.duration)))+0.1;
 const timeline=useMemo(()=>launchTimeline(active,stage.pawns),[active,stage.pawns]);
 const matching=timeline.filter(x=>x.index===selected&&(x.event<0)===local);
 const [lane,pickLane]=useState(0);
 const [side,pickSide]=useState<"left"|"right">();
 const entry=matching.find(x=>x.ordinal===ordinal&&x.slot===lane&&x.chargeSide===side)??matching.find(x=>x.ordinal===ordinal)??matching[0];
 const mid=entry?.arrival===undefined?undefined:(entry.start+entry.arrival)/2;
 function jump(s:number){stop();play(false);seek(Math.min(s,length))}
 function seek(s:number){engine.effect_time(s);if(shake)engine.effect_camera(...shakeAt(cues,s));now.current=s;show(s)}
 useEffect(()=>{
  stop();
  const payload=active.map(({event,index,time,flight,stop,rotation,scale,offset,actor,slot,chain,chargeSide,bone_index,fixed,absolute,layer:{mesh,sections,animation,texture,count,style,rate,params:p}})=>({event,time,flight,stop,rotation,scale,offset,actor,slot,chain,weapon_charge:!!chargeSide,bone_index,fixed,absolute,
    ...(event===0&&p.Strip==="ribbon"&&stage.ribbonJoint!=null&&stage.ribbonJoint>=0?{actor:false,bone_index:stage.ribbonJoint}:{}),
   ...(event>0&&p.Strip==="ribbon"&&stage.bones&&["AM_RH","AM_LH"].includes(doc!.links[index].params.AttachOn)?
     {bone_index:weaponIndex(participant(stage,!!actor).bones??stage.bones,doc!.links[index].params.AttachOn==="AM_RH")??bone_index}:{}),
   aim:p.Strip==="beam"&&p.DetermineEndPointBy===3&&actor===undefined?(event===0?stage.distance:doc?.links[index]&&onTarget(doc.links[index],stage.variant,stage.swapRoles)?0:stage.distance):undefined,
   mesh:mesh??"",sections:renderSections(sections),animation,texture,style,rate,count:Math.min(count,128),
   params:{...p,...(!lighting?{SceneLighting:false,EmitterLight:undefined}:{}),ColorScale:p.UseColorScale?p.ColorScale:[],SizeScale:p.UseSizeScale?p.SizeScale:[]}
  }));
  fail(!engine.effect_scene(JSON.stringify({emitters:payload,lights:lighting?lights:[]})));
  seek(Math.min(length,now.current));
  return ()=>{engine.effect_benchmark(2)};
 },[engine,active,lights,lighting]);
 useEffect(()=>{
  if(shake)engine.effect_camera(...shakeAt(cues,now.current));
  let prev=performance.now(),last=0,raf=0;
  function tick(ms:number){
   if(playing&&!awaitingActor&&(active.length||cues.length||stage.pawns?.length||stage.timing?.total)){
    const s=now.current+Math.max(0,ms-prev)/1000;
    now.current=loop?s%length:Math.min(s,length);
    engine.effect_time(now.current);
    if(shake)engine.effect_camera(...shakeAt(cues,now.current));
    if(!loop&&s>=length)play(false);
   }
   prev=ms;
   if(ms-last>75){last=ms;show(now.current);count(engine.sprite_count())}
   raf=requestAnimationFrame(tick);
  }
  raf=requestAnimationFrame(tick);
  return ()=>{cancelAnimationFrame(raf);if(shake)engine.effect_camera(0,0)};
 },[engine,playing,loop,length,active.length,stage.timing,awaitingActor,shake,cues,stage.pawns]);
 return <div className="fx-player" data-timeline={!!(doc?.links.length||doc?.layers.length)}>
  {doc&&!!(doc.links.length||doc.layers.length)&&<div className="fx-row fx-seek">
   <select aria-label={t("Перейти к запуску","Go to launch")} disabled={!timeline.length} value={entry?.event??""} onChange={e=>{
    const item=timeline.find(x=>x.event===+e.target.value);
    if(item){pickSide(item.chargeSide);pickLane(item.slot);select(item.index,item.ordinal,item.event<0);jump(item.start)}
   }}>
    {!entry&&<option value="" disabled>{t("Выберите активный запуск","Choose an active launch")}</option>}
    {timeline.map(x=><option value={x.event} key={x.event}>{x.start.toFixed(3)} {t("с","s")} · {x.ordinal>0||stage.timing?.mode==="all"&&x.event>0&&["ShotAction","ExplosionAction"].includes(doc.links[x.index].params.Action??"")?"#"+(x.ordinal+1)+" · ":""}{x.slot>0?t("Цель ","Target ")+(x.slot+1)+" · ":""}{x.chargeSide==="left"?t("Левая · ","Left · "):x.chargeSide==="right"?t("Правая · ","Right · "):""}{x.index+1}. {x.event<0?doc.layers[x.index].name:x.pawn??(x.chargeSide?chargePlan(doc.links[x.index],stage).find(c=>c.side===x.chargeSide)?.path:childPath(doc.links[x.index],stage))?.split(".").at(-1)}</option>)}
   </select>
   <button className="fx-start" disabled={!entry} onClick={()=>entry&&jump(entry.start)}>{t("Старт","Start")}</button>
   {entry&&(entry.event<0||entry.pawn)&&<button className="fx-middle" disabled={entry.start+entry.end>1200} onClick={()=>jump((entry.start+entry.end)/2)}>{t("Середина","Middle")}</button>}
   {entry?.arrival!==undefined&&mid!==undefined&&<>
    <button className="fx-midflight" title={mid.toFixed(3)+t(" с"," s")} onClick={()=>jump(mid)}>{entry.reverse?t("Возврат","Return"):t("Полёт","Flight")}</button>
    <button className="fx-impact" disabled={entry.arrival>600} title={entry.arrival.toFixed(3)+t(" с"," s")} onClick={()=>jump(entry.arrival!)}>{entry.reverse?t("К источнику","At caster"):t("Попадание","Impact")}</button>
   </>}
   <button className="fx-end" disabled={!entry||entry.end>600} title={entry?.end.toFixed(3)} onClick={()=>entry&&jump(entry.end)}>{entry?.cycle?t("Конец цикла","Cycle end"):t("Конец","End")}</button>
  </div>}
  <div className="fx-row">
   <button onClick={()=>{stop();seek(0);play(true)}} title={t("С начала","Restart")}><RotateCcw/></button>
   <button className="fx-primary" onClick={()=>{stop();if(now.current>=length)seek(0);play(!playing)}} title={playing?t("Пауза","Pause"):t("Воспроизвести","Play")}>{playing?<Pause/>:<Play/>}</button>
   <button aria-pressed={loop} title={t("Повтор","Loop")} onClick={()=>{stop();repeat(!loop)}}><Repeat/></button>
   <output>{time.toFixed(2)} / {length.toFixed(2)} {t("с","s")}</output>
   <span style={{flex:1}}/>
  {!!cues.length&&<label className="fx-shake-control" title={cues.map(c=>c.name+" · "+c.start.toFixed(2)+" → "+(c.start+c.duration).toFixed(2)).join("\n")}>
   <input className="fx-shake" type="checkbox" checked={shake} onChange={e=>setShake(e.target.checked)}/>{t("Тряска камеры","Camera shake")} · {cues.length}
  </label>}
   {(!!lights.length||sceneLight)&&<button className="fx-light-toggle" aria-pressed={lighting} title={t("Сравнить со светом сцены и без него","Compare with and without scene lighting")} onClick={()=>lightToggle(!lighting)}>{t("Свет","Light")}</button>}
   <button disabled={!active.length||error} onClick={running?stop:start} title={t("10 с с начала в цикле. P95 — время, в которое укладываются 95% кадров.","Loop from start for 10 s. P95 covers 95% of frames.")}>{running?t("Стоп ","Stop ")+sample[0].toFixed(1):t("Тест FPS","Test FPS")}</button>
   <span className={live>=512?"fx-warning":undefined} title={t("Когда частиц больше 512, редактор сохраняет малые слои и делит остальные места между крупными.","Above 512 particles the preview keeps small layers and shares the remaining slots among larger ones.")}>{t("Частиц","Particles")} {live} / 512</span>
   <button title={t("Сбросить камеру","Reset camera")} onClick={fit}><Focus/></button>
  </div>
  <input type="range" aria-label={t("Время","Time")} min={0} max={length} step={0.001} value={time} onChange={e=>{stop();play(false);seek(+e.target.value)}}/>
  <small>{sample?.length===5?
   sample[1].toFixed(1)+" FPS · P95 "+sample[2].toFixed(1)+t(" мс · худший "," ms · worst ")+sample[3].toFixed(1)+t(" мс · пик частиц "," ms · peak particles ")+sample[4]:
   error?t("Ошибка параметров эмиттера","Invalid emitter"):(stage.timing?.total??0)>600||layers.some(x=>x.time>600)?t("Превью ограничено 600 с","Preview limited to 600 s"):layers.length>128?t("Показаны первые 128 активных слоёв","Showing the first 128 active layers"):awaitingActor?t("Ожидание привязки персонажа","Waiting for actor binding"):stage.pawns?.length?t("Дополнительных персонажей в кадре","Additional characters in frame")+" · "+stage.pawns.filter(p=>time>=p.start&&time<p.end).length:!active.length?t("Нет активных эмиттеров с ресурсами","No active emitters with assets"):
   t("ЛКМ · вращение    Колесо · масштаб    Сетка · 10 см","Drag · orbit    Wheel · zoom    Grid · 10 cm")}</small>
 </div>
}
function Field({label,value,set,min,max,integer}:{label:string;value:number;set:(v:number)=>void;min?:number;max?:number;integer?:boolean}){
 const [buffer,type]=useState<string>();
 return <input type="number" title={label} aria-label={label} min={min} max={max} step={integer?1:"any"} value={buffer??Number(value.toPrecision(7))} onBlur={()=>type(undefined)}
 onChange={e=>{type(e.target.value);const x=e.target.valueAsNumber;if(Number.isFinite(x))set(Math.min(max??1e9,Math.max(min??-1e9,integer?Math.round(x):x)))}}/>;
}
function Inspector({l,layers,edit,pick}:{l:Layer;layers:Layer[];edit:(values:Partial<Layer>)=>void;pick:(mesh?:boolean)=>void}){
 const p=l.params,isMesh=l.mesh!=null;
 const candidates=layers.filter(x=>x!==l&&x.params.Strip==="beam"&&x.params.EmitterRef!=null&&!x.params.UseBranching&&renderable(x));
 const branch=candidates.find(x=>x.params.EmitterRef===p.BranchEmitterRef);
 const parent=layers.find(x=>x!==l&&x.params.UseBranching&&p.EmitterRef!=null&&x.params.BranchEmitterRef===p.EmitterRef&&renderable(x));
 const sections=l.sections??[];
 const bySection=isMesh&&sections.length>0&&p.UseSectionMaterials!==false;
 const param=(values:Partial<Params>)=>edit({params:{...p,...values}});
 function numbers(label:string,values:number[],change:(v:number[])=>void,min?:number,max?:number){
  return <div className="fx-field"><span>{label}</span>{values.map((v,i)=><Field key={i} label={label+" "+(values.length===2?["min","max"][i]:"XYZ"[i]??"")} value={v} min={min} max={max} set={x=>change(values.map((n,j)=>i===j?x:n))}/>)}</div>;
 }
 function ranges(key:"DynamicHFNoiseRange"|"HighFrequencyNoiseRange"|"LowFrequencyNoiseRange"|"VelocityLossRange"|"RevolutionsPerSecondRange"|"StartSpinRange"|"SpinsPerSecondRange"|"StartSizeRange"|"ColorMultiplierRange"|"StartVelocityRange"|"StartLocationRange",label:string,axes="XYZ"){
  const a=p[key]??[[0,0],[0,0],[0,0]];
  const drag=key==="VelocityLossRange";
  return <details className={drag?"fx-drag":undefined} open={key==="StartSizeRange"}><summary>{label} · min / max</summary>{Array.from(axes,(axis,i)=>
   <div key={axis}>{numbers(axis,a[i],v=>param({[key]:a.map((r,j)=>i===j?(drag?v.map(Math.fround):v):r)}),drag?0:undefined)}</div>)}
   {drag&&<small>{t("0 сохраняет скорость без торможения. При 1 без ускорения за секунду остаётся 37% скорости. Z направлена вверх.","0 disables drag. At 1, without acceleration, 37% of the speed remains after one second. Z points up.")}</small>}
  </details>
 }
 function flag(key:"BlendBetweenSubdivisions"|"UseRandomSubdivision"|"UseParticleColor"|"AlphaTest"|"LinkupLifetime"|"UseCrossedSheets"|"NoiseDeterminesEndPoint"|"bApllyLFNoiseSmootly"|"bApllyBezierCurve"|"bLengthBasedTextureU"|"RenderTwoSided"|"UseMeshBlendMode"|"RespawnDeadParticles"|"UseRevolution"|"FadeIn"|"FadeOut"|"SpinParticles"|"UniformSize"|"UseColorScale"|"UseSizeScale",label:string){
  return <label><input type="checkbox" checked={!!p[key]} onChange={e=>param({[key]:e.target.checked})}/>{label}</label>
 }
 return <>
  <input aria-label={t("Эмиттер","Emitter")} value={l.name} onChange={e=>edit({name:e.target.value})}/>
  {isMesh&&<button className="fx-texture" title={l.meshSource} onClick={()=>pick(true)}><Box/>
   <span>{l.mesh?l.meshSource:t("Модель не найдена","Missing model")}<small>{t("Выбрать модель","Choose mesh")}</small></span>
  </button>}
  {bySection?<details open className="fx-sections">
    <summary>{t("Материалы секций","Section materials")} · {sections.length}</summary>
    {sections.map((s,i)=><SectionInfo key={i} s={s} i={i} meshBlend={p.UseMeshBlendMode} style={l.style}/>)}
    {flag("UseMeshBlendMode",t("Смешивание из материала, если задано","Use material blending when available"))}
   </details>:<button className="fx-texture" title={l.source} onClick={()=>pick()}>{l.texture&&<img src={url(l.texture)} alt=""/>}
    <span>{l.texture?l.source:isMesh||p.Strip==="spark"&&!l.source?t("Только цвет частиц","Particle tint only"):t("Нет текстуры","Missing texture")}<small>{t("Выбрать текстуру","Choose texture")}</small></span>
  </button>}
  {isMesh&&<div className="fx-sides">
    <label><input type="checkbox" checked={!!p.SceneLighting&&p.bUseDynamicLights!==false} onChange={e=>param({SceneLighting:e.target.checked,bUseDynamicLights:true})}/>{t("Освещать сетку светом сцены","Light mesh from scene")}</label>
    {bySection&&p.UseMeshBlendMode&&<>
     {flag("UseParticleColor",t("Умножать материал на цвет частицы","Tint material with particle color"))}
     {!p.UseParticleColor&&<small>{t("Сохранён цвет материала. Непрозрачность и затухание частицы действуют.","Material color is preserved. Particle opacity and fade still apply.")}</small>}
    </>}
   {flag("RenderTwoSided",t("Рисовать обе стороны сетки","Render both mesh sides"))}
   <small>{t("Включите для тонких поверхностей, видимых сзади. На замкнутых прозрачных моделях обратная сторона может усиливать свечение.","Enable for thin surfaces visible from behind. Back faces can intensify the glow of closed transparent models.")}</small>
  </div>}
  {!bySection&&sequenceInfo(l.animation)}
  {!p.Strip&&<details className="fx-atlas"><summary>{t("Атлас","Atlas")} · {p.TextureUSubdivisions??1} × {p.TextureVSubdivisions??1}</summary>
   {numbers(t("Столбцы / строки","Columns / rows"),[p.TextureUSubdivisions??1,p.TextureVSubdivisions??1],([x,y])=>param({TextureUSubdivisions:Math.round(x),TextureVSubdivisions:Math.round(y)}),1,128)}
   {numbers(t("От / до (искл.)","Start / end (excl.)"),[p.SubdivisionStart??0,p.SubdivisionEnd??0],([a,b])=>param({SubdivisionStart:Math.round(a),SubdivisionEnd:Math.round(b)}),0,16384)}
   <small>{t("Номера идут с 0 сверху вниз по столбцам. Правая граница не входит в диапазон. Например, 0 и 1 дают первый кадр. Два нуля выбирают весь атлас.","Count from 0 down each column. The end is exclusive. Use 0 and 1 for the first cell, or two zeros for the entire atlas.")}</small>
   {flag("UseRandomSubdivision",t("Случайный кадр","Random frame"))}
   {p.UseRandomSubdivision&&<>
    <div className="fx-field"><span>{t("Шаг кадров","Frame stride")}</span><Field label="RandomSubdivisionStep" min={1} max={16384} integer value={p.RandomSubdivisionStep??1} set={RandomSubdivisionStep=>param({RandomSubdivisionStep})}/></div>
    <small>{t("Шаг 1 разрешает все кадры. Шаг 2 выбирает через один сверху вниз с переходом в соседний столбец.","Stride 1 includes every cell. Stride 2 takes every other cell starting at the first.")}</small>
   </>}
   {!p.UseRandomSubdivision&&flag("BlendBetweenSubdivisions",t("Смешивать соседние кадры","Blend adjacent frames"))}
  </details>}
  {!isMesh&&!p.Strip&&[1,3,5,6].includes(l.style)&&<details className="fx-soft"><summary>{t("Мягкие пересечения","Soft particles")}</summary>
   {numbers(t("Глубина, см","Depth, cm"),[p.SoftDistanceCm??([4,5,6].includes(p.UseDirectionAs??0)?0:2)],([SoftDistanceCm])=>param({SoftDistanceCm}),0,100)}
   <small>{t("Затухание у непрозрачной геометрии. Ноль отключает его для плоских эффектов на полу.","Fade near opaque geometry. Use zero for ground decals.")}</small>
  </details>}
  {p.Strip&&<details open><summary>{p.Strip==="ribbon"?t("Лента","Ribbon"):p.Strip==="spark"?t("Искра","Spark"):p.Strip==="beam"?t("Луч","Beam"):t("След","Trail")}</summary>
   {p.Strip==="ribbon"?<>
    <small>{t("При ширине 20 лента охватывает длину оружия от крепления до края. Опора 0,5 оставляет её по центру.","Width 20 spans the mounted weapon. Origin 0.5 keeps the ribbon centered.")}</small>
    {numbers(t("Ширина UE","UE width"),[p.RibbonWidth??20],([RibbonWidth])=>param({RibbonWidth}),0.001,10000)}
    {numbers(t("Шаг, мс","Step, ms"),[+(1000*(p.SampleRate??0.05)).toFixed(4)],([x])=>param({SampleRate:x/1000}),0.1,10000)}
    {numbers(t("Точек","Points"),[p.NumPoints??20],([x])=>param({NumPoints:Math.round(x)}),2,128)}
    {numbers(t("Порог, см","Threshold, cm"),[p.MinSampleDist??1],([MinSampleDist])=>param({MinSampleDist}),0)}
    {numbers(t("Опора","Origin"),[p.PointOriginOffset??0.5],([PointOriginOffset])=>param({PointOriginOffset}),0,1)}
    {numbers(t("Масштаб UV","UV scale"),[p.RibbonTextureUScale??1,p.RibbonTextureVScale??1],([u,v])=>param({RibbonTextureUScale:u,RibbonTextureVScale:v}),-100,100)}
    {flag("bLengthBasedTextureU",t("Развёртка U по длине","U by arc length"))}
   </>:p.Strip==="spark"?<>
    <small>{t("Искра видна в движении. При нулевом интервале превью использует шаг 1/60 с.","Sparks appear along a moving path. A zero interval uses a 1/60 s preview step.")}</small>
    {numbers(t("Сегменты","Segments"),p.LineSegmentsRange??[5,5],v=>param({LineSegmentsRange:v.map(Math.round)}),1,64)}
    {numbers(t("До показа, с","Visibility delay, s"),p.TimeBeforeVisibleRange??[0,0],v=>param({TimeBeforeVisibleRange:v}),0,600)}
    {numbers(t("Шаг, с","Interval, s"),p.TimeBetweenSegmentsRange??[0,0],v=>param({TimeBetweenSegmentsRange:v}),0,10)}
   </>:p.Strip==="beam"?<>
    <small>DetermineEndPointBy · {["Velocity","Distance","Offset","Actor","TraceOffset","OffsetAsAbsolute","Accumulative"][p.DetermineEndPointBy??0]}</small>
    {numbers(t("Точки LF / HF","LF / HF points"),[p.LowFrequencyPoints??3,p.HighFrequencyPoints??10],([lf,hf])=>param({LowFrequencyPoints:Math.round(lf),HighFrequencyPoints:Math.round(hf)}),2,32)}
    {numbers(t("Масштаб UV","UV scale"),[p.BeamTextureUScale??1,p.BeamTextureVScale??1],([u,v])=>param({BeamTextureUScale:u,BeamTextureVScale:v}),-100,100)}
    {numbers(t("Плоскости","Sheets"),[p.RotatingSheets??1],([n])=>param({RotatingSheets:Math.round(n)}),1,8)}
    {p.DetermineEndPointBy===4&&<label><input type="checkbox" checked={!p.IgnoreFloor} onChange={e=>param({IgnoreFloor:!e.target.checked})}/>{t("Останавливать на сетке сцены","Stop at preview floor")}</label>}
    {parent?<small>{t("Ветвь луча","Branch of")} · {parent.name}</small>:<>
     <label><input type="checkbox" checked={!!p.UseBranching} onChange={e=>param({UseBranching:e.target.checked})}/>{t("Ветвление","Branching")}</label>
     {p.UseBranching&&<>
      <label>{t("Дочерний луч","Child beam")} <select aria-label={t("Дочерний луч","Child beam")} value={branch?.params.EmitterRef??""} onChange={e=>param({BranchEmitterRef:e.target.value===""?undefined:Number(e.target.value)})}>
       <option value="">{t("Выберите луч","Select a beam")}</option>
       {candidates.map(x=><option key={x.params.EmitterRef} value={x.params.EmitterRef}>{x.name}</option>)}
      </select></label>
      {!branch?<small className="fx-warning">{p.BranchEmitterRef==null&&p.BranchEmitter!=null&&p.BranchEmitter>=0?t("В пакете нет доступного луча с индексом ","No available beam at package index ")+p.BranchEmitter+". ":""}{t("Выберите другой включённый луч без ветвления или скопируйте текущий.","Choose another enabled beam without branches or duplicate this one.")}</small>:
       <small>{t("Дочерний луч появляется только в точках ветвления. Его лимит частиц ограничивает число ветвей.","The child only spawns at branch points. Its particle limit caps the branches.")}</small>}
      {numbers(t("Вероятность","Probability"),p.BranchProbability??[1,1],v=>param({BranchProbability:v}),0)}
      {numbers(t("Номера точек HF","HF point indices"),p.BranchHFPointsRange??[1,127],v=>param({BranchHFPointsRange:v.map(Math.round)}),0,127)}
      {numbers(t("Ветвей на точку","Branches per point"),p.BranchSpawnAmountRange??[1,1],v=>param({BranchSpawnAmountRange:v.map(Math.round)}),0,128)}
      {flag("LinkupLifetime",t("Синхронизировать время жизни","Link lifetime"))}
      <small>{t("Диапазоны задают минимум и максимум. Вероятность 1 и выше означает 100%. Крайние точки пропускаются.","Ranges set min and max. Probability 1 or higher means 100%. Endpoints are skipped.")}</small>
     </>}
    </>}
    {flag("NoiseDeterminesEndPoint",t("Смещать конец луча","Displace endpoint"))}
    {flag("bApllyLFNoiseSmootly",t("Сглаживать изгибы","Smooth bends"))}
    {!!p.ControlPoints?.length&&<>
     {flag("bApllyBezierCurve",t("Кривая Безье","Bézier curve"))}
     {numbers(t("Плотность кривой","Curve density"),[p.RenderingDensity??2],([v])=>param({RenderingDensity:Math.round(v)}),1,8)}
    </>}
    {ranges("LowFrequencyNoiseRange",t("Изгибы, см","Low frequency, cm"))}
    {ranges("HighFrequencyNoiseRange",t("Мелкий шум, см","High frequency, cm"))}
    {ranges("DynamicHFNoiseRange",t("Динамический шум, см","Dynamic noise, cm"))}
    {numbers(t("Точек шума","Noise points"),p.DynamicHFNoisePointsRange??[0,0],v=>param({DynamicHFNoisePointsRange:v.map(Math.round)}),0,128)}
    {numbers(t("Интервал, с","Interval, s"),p.DynamicTimeBetweenNoiseRange??[0,0],v=>param({DynamicTimeBetweenNoiseRange:v}),0,60)}
    <small>{t("Для динамического шума нули означают все доступные точки и шаг 1/30 с.","For dynamic noise, zero ranges use all available points and a 1/30 s step.")}</small>
   </>:<>
    <label>{t("Затухание","Shading")} <select value={p.TrailShadeType??0} onChange={e=>param({TrailShadeType:Number(e.target.value)})}>
     {[t("Нет","None"),t("Случайное","Random static"),t("Мерцание","Random dynamic"),t("Линейное","Linear"),t("По возрасту точки","Point lifetime")].map((s,i)=><option key={i} value={i}>{s}</option>)}
    </select></label>
    {flag("UseCrossedSheets",t("Перекрёстные полосы","Crossed sheets"))}
    <label><input type="checkbox" checked={p.TrailLocation===1} onChange={e=>param({TrailLocation:e.target.checked?1:0})}/>{t("След за эмиттером","Follow emitter")}</label>
    {numbers(t("Мин. скорость, см/с","Min speed, cm/s"),[p.VelocityMinThreshold??0],([v])=>param({VelocityMinThreshold:v}),0)}
    {numbers(t("Жизнь следа, с","Trail life, s"),[p.PointLifeTime??0],([x])=>param({PointLifeTime:x}),0,600)}
    {numbers(t("Шаг, см","Spacing, cm"),[p.DistanceThreshold??2],([x])=>param({DistanceThreshold:x}),0)}
    {numbers(t("Точек","Points"),[p.MaxPointsPerTrail??30],([x])=>param({MaxPointsPerTrail:Math.round(x)}),2,65)}
   </>}
  </details>}
  {isMesh&&<div className="fx-row">
   {bySection?<button onClick={()=>pick()}>{t("Общая текстура","Override texture")}</button>:sections.length>0&&<button onClick={()=>param({UseSectionMaterials:true})}>{t("Вернуть материалы секций","Restore sections")}</button>}
   {(bySection||l.texture)&&<button onClick={()=>edit({animation:undefined,texture:"",source:"",params:{...p,UseSectionMaterials:false}})}>{t("Снять текстуру","Clear texture")}</button>}
  </div>}
  <div className="fx-field"><span>{t("Частиц","Particles")}</span><Field label="MaxParticles" value={l.count} min={1} max={100000} integer set={count=>edit({count})}/></div>
  {l.count>128&&<small>{t("В превью до 128 на эмиттер","Preview limited to 128 per emitter")}</small>}
  {numbers(t("Старт, частиц/с","Initial particles/s"),[l.rate],([rate])=>edit({rate}),0)}
  {p.RespawnDeadParticles&&<>
   {numbers(t("Повтор, частиц/с","Sustained particles/s"),[p.ParticlesPerSecond??0],([ParticlesPerSecond])=>param({ParticlesPerSecond}),0,1e9)}
   <small>{t("При нуле частица возобновляется сразу после окончания жизни. Положительное значение ограничивает частоту повторов.","Zero respawns immediately at expiry. Positive values cap the sustained rate.")}</small>
  </>}
  {numbers(t("Задержка, с","Delay, s"),[p.InitialDelay??0],([InitialDelay])=>param({InitialDelay}),0)}
  {numbers(t("Жизнь, с","Lifetime, s"),p.LifetimeRange,LifetimeRange=>param({LifetimeRange}),0.001)}
  <details className="fx-orbit">
   <summary>{t("Вращение эмиттера","Emitter rotation")} · {(p.EmitterRotationRate??[0,0,0]).map(v=>+v.toFixed(3)).join(" / ")} °/{t("с","s")}</summary>
   {numbers(t("Тангаж / рыскание / крен","Pitch / yaw / roll"),p.EmitterRotationRate??[0,0,0],EmitterRotationRate=>param({EmitterRotationRate}),-1000000,1000000)}
   <small>{t("Градусы в секунду вокруг точки запуска. Второе число задаёт поворот вокруг вертикали. Relative следует за эмиттером, Spray сохраняет направление при рождении. Правка действует на этот слой.","Degrees per second around the launch origin. Yaw turns around the vertical axis. Relative follows the emitter, Spray keeps its birth orientation. Changes affect this layer.")}</small>
  </details>
  <label className="fx-row">{t("Координаты","Coordinates")}
   <select className="fx-coordinates" value={p.CoordinateSystem??1} onChange={e=>param({CoordinateSystem:+e.target.value})}>
    {coordinateModes.map((name,i)=><option value={i} key={name}>{name}</option>)}
   </select>
  </label>
  <small className="fx-coordinate-hint">{coordinateHint(p.CoordinateSystem??1)}</small>
  {!isMesh&&!p.Strip&&<details className="fx-direction"><summary>{t("Ориентация","Orientation")} · {["None","Up","Right","Forward","Normal","UpAndNormal","RightAndNormal","Scale"][p.UseDirectionAs??0]}</summary>
   <label>{t("Направление","Direction")}<select value={p.UseDirectionAs??0} onChange={e=>param({UseDirectionAs:+e.target.value})}>
    {["None","Up","Right","Forward","Normal","UpAndNormal","RightAndNormal"].map((name,i)=><option key={i} value={i}>{name}</option>)}
    {(p.UseDirectionAs??0)>6&&<option value={p.UseDirectionAs}>#{p.UseDirectionAs} ≈ None</option>}
   </select></label>
   <small>{t("Up и Right поворачивают спрайт по движению в плоскости камеры. Forward направляет лицевую сторону по скорости. Normal задаёт плоскость. Комбинированные режимы ориентируют спрайт по движению в этой плоскости.","Up and Right align to screen velocity. Forward faces along velocity. Normal sets the plane. Combined modes follow motion within that plane.")}</small>
   {[4,5,6].includes(p.UseDirectionAs??0)&&numbers(t("Нормаль XYZ","Normal XYZ"),p.ProjectionNormal??[0,0,1],ProjectionNormal=>param({ProjectionNormal}))}
  </details>}
  {flag("RespawnDeadParticles",t("Возобновлять частицы","Respawn particles"))}
  {numbers(t("Непрозрачность","Opacity"),[p.Opacity],([Opacity])=>param({Opacity}),0,p.Strip==="ribbon"?2:1)}
  <label>{t("Смешивание","Blend")}<select value={l.style} onChange={e=>edit({style:+e.target.value})}>
   {drawStyles.map((name,i)=><option key={i} value={i}>{name}</option>)}{!drawStyles[l.style]&&<option value={l.style}>#{l.style} ≈ Brighten</option>}
  </select></label>
  {p.EmitterLight&&<small>{t("Свет эффекта","Emitter light")} · LT_FadeOut · {p.EmitterLight[0]} {t("см","cm")} · {Number(p.EmitterLight[1].toFixed(3))} {t("с","s")}</small>}
  <details><summary>{t("Яркость и отсечение","Brightness and cutoff")}</summary>
   {numbers(t("Яркость RGB","RGB brightness"),[p.ScaleGlow??1],([ScaleGlow])=>param({ScaleGlow}),0,16)}
   {flag("AlphaTest",t("Отсекать прозрачные пиксели","Discard transparent pixels"))}
   {p.AlphaTest&&numbers(t("Порог альфа","Alpha threshold"),[p.AlphaRef??0],([x])=>param({AlphaRef:Math.round(x)}),0,255)}
   <small>{t("Порог от 0 до 255. Пиксели с меньшей или равной непрозрачностью отбрасываются.","Threshold from 0 to 255. Fragments at or below it are discarded.")}</small>
  </details>
  {flag("UniformSize",t("Единый размер по X","Uniform X size"))}
  {ranges("StartSizeRange",isMesh?t("Масштаб","Scale"):t("Размер, см","Size, cm"),p.UniformSize?"X":isMesh?"XYZ":"XY")}
  {ranges("ColorMultiplierRange",t("Множитель цвета","Color multiplier"),"RGB")}
  {ranges("StartLocationRange",t("Разброс, см","Spread, cm"))}
  {p.StartLocationShape===2&&<details className="fx-polar">
   <summary>{t("Полярные координаты","Polar coordinates")} · min / max</summary>
   {[t("Азимут, °","Azimuth, °"),t("От оси Z, °","From +Z, °"),t("Радиус, см","Radius, cm")].map((label,i)=>{
    const polar=p.StartLocationPolarRange??[[0,0],[0,0],[0,0]];
    return <div key={i}>{numbers(label,polar[i],v=>param({StartLocationPolarRange:polar.map((r,j)=>i===j?v.map(Math.fround):r)}))}</div>
   })}
   <small>{t("Азимут идёт от X к Y. Угол от Z равен 0° вверх, 90° по горизонтали и 180° вниз.","Azimuth runs from X to Y. Inclination from Z is 0° up, 90° horizontal and 180° down.")}</small>
  </details>}
  {ranges("StartVelocityRange",t("Скорость, см/с","Speed, cm/s"))}
  {ranges("VelocityLossRange",t("Торможение, 1/с","Drag, 1/s"))}
  <details><summary>{t("Движение · UE2, Z вверх","Motion · UE2, Z up")}</summary>
   {numbers(t("Сдвиг, см","Offset, cm"),p.StartLocationOffset??[0,0,0],StartLocationOffset=>param({StartLocationOffset}))}
   {numbers(t("Ускор., см/с²","Accel., cm/s²"),p.Acceleration??[0,0,0],Acceleration=>param({Acceleration}))}
   {flag("UseRevolution",t("Вращение вокруг центра","Orbit around origin"))}
   {p.UseRevolution&&ranges("RevolutionsPerSecondRange",t("По орбите, об/с","Orbit turns/s"))}
   {flag("SpinParticles",t("Вращение","Spin"))}
   {ranges("StartSpinRange",t("Старт, обороты","Initial turns"),isMesh?"XYZ":"X")}
   {ranges("SpinsPerSecondRange",t("Оборотов/с","Turns/s"),isMesh?"XYZ":"X")}
  </details>
  <details><summary>{t("Появление и затухание","Fade")}</summary>
   {flag("FadeIn",t("Появление","Fade in"))}
   {numbers(t("До, с","End, s"),[p.FadeInEndTime??0],([FadeInEndTime])=>param({FadeInEndTime}),0)}
   {flag("FadeOut",t("Затухание","Fade out"))}
   {numbers(t("С, с","Start, s"),[p.FadeOutStartTime??0],([FadeOutStartTime])=>param({FadeOutStartTime}),0)}
   {(["FadeInFactor","FadeOutFactor"] as const).map(key=>{
    if(!(key==="FadeInFactor"?p.FadeIn:p.FadeOut))return null;
    const factors=p[key]??[1,1,1,1];
    return <details key={key}><summary>{key==="FadeInFactor"?t("Каналы появления","Fade-in channels"):t("Каналы затухания","Fade-out channels")}</summary>
     {numbers("RGB",factors.slice(0,3),v=>param({[key]:[...v,factors[3]]}),0,8)}
     {numbers(t("Альфа","Alpha"),[factors[3]],([a])=>param({[key]:[...factors.slice(0,3),a]}),0,8)}
     <small>{t("Ноль сохраняет канал. Значения выше 1 ускоряют затухание. При четырёх единицах меняется только альфа.","Zero preserves a channel. Values above 1 speed up fading. Four ones use alpha only.")}</small>
    </details>
   })}
   {!!p.ColorScale?.length&&flag("UseColorScale",t("Кривая цвета","Color curve"))}
   {!!p.SizeScale?.length&&flag("UseSizeScale",t("Кривая размера","Size curve"))}
  </details>
 </>
}

function LaunchVisuals({link,patch}:{link:SkillLink;patch:(v:Partial<SkillLink>)=>void}){
 const angles=degrees(link),light=lightFor(link);
 const update=(v:Partial<PawnLight>)=>patch({lightOverride:{...(light??{enabled:false,effect:12,rgba:[1,1,1,1],radius:30,duration:0}),...v}});
 const raw=link.rawScale;
 const enabled=!!light?.enabled;
 return <>
  {raw!=null&&raw<0&&<small>{t("Исходный ScaleSize","Original ScaleSize")} {Number(raw.toPrecision(5))} · {t("используется модуль","absolute value")}</small>}
  {raw!=null&&Math.abs(raw)>20&&<div className="fx-row"><small className="fx-warning">{t("Особый ScaleSize","Special ScaleSize")} {raw}</small><button onClick={()=>patch({scale:Math.abs(raw)})}>{t("Применить исходный","Use original")}</button></div>}
  <div className="fx-field fx-row fx-angle"><span>{t("Поворот, °","Rotation, °")}</span>
   {angles.map((v,i)=><Field key={i} label={[t("Тангаж","Pitch"),t("Рыскание","Yaw"),t("Крен","Roll")][i]} min={-360} max={360} value={v} set={x=>patch({rotation:angles.map((n,j)=>j===i?x:n)})}/>)}
  </div>
  <small>{t("Тангаж / рыскание / крен · вокруг точки запуска","Pitch / yaw / roll · around launch pivot")}</small>
  <div className="fx-row">
   <label className="fx-row"><input className="fx-lit" type="checkbox" checked={enabled} onChange={e=>update({enabled:e.target.checked})}/>{t("Подсветка персонажа","Character light")}</label>
   {(link.rotation||link.lightOverride)&&<button className="fx-reset-visuals" onClick={()=>patch({rotation:null,lightOverride:null})}>{t("Сбросить свет и поворот","Reset light & rotation")}</button>}
  </div>
  {link.params.bPawnLight&&!light&&<small className="fx-warning">{t("Включён флаг без параметров света. Задайте их вручную.","Light flag without settings. Set parameters manually.")}</small>}
  {enabled&&light&&<>
   <div className="fx-row"><select className="fx-light-shape" aria-label={t("Форма света","Light shape")} value={light.effect} onChange={e=>update({effect:+e.target.value})}>
    <option value="12">{t("Прожектор","Spotlight")}</option><option value="17">{t("Цилиндр","Cylinder")}</option>
   </select><span style={{background:"rgb("+light.rgba.slice(0,3).map(x=>Math.round(Math.min(1,x)*255)).join(",")+")",width:20,height:18,borderRadius:3}}/></div>
   <div className="fx-field fx-row"><span>{t("Цвет RGB","RGB color")}</span>{light.rgba.slice(0,3).map((v,i)=><Field key={i} label={"Light "+"RGB"[i]} min={0} max={8} value={v} set={x=>update({rgba:light.rgba.map((n,j)=>j===i?x:n)})}/>)}</div>
   <label className="fx-field fx-row"><span>{t("Яркость","Brightness")}</span><Field label="Light W" min={0} max={8} value={light.rgba[3]} set={x=>update({rgba:[...light.rgba.slice(0,3),x]})}/></label>
   <label className="fx-field fx-row"><span>{t("Радиус, см","Radius, cm")}</span><Field label="LightRadius" min={0.01} max={10000} value={light.radius} set={radius=>update({radius})}/></label>
   <label className="fx-field fx-row"><span>{t("Длительность, с","Duration, s")}</span><Field label="LightLifeTime" min={0} max={600} value={light.duration} set={duration=>update({duration})}/></label>
   <small>{t("При 0 свет действует до завершения дочернего эффекта.","Zero follows the child effect duration.")}</small>
  </>}
 </>
}
function SkillCard({variant,selected,pick}:{variant:SkillVariant;selected?:number;pick:(row:number)=>void}){
 const levels=variant.levels??[];
 const row=(levels.find(([id])=>id===selected)??levels[0])?.[0];
 // Keep the selected variant's level texts while its actors and textures load.
 const [cache,setCache]=useState<Record<number,{info?:SkillInfo;error?:string}>>({});
 const data=row===undefined?undefined:cache[row];
 useEffect(()=>{
  if(row===undefined||data)return;
  let current=true;
  api<SkillInfo>("skillInfo",{row}).then(info=>{if(current)setCache(prev=>({...prev,[row]:{info}}))})
   .catch(e=>{if(current)setCache(prev=>({...prev,[row]:{error:String(e)}}))});
  return ()=>{current=false};
 },[row,data]);
 if(row===undefined)return null;
 const info=data?.info;
 return <section className="fx-skill-card">
  <div className="fx-row">
   {info?.icon?<img className="fx-skill-icon" src={url(info.icon)} title={info.source} alt=""/>:<Zap/>}
   <div><strong>{info?.name||(data?t("Нет названия","Unnamed skill"):"…")}</strong>
    <small>#{variant.id}{info?.caption?" · "+info.caption:""}</small>
   </div>
   <select className="fx-level" aria-label={t("Уровень скилла","Skill level")} value={row} disabled={levels.length<2} onChange={e=>pick(+e.target.value)}>
    {levels.map(([id,level,sub])=><option value={id} key={id}>{t("Ур. ","Lv. ")}{level}{sub?" · "+sub:""}</option>)}
   </select>
  </div>
  {data?.error&&<small className="fx-warning">{data.error}</small>}
  {info&&<>
   {info.description?<p>{info.description}</p>:<small>{t("Нет описания для этого уровня","No description for this level")}</small>}
   {info.extra&&<p>{info.extra}</p>}
   {!info.icon&&<small>{t("Нет иконки в проекте","Icon unavailable")} · {info.source}</small>}
  </>}
 </section>
}
function SkillPanel({index,select,scales,doc,stage,setStage,change,open,actor,chooseVariant,chooseShot,ordinal}:{ordinal:number;chooseShot:(mode:ShotMode)=>void;index:number;select:(n:number)=>void;scales:ReturnType<typeof useProfileScales>;chooseVariant:(v:number)=>void;actor:ReturnType<typeof useSkillActors>;doc:Effect;stage:Stage;setStage:(s:Stage)=>void;change:(links:SkillLink[],swapRoles?:boolean)=>void;open:(key:string)=>void}){
 const link=doc.links[index]??doc.links[0];
 if(!link)return null;
 const edit=(item:SkillLink,patch:Partial<SkillLink>)=>change(doc.links.map(l=>item===l?{...l,...patch}:l));
 const path=childPath(link,stage),layers=doc.children[path];
 const pawn=stage.pawns?.find(p=>p.index===index);
 const charging=!!link.charges?.length;
 const hands=chargePlan(link,stage),weapon=chargeWeapon(link,stage);
 const events=schedule(doc.links,stage);
 const plan=events.slice(0,doc.links.length);
 for(const item of events)if(item.ordinal===ordinal&&item.slot===0)plan[item.index]=item;
 const current=plan[index]??plan[0];
 const target=onTarget(link,stage.variant,stage.swapRoles);
 const startAtTarget=current.flight?.reverse??target;
 const owner=participant(stage,startAtTarget);
 const factor=profileFactor(link,stage);
 const profileOptions=Object.entries(actor.profiles).map(([k,v])=><option key={k} value={k}>{v.name}</option>);
 const size=(p:{radius:number;height:number})=>p.radius.toFixed(1)+" / "+p.height.toFixed(1);
 const projectile=stage.projectiles?.[path];
 const visible=(layers??[]).filter(renderable);
 const active=visible.length;
 const modes=[...new Set(visible.map(l=>coordinateModes[l.params.CoordinateSystem??1]))];
 const isPawn=mirrorCaster(link)||!!pawnName(link)||!!npcKey(link);
 const relative=link.params.bRelativeToCylinder&&(!isPawn||!!stage.pawnRelative);
 const mixed=relative&&!stage.pawnRelative&&formationShot(link,doc.links,stage);
 return <div className="fx-skill">
  <div className="fx-row"><strong style={{flex:1}}>{t("Запуски","Launches")} · {doc.links.length}</strong>
   <select aria-label={t("Вариант","Variant")} value={stage.simple?"simple":"full"} onChange={e=>setStage({...stage,simple:e.target.value==="simple"})}>
    <option value="full">{t("Обычный","Normal")}</option><option value="simple">{t("Упрощённый","Simple")}</option>
   </select>
  </div>
  {stage.variant?<label className="fx-row">{t("Умение","Skill")}
   <select className="fx-variant" value={doc.variants?.indexOf(stage.variant)} onChange={e=>chooseVariant(+e.target.value)}>
    {doc.variants?.map((v,i)=><option key={i} value={i}>#{v.id} · {t("ур.","Lv.")} {v.min}{v.max!==v.min?"–"+v.max:""} · {v.code} · {+v.cast.toFixed(3)} {t("с","s")} · {v.range<0?t("дальность не задана","range unspecified"):v.range+t(" см"," cm")}</option>)}
   </select>
  </label>:<small>{t("Нет связи с Skillgrp.dat","No Skillgrp.dat match")}</small>}
  {doc.links.some(l=>mirrorCaster(l)||pawnName(l)||npcKey(l))&&<>
   <label className="fx-row" title={t("Сравнение способов применения смещений EffectPawn в превью","Compare EffectPawn offset units in the preview")}>
    {t("Смещения участников","Actor offsets")}
    <select className="fx-pawn-offset" value={stage.pawnRelative?"relative":"cm"} onChange={e=>setStage({...stage,pawnRelative:e.target.value==="relative"})}>
     <option value="cm">{t("Сантиметры","Centimetres")}</option>
     <option value="relative">{t("По капсуле","Relative to capsule")}</option>
    </select>
   </label>
   <small className="fx-pawns">{t("Копии и NPC","Copies and NPCs")} · {stage.pawns?.length??0}</small>
  </>}
  {charging&&<>
   <label className="fx-row" title={t("Меняет правило заряда в превью. Оружие комплекта остаётся прежним.","Override the charge rule only. The equipped weapon stays the same.")}>
    {t("Заряд оружия","Weapon charge")}
    <select className="fx-charge" value={stage.chargeType??""} onChange={e=>setStage({...stage,chargeType:e.target.value===""?undefined:+e.target.value})}>
     <option value="">{t("Авто","Auto")} · {chargeWeapon(link,{...stage,chargeType:undefined})?.name??"—"}</option>
     {doc.chargeHands?.map(h=><option key={h.hand} value={h.hand}>{h.name}</option>)}
    </select>
   </label>
   <small className={hands.length?"fx-charge-info":"fx-charge-info fx-warning"}>{commandsOf(link).find(s=>s.startsWith("EET_"))} · {hands.length?
    hands.map(h=>(h.side==="right"?t("Правая","Right"):t("Левая","Left"))+" · "+(weapon?.[h.side]===1?t("длинный","long"):t("короткий","short"))).join(" / "):
    weapon?t("Для этого оружия заряд отключён","Charge disabled for this weapon"):t("Нет правила для оружия","Weapon rule missing")}</small>
  </>}
  <label className="fx-row" title={t("Меняет местами заклинателя и цель для эффектов, подсветки и полёта. Время фаз и анимация каста сохраняются.","Swap caster and target for effects, lights and flights. Keep phase timing and cast animation.")}>
   {t("Роли эффектов","Effect roles")}
   <select className="fx-roles" value={doc.swapRoles?"swap":"auto"} onChange={e=>change(doc.links,e.target.value==="swap")}>
    <option value="auto">{t("Из клиента","Client defaults")}</option>
    <option value="swap">{t("Поменять местами","Swap caster and target")}</option>
   </select>
  </label>
  <label className="fx-row">{t("Цель","Target")}
   <select title={t("Авто оценивает цель по дальности и размещению эффектов","Auto estimates the target from range and effect placement")} className="fx-target" value={stage.mode} onChange={e=>setStage({...stage,mode:e.target.value as Stage["mode"]})}>
    <option value="auto">{t("Авто","Auto")} · {separateTarget("auto",doc.links,stage.variant,stage.projectiles,stage.simple,stage.swapRoles)?t("другой персонаж","other"):t("на себя","self")}</option>
    <option value="self">{t("На себя","Self")}</option>
    <option value="other">{t("Другой персонаж","Other character")}</option>
    <option value="none">{t("Без персонажей","No characters")}</option>
   </select>
  </label>
  {stage.mode!=="none"&&separateTarget(stage.mode,doc.links,stage.variant,stage.projectiles,stage.simple,stage.swapRoles)&&doc.links.some(l=>l.params.bOnMultiTarget||l.params.bChaining)&&
   <label className="fx-row">{t("Целей в превью","Preview targets")}
    <select className="fx-target-count" value={stage.targets??1} onChange={e=>setStage({...stage,targets:+e.target.value})}>
     {[1,2,3].map(n=><option key={n}>{n}</option>)}
    </select>
   </label>}
  {targetCount(doc.links,stage)>1&&doc.links.some(l=>l.params.bChaining)&&<label className="fx-row fx-field"><span>{t("Шаг цепи, с","Chain interval, s")}</span>
   <Field label="Chain interval" value={stage.chainDelay??0.12} min={0} max={5} set={chainDelay=>setStage({...stage,chainDelay})}/></label>}
  {doc.links.some(supported)&&<label className="fx-row" title={t("Ограничивает время поддерживаемых эффектов с момента запуска","Limit channel effects from each launch")}>{t("Удержание","Channel duration")}
   <select className="fx-hold" value={stage.hold??""} onChange={e=>setStage({...stage,hold:e.target.value?+e.target.value:undefined})}>
    <option value="">{t("Авто","Auto")}</option>
    {[0,0.5,1,2,3,5,10].map(n=><option key={n} value={n}>{n===0?t("Прервать","Interrupt"):n+t(" с"," s")}</option>)}
   </select>
  </label>}
  {stage.mode!=="none"&&<>
   {!!profileOptions.length&&<>
    <div className="fx-row">
     <label htmlFor="fx-caster">{t("Заклинатель","Caster")}</label>
     <select id="fx-caster" className="fx-profile" value={actor.profile} onChange={e=>actor.pick(+e.target.value)}>{profileOptions}</select>
     {scales.button(actor.profiles[actor.profile]?.name,"casting")}
    </div>
    {separateTarget(stage.mode,doc.links,stage.variant,stage.projectiles,stage.simple,stage.swapRoles)&&<div className="fx-row">
     <label htmlFor="fx-recipient">{t("Профиль цели","Target profile")}</label>
     <select id="fx-recipient" className="fx-target-profile" value={actor.targetProfile??""} onChange={e=>actor.pickTarget(e.target.value===""?null:+e.target.value)}>
      <option value="">{t("Как заклинатель","Same as caster")}</option>{profileOptions}
     </select>
     {scales.button(actor.profiles[actor.targetProfile??actor.profile]?.name,"projected")}
    </div>}
   </>}
   {!!actor.options.length&&<label className="fx-row">{t("Анимация","Motion")}<select className="fx-cast" value={actor.clip} onChange={e=>actor.select(e.target.value)}><option value="">{t("Авто","Auto")}</option><option value="client">{t("Только по данным умения","Skill data only")}</option>{actor.options.map(v=><option value={v.id} key={v.id}>{v.name}</option>)}</select></label>}
   {actor.playback&&<small className="fx-phases" style={{overflowWrap:"anywhere"}}>
    {actor.playback.names.join(" → ")}
    {(!actor.clip||actor.clip==="client")&&(
     actor.playback.substitute?<span> · {t("MagicThrow выбран для просмотра","MagicThrow selected for preview")}</span>:
     !stage.variant?<span> · {t("Нет связанного умения. Для просмотра выберите анимацию вручную.","No linked skill. Choose an animation manually for preview.")}</span>:
     !stage.variant.aliases.length?<span> · {stage.variant.code.toLowerCase()==="none"
      ?t("Умение не задаёт анимацию. Можно выбрать её вручную.","The skill specifies no animation. Choose one manually.")
      :t("Для кода "+stage.variant.code+" нет фаз в AnimationCombo.dat. Выберите анимацию вручную.","No phases for "+stage.variant.code+" in AnimationCombo.dat. Choose an animation manually.")}</span>:
     actor.playback.missing.length>0&&<span className="fx-warning"> · {t("Не удалось подобрать клипы для","Could not resolve clips for")} {actor.playback.missing.join(", ")}. {t("Выберите другую анимацию или профиль.","Choose another animation or profile.")}</span>
    )}
   </small>}
   <small className={actor.error?"fx-warning":"fx-ready"}>{actor.error||(actor.count&&!actor.playback?t("Подготовка анимации…","Preparing motion…"):actor.count?t("На сцене","On stage")+" · "+actor.count+" · "+t("Радиус / полувысота","Radius / half height")+" "+size(stage)+(stage.target?" → "+size(stage.target):"")+t(" см"," cm"):t("Загрузка персонажа…","Loading character…"))}</small>
  </>}
  {(separateTarget(stage.mode,doc.links,stage.variant,stage.projectiles,stage.simple,stage.swapRoles)||stage.mode==="none"&&plan.some(x=>x.flight))&&<label className="fx-row fx-field"><span>{t("Дистанция, см","Distance, cm")}</span><Field label="Distance" value={stage.distance} min={30} max={600} set={distance=>setStage({...stage,distance})}/></label>}
  {stage.timing?.shots&&stage.timing.shots.length>1&&doc.links.some(l=>["ShotAction","ExplosionAction"].includes(l.params.Action??""))?
   <><label className="fx-row">{t("Выстрел","Shot")}
    <select className="fx-shots" value={stage.timing.mode??0} onChange={e=>chooseShot(e.target.value==="all"?"all":+e.target.value)}>
     {stage.timing.shots.map((s,i)=><option key={i} value={i}>#{i+1} · {s.toFixed(3)} {t("с","s")} · AttackShot</option>)}
     <option value="all">{t("Вся серия","All shots")} · {stage.timing.shots.length}</option>
    </select>
   </label>
   <small>{t("Только для превью. Серия повторяет выстрел и попадание на каждой метке AttackShot. Подготовка общая.","Preview only. Repeat shot and impact at each AttackShot marker with a single cast.")}</small></>:
   stage.timing&&<small>{t("Выстрел","Shot")} · {stage.timing.shot.toFixed(2)} {t("с","s")} · {stage.timing.marked?"AttackShot":stage.variant?"Skillgrp.dat":t("без метки","no cue")}</small>}
  <div className="fx-layers">{doc.links.map((l,i)=>{
   const key=childPath(l,stage);
   return <div className="fx-row" key={i}>
    <button aria-pressed={l.enabled} title={t("Включить запуск","Toggle launch")} onClick={()=>edit(l,{enabled:!l.enabled})}>{l.enabled?<Eye/>:<EyeOff/>}</button>
    <button title={l.name+" · "+key} aria-pressed={link===l} onClick={()=>select(i)}>
     <span>{i+1}. {key.split(".").at(-1)||l.params.SequenceName||(mirrorCaster(l)?t("Копия заклинателя","Caster copy"):commandsOf(l)[0])||l.name}</span><small>{plan[i].flight?.reverse?"↙ ":plan[i].flight?"↗ ":""}{plan[i].time.toFixed(2)} {t("с","s")}</small>{!doc.children[key]?.some(renderable)&&!doc.commands?.[key]?.ShakeTime&&!stage.pawns?.some(p=>p.index===i)&&"⚠"}
    </button>
   </div>
  })}</div>
  <small>{link.params.Action&&link.params.Action+" · "}{link.name} · {startAtTarget?t("Цель","Target"):t("Источник","Caster")} · {link.params.AttachOn} {link.bone}</small>
  <small className="fx-lifetime">{t("Завершение","End")} · {current.stop!==undefined?(link.params.BR_ForceLifeTime?t("по длительности","forced"):t("при выстреле","on release"))+" · "+current.stop.toFixed(2)+t(" с"," s"):link.params.bAsyncLifeTime?t("независимо от каста","asynchronous"):current.flight?t("по траектории","flight"):t("по времени жизни частиц","particle lifetime")}</small>
  {current.origin&&<small className="fx-origin">
   {t("Старт из центра эффекта","Start at effect center")} · {childPath(current.origin,stage).split(".").at(-1)}
   <br/>{t("Сдвиг XYZ, см","Offset XYZ, cm")} · {scaledOffset(current.origin.offset,current.origin.params.bRelativeToCylinder,owner).map(v=>Number(v.toFixed(3))).join(" / ")}
  </small>}
  {projectile&&<small className="fx-flight">{current.flight?
   <>{current.flight.reverse?t("Обратный полёт","Return flight"):t("Полёт","Flight")} · {current.flight.controls.length?t("Безье","Bézier"):current.flight.hermite?t("Эрмит","Hermite"):t("Прямая","Linear")} · {current.time.toFixed(3)} → {(current.time+current.flight.duration).toFixed(3)} {t("с","s")} · {(link.params.FlyingTime??0)>0?"FlyingTime":t("по скорости","from speed")}<br/>{projectile.speed} {t("см/с","cm/s")} · {projectile.acceleration} {t("см/с²","cm/s²")}</>:
   stage.mode==="self"?t("На себя · без полёта","Self · no flight"):t("Не удалось рассчитать полёт","Flight unavailable")}</small>}
  {lightFor(link)?.enabled&&<small>{t("Подсветка","Light")} · {target?t("цель","target"):t("источник","caster")} · {lightFor(link)?.radius} {t("см","cm")}</small>}
  {pawn&&<small className="fx-pawn-info">{pawn.name} · {pawn.mirror?t("Синхронно с заклинателем","In sync with caster"):Math.round(pawn.first*100)+"–"+Math.round(pawn.last*100)+"%"} · {pawn.start.toFixed(2)} → {pawn.end.toFixed(2)} {t("с","s")}</small>}
  {npcKey(link)&&<>
   <small className="fx-npc">NPC #{link.params.EffectPawnClassID} · {link.npc?.mesh??t("Нет записи в Npcgrp.dat","No Npcgrp.dat entry")}</small>
   {link.enabled&&!pawn&&link.npc&&<small className="fx-warning">{!link.npc.model?t("Модель не импортирована","Model not imported"):stage.mode==="none"?t("Выберите режим с персонажем","Enable a character"):actor.npcIssues?.get(npcKey(link)!)??(actor.npcLoading||!actor.ready?t("Подготовка NPC…","Preparing NPC…"):t("Запуск NPC недоступен","NPC unavailable"))} · {link.params.SequenceName}</small>}
  </>}
  {mirrorCaster(link)&&!pawn&&link.enabled&&<small className="fx-warning">{stage.mode==="none"?t("Выберите режим с персонажем","Enable a character"):!actor.ready?t("Подготовка анимации…","Preparing motion…"):t("Нет интервала показа копии","No copy playback interval")}</small>}
  {pawnName(link)&&!pawn&&link.enabled&&<small className="fx-warning">{stage.mode==="none"?t("Выберите режим с персонажем","Enable a character"):t("Нет доступной анимации копии для профиля","No copy motion for this profile")} · {link.params.SequenceName}</small>}
  {commandsOf(link).filter(s=>(!charging||!s.startsWith("EET_"))&&(!(mirrorCaster(link)||pawnName(link))||!s.startsWith("Pawn "))&&(!npcKey(link)||!s.startsWith("NPC "))).map(s=><small key={s} className="fx-warning">{s} · {t("Команда прочитана, воспроизведение пока недоступно","Command imported, playback unavailable")}</small>)}
  {(link.params.bOnMultiTarget||link.params.bChaining||supported(link))&&<small>{[link.params.bOnMultiTarget&&t("Несколько целей","Multiple targets"),link.params.bChaining&&t("Цепь","Chain"),supported(link)&&t("Удержание","Channel")].filter(Boolean).join(" · ")}</small>}
  {path&&<button className="fx-child" disabled={!layers?.length} onClick={()=>open(path)}>{path} {layers?.length?"↗":""}</button>}
  {hands.filter(h=>h.path!==path).map(h=><button className="fx-child" key={h.side} disabled={!doc.children[h.path]?.length} onClick={()=>open(h.path)}>{h.path} ↗</button>)}
  {!path?(!commandsOf(link).length&&<small className="fx-warning">{t("В пакете нет класса эффекта","No effect class in package")}</small>):doc.commands?.[path]?.ShakeTime&&!active?<small>{t("Тряска камеры","Camera shake")} · {doc.commands[path].ShakeTime?.toFixed(2)} {t("с","s")}</small>:<small className={active?"":"fx-warning"}>{!layers?t("Нет определения в проекте","Missing definition"):t("Активных слоёв","Active layers")+" · "+active+" / "+layers.length}</small>}
  <label className="fx-row fx-field"><span>{t("Задержка, с","Delay, s")}</span><Field label="SpawnDelay" min={0} max={600} value={link.delay} set={delay=>edit(link,{delay})}/></label>
  <label className="fx-row fx-field"><span>{t("Масштаб","Scale")}</span><Field label="ScaleSize" min={0.001} max={25000} value={link.scale} set={scale=>edit(link,{scale:Math.fround(scale)})}/></label>
  {stage.bones&&<small className="fx-effective-scale">{t("В сцене","Scene")} · {+link.scale.toPrecision(6)} × {factor} = {+(link.scale*factor).toPrecision(6)} · {target?t("цель","target"):t("заклинатель","caster")}</small>}
  {!!modes.length&&<small className="fx-modes">{t("Координаты","Coordinates")} · {modes.join(", ")}</small>}
  <LaunchVisuals key={index+"-"+link.reference} link={link} patch={v=>edit(link,v)}/>
  <div className="fx-row fx-field"><span>{mixed?t("Сдвиг, Y в см","Offset, Y in cm"):relative?t("В капсулах","Cylinder"):t("Сдвиг, см","Offset, cm")}</span>{link.offset.map((v,i)=><Field key={i} label={"Offset "+"XYZ"[i]} min={-1e6} max={1e6} value={v} set={x=>edit(link,{offset:link.offset.map((a,j)=>j===i?x:a)})}/>)}</div>
  {relative&&<small className="fx-real-offset">
   {t("Сдвиг XYZ, см","Offset XYZ, cm")} · {launchOffset(link,doc.links,stage,owner).map(v=>Number(v.toFixed(3))).join(" / ")}
   <br/>{mixed?t("По Y используется боковое смещение копии в сантиметрах, по X и Z — размеры капсулы.","Y uses the copy offset in cm. X and Z use capsule dimensions."):t("Капсула задаёт сдвиг по X и Y в радиусах, по Z в полувысотах.","The offset uses capsule radii on X and Y and half heights on Z.")}
  </small>}
  {stage.mode==="none"&&<details><summary>{t("Условия превью","Preview settings")}</summary>
   {([["distance",t("Цель X, см","Target X, cm")],["radius",t("Радиус, см","Radius, cm")],["height",t("Полувысота, см","Half height, cm")]] as const).map(([key,label])=>
    <label className="fx-row fx-field" key={key}><span>{label}</span><Field label={label} value={stage[key]} min={key==="distance"?30:0} max={key==="distance"?600:10000} set={v=>setStage({...stage,[key]:v})}/></label>)}
   <small>{t("Только для сцены. Если сдвиг задан относительно капсулы, X и Y умножаются на радиус, Z на полувысоту.","Preview only. Relative XY use radius, Z uses half height.")}</small>
  </details>}
  {owner.bones&&boneFor(link,owner.bones)==null&&!["AM_None","AM_Trail","AM_Location"].includes(link.params.AttachOn)&&<small className="fx-warning">{t("Нет привязки к кости. Использован центр капсулы.","No bone binding. Using capsule center.")}</small>}
 </div>
}

export function EffectStudio({section,engine,close,fit}:{section:StudioSection;engine:Engine;close:()=>void;fit:(separation?:number)=>void}){
 const [settings,setStage]=useState(defaultStage);
 const [doc,set]=useState<Effect>(),[saved,baseline]=useState<Effect>(),[index,pick]=useState(0);
 const [busy,wait]=useState(false),[error,fail]=useState(""),[refresh,reload]=useState(0);
 const [picker,choose]=useState<"new"|"replace"|"newMesh"|"replaceMesh">();
 const models=picker==="newMesh"||picker==="replaceMesh";
 const dirty=!!doc&&(!doc.path||doc!==saved&&JSON.stringify(doc)!==JSON.stringify(saved));
 const layer=doc?.layers[index];
 const blade=!!doc&&!doc.links.length&&doc.layers.some(l=>l.enabled&&l.params.Strip==="ribbon");
 const enabled=blade||!!doc?.links.length&&settings.mode!=="none";
 const [variantIndex,chooseVariant]=useState(0);
 const [levelRow,chooseLevel]=useState<number>();
 const [launch,selectLaunch]=useState(0);
 const [occurrence,focusShot]=useState(0);
 const [localLayer,focusLayer]=useState(false);
 const local=!doc?.links.length||localLayer&&!!doc.layers.length;
 const [parent,returnTo]=useState<{doc:Effect;saved?:Effect;variant:number;launch:number;index:number;path:string;dirty:boolean;clip:string;profile:number}>();
 const skills=section==="skills"&&!parent;
 const nameLabel=skills?t("Имя сценария","Scenario name"):t("Название эффекта","Effect name");
 const placeholder=skills?t("Новый скилл","New skill"):t("Новый эффект","New effect");
 const Icon=skills?Zap:Sparkles;
 const variant=doc?.variants?.[variantIndex]??doc?.variants?.[0];
 const distance=enabled&&!blade&&separateTarget(settings.mode,doc?.links??[],variant,doc?.projectiles,settings.simple,doc?.swapRoles)?settings.distance:0;
 const previewShot=!!doc?.links.some(l=>l.enabled&&l.params.Action==="ShotAction"&&doc.projectiles?.[childPath(l,settings)]);
 const targets=targetCount(doc?.links??[],{...settings,variant,projectiles:doc?.projectiles,swapRoles:doc?.swapRoles});
 const [selection,setSelection]=useState<{clock:Timing;mode:ShotMode}>();
 const actor=useSkillActors(engine,enabled,distance,variant,previewShot,!!parent&&settings.mode!=="none",targets,doc?.links,doc?.swapRoles,settings.pawnRelative,selection,settings.chainDelay);
 const [grip,chooseGrip]=useState("right");
 const attack=blade?(actor.options.find(x=>/^Atk01_1HS_/i.test(x.name))??actor.options.find(x=>/^Atk01_/i.test(x.name))):undefined;
 useEffect(()=>{if(attack&&!actor.clip)actor.select(attack.id)},[attack,actor.clip]);
 const hand=blade&&actor.ready?bladeJoint(actor.ready.bones,grip==="right"):undefined;
 const scales=useProfileScales(enabled&&!blade);
 const {casting,projected}=scales.value(actor.ready?.frame.name);
 const otherProjected=scales.value(actor.other?.frame.name).projected;
 const clock=actor.playback?.clock;
 const shotMode=clock&&selection?.clock===clock?selection.mode:0;
 const ordinal=shotMode==="all"?occurrence:0;
 const stage=useMemo<Stage>(()=>({...settings,pawns:actor.pawns,chargeHands:doc?.chargeHands,hand:actor.ready?.mountedHand,swapRoles:doc?.swapRoles,ribbonJoint:hand,variant,projectiles:doc?.projectiles,timing:clock?shotTiming(clock,shotMode,variant?.recovery):(variant?timing(variant,[]):undefined),
  ...(actor.ready?{casting,projected,bones:actor.ready.bones,radius:actor.ready.frame.radius,height:actor.ready.frame.half}:{}),
  target:actor.other?{hand:actor.other.mountedHand,bones:actor.other.bones,radius:actor.other.frame.radius,height:actor.other.frame.half,projected:otherProjected}:undefined
 }),[settings,actor.ready,actor.other,actor.pawns,clock,shotMode,variant,doc?.chargeHands,doc?.projectiles,doc?.swapRoles,casting,projected,otherProjected,hand]);
 const center=()=>fit(enabled?distance:undefined);
 useEffect(()=>{center()},[enabled,distance]);
 function discard(){return !dirty||confirm(skills?t("Отменить несохранённые изменения скилла?","Discard unsaved skill changes?"):t("Отменить несохранённые изменения эффекта?","Discard unsaved effect changes?"))}
 function leave(){
  if(busy||!discard())return;
  if(!parent){close();return}
  set(parent.doc);focusLayer(false);baseline(parent.saved);pick(parent.index);selectLaunch(parent.launch);chooseVariant(parent.variant);
  actor.pick(parent.profile);actor.select(parent.clip);returnTo(undefined);fail("");
 }
 async function openChild(path:string){
  if(!doc||busy)return;
  wait(true);fail("");
  try{
   const child=await api<Effect>("open",{path});
   returnTo({doc,saved,variant:variantIndex,launch,index,path,dirty,clip:actor.clip,profile:actor.profile});
   show(child);
  }catch(e){fail(String(e))}finally{wait(false)}
 }
 function show(d?:Effect){
  if(!d?.path||d.path!==doc?.path){chooseVariant(0);selectLaunch(0);focusLayer(false);actor.select("")}
  set(d);baseline(d);pick(0);fail("");choose(undefined);
 }
 function create(copy=false){
  if(!discard())return;
  show(copy&&doc?{...blank(),title:doc.title+"_copy",swapRoles:doc.swapRoles,variants:doc.variants,projectiles:doc.projectiles,layers:doc.layers,links:doc.links,children:doc.children}:blank());
 }
 async function run(action:string,path=doc?.path,skillId?:number){
  if(busy||action==="open"&&!discard())return;
  if(action==="delete"&&dirty&&!discard())return;
  if(action==="delete"&&!confirm((doc?.imported?t("Переместить в корзину?","Move to deleted?"):skills?t("Удалить скилл проекта навсегда?","Permanently delete project skill?"):t("Удалить эффект проекта навсегда?","Permanently delete project effect?"))+" "+doc?.title))return;
  if(action==="reset"&&!confirm(t("Отменить все правки и вернуть оригинал?","Discard all edits and restore original?")))return;
  wait(true);fail("");
  try{
   const writing=action==="save"||action==="create";
   const data=await api<Effect>(action,writing?{...doc,children:undefined}:{path,revision:doc?.revision});
   if(parent&&action!=="open"&&path&&Object.hasOwn(parent.doc.children,path)){
    const children={...parent.doc.children,[path]:action==="delete"?null:data.layers};
    returnTo({...parent,doc:{...parent.doc,children},saved:parent.saved&&{...parent.saved,children}});
   }
   show(action==="delete"?undefined:data);
   if(skillId!==undefined)chooseVariant(Math.max(0,data.variants?.findIndex(v=>v.id===skillId)??0));
   if(writing)pick(Math.min(index,Math.max(0,data.layers.length-1)));
   if(action!=="open")reload(x=>x+1);
  }catch(e){fail(String(e))}finally{wait(false)}
 }
 function save(){if(dirty&&doc&&!picker)void run(doc.path?"save":"create")}
 useEffect(()=>{
  function keys(e:KeyboardEvent){
   if((e.ctrlKey||e.metaKey)&&e.code==="KeyS"){e.preventDefault();save()}
   if(!busy&&e.key==="Escape"){if(picker)choose(undefined);else leave()}
  }
  function protect(e:BeforeUnloadEvent){if(dirty||busy||parent?.dirty)e.preventDefault()}
  window.addEventListener("keydown",keys);window.addEventListener("beforeunload",protect);
  return ()=>{window.removeEventListener("keydown",keys);window.removeEventListener("beforeunload",protect)};
 });
 function edit(values:Partial<Layer>,at=index){
  if(doc)set({...doc,layers:doc.layers.map((l,i)=>i===at?{...l,...values}:l)})
 }
 function append(l:Layer){
  if(!doc)return;
  // New local IDs cannot alias package exports or a deleted branch.
  if(l.params.EmitterRef!=null||l.params.Strip==="beam"){
   const ids=doc.layers.flatMap(x=>[x.params.EmitterRef??0,x.params.BranchEmitterRef??0]);
   let id=-1;
   while(ids.includes(id))id--;
   l={...l,params:{...l.params,EmitterRef:id,...(l.params.Strip==="beam"?{UseBranching:false,BranchEmitterRef:undefined,BranchEmitter:undefined}:{})}};
  }
  focusLayer(true);pick(doc.layers.length);set({...doc,layers:[...doc.layers,l]})
 }
 function remove(){
  if(doc&&layer&&confirm(t("Убрать эмиттер?","Remove emitter?")+" "+layer.name)){
   pick(Math.max(0,index-1));set({...doc,layers:doc.layers.filter((_,i)=>index!==i)});
  }
 }
 const locked=busy||!!doc?.removed;
 return createPortal(<div className="effect-studio">{scales.dialog}
  <style>{styles}</style>
  <div className="fx-head fx-row">
   {parent&&<button className="fx-back" disabled={busy} onClick={leave} title={parent.doc.title}><ArrowLeft/>{t("К скиллу","Back to skill")}{parent.dirty?" *":""}</button>}
   <Icon/><strong>{skills?t("Скиллы","Skills"):t("Эффекты","Effects")}</strong>
   {!skills&&<button disabled={busy} onClick={()=>create()}><Plus/>{t("Создать","New")}</button>}
   <button disabled={locked||!doc} title={t("Копировать эмиттеры и запуски","Copy emitters and launches")} onClick={()=>create(true)}><Copy/>{t("Копия","Copy")}</button>
   <button disabled={locked||!dirty} className="fx-primary" onClick={save}><Save/>{t("Сохранить","Save")}{dirty?" *":""}</button>
   {doc?.removed?<button disabled={busy} onClick={()=>void run("restore")}>{t("Восстановить","Restore")}</button>:<>
   {doc?.canReset&&doc.revision&&<button disabled={busy} onClick={()=>void run("reset")}><RotateCcw/>{t("К оригиналу","Reset")}</button>}
   <button disabled={busy||!doc?.path} onClick={()=>void run("delete")}><Trash2/>{t("Удалить","Delete")}</button></>}
   <span style={{flex:1}}/>
   {busy&&"…"}
   {!parent&&<button disabled={busy} title="Esc" onClick={leave}><X/>{t("Закрыть","Close")}</button>}
  </div>
  {parent&&<Catalog key="child" initialSearch={parent.path} active={doc?.path} refresh={refresh} disabled={busy} select={row=>void run("open",row.path)}/>}
  <Catalog key="main" section={section} hidden={!!parent} active={parent?.doc.path??doc?.path} refresh={refresh} disabled={busy} select={(row,id)=>void run("open",row.path,id)}/>
  {error&&<div role="alert" className="fx-error">{error}</div>}
  <Player key={(doc?.path??"empty")+":"+variantIndex} engine={engine} doc={doc} stage={stage} fit={center} selected={local?index:launch} ordinal={ordinal} local={local}
   select={(i,n,isLayer)=>{focusLayer(isLayer);focusShot(n);if(isLayer)pick(i);else selectLaunch(i)}}/>
  <div className="fx-side">
   {!doc?<><strong>{t("Свойства","Properties")}</strong><p>{skills?t("Найдите скилл по имени или ID. Выберите его, чтобы проверить заклинателя, цель и запуски. Для нового варианта используйте «Копия».","Find a skill by name or ID to inspect its caster, target and launches. Use Copy for a new variant."):t("Выберите эффект в каталоге или создайте новый и добавьте эмиттер.","Select an effect or create one and add an emitter.")}</p></>:
    <fieldset disabled={locked}>
     {skills&&variant&&<SkillCard key={doc.path+":"+variant.id} variant={variant} selected={levelRow} pick={chooseLevel}/>}
     <strong>{skills?t("Имя сценария","Scenario name"):nameLabel}</strong>
     <input aria-label={nameLabel} value={doc.title} placeholder={placeholder} maxLength={100} onChange={e=>set({...doc,title:e.target.value})}/>
     <small>{doc.path||placeholder} · {t("Событий","Events")} {doc.references}</small>
     {blade&&<div className="fx-skill">
      <strong>{t("Движение ленты","Ribbon motion")}</strong>
      <small>{t("Лента следует за креплением оружия и его дальней вершиной. Выбор не записывается в эффект.","Preview follows the weapon socket and its furthest vertex. This choice is local to the preview.")}</small>
      <label className="fx-row">{t("Персонаж","Character")}<select className="fx-profile" value={actor.profile} onChange={e=>actor.pick(+e.target.value)}>{Object.entries(actor.profiles).map(([k,v])=><option key={k} value={k}>{v.name}</option>)}</select></label>
      <label className="fx-row">{t("Кисть","Hand")}<select value={grip} onChange={e=>chooseGrip(e.target.value)}><option value="right">{t("Правая","Right")}</option><option value="left">{t("Левая","Left")}</option></select></label>
      <label className="fx-row">{t("Анимация","Motion")}<select className="fx-cast" value={actor.clip} onChange={e=>actor.select(e.target.value)}>{actor.options.map(o=><option key={o.id} value={o.id}>{o.name}</option>)}</select></label>
      <small className={actor.error||hand===-1?"fx-warning":"fx-ready"}>{actor.error||(hand===-1?t("Кость не найдена","Missing joint"):actor.count?t("На сцене","On stage")+" · "+actor.ready?.bones[hand??0]:t("Загрузка…","Loading…"))}</small>
     </div>}
     {!!doc.links.length&&<SkillPanel ordinal={ordinal} chooseShot={mode=>{focusShot(0);if(clock)setSelection({clock,mode})}} index={launch} select={i=>{selectLaunch(i);focusLayer(false)}} scales={scales} chooseVariant={chooseVariant} key={doc.path} doc={doc} actor={actor} stage={stage} setStage={v=>setStage(old=>({...old,mode:v.mode,simple:v.simple,distance:v.distance,chargeType:v.chargeType,pawnRelative:v.pawnRelative,targets:v.targets,chainDelay:v.chainDelay,hold:v.hold,...(!v.bones?{height:v.height,radius:v.radius}:{})}))} change={(links,swapRoles=doc.swapRoles)=>set({...doc,links,swapRoles})} open={path=>void openChild(path)}/>}
     <div className="fx-row"><strong style={{flex:1}}>{doc.links.length?t("Собственные эмиттеры","Local emitters"):t("Эмиттеры","Emitters")} · {doc.layers.length}</strong>
      <button disabled={doc.layers.length+doc.links.length>=128} title={t("Добавить спрайт","Add sprite emitter")} onClick={()=>choose("new")}><Plus/></button>
      <button disabled={doc.layers.length+doc.links.length>=128} title={t("Добавить сетку","Add mesh emitter")} onClick={()=>choose("newMesh")}><Box/></button>
      <button disabled={!layer||doc.layers.length+doc.links.length>=128} title={t("Копировать эмиттер","Duplicate emitter")} onClick={()=>layer&&append({...layer,name:layer.name+"_copy"})}><Copy/></button>
      <button disabled={!layer} title={t("Удалить эмиттер","Delete emitter")} onClick={remove}><Trash2/></button>
     </div>
     <div className="fx-layers">{doc.layers.map((l,i)=><div className="fx-row" key={i}>
      <button aria-pressed={l.enabled} title={t("Включить / отключить","Toggle")} onClick={()=>edit({enabled:!l.enabled},i)}>{l.enabled?<Eye/>:<EyeOff/>}</button>
      <button aria-pressed={i===index} onClick={()=>{pick(i);focusLayer(true)}}>{l.mesh!=null?<Box/>:l.texture&&<img src={url(l.texture)} alt=""/>}<span>{l.name}</span>{!ready(l)?"⚠":l.rate<=0||!l.params.Opacity?" · 0":null}</button>
     </div>)}</div>
     {!!doc.others.length&&<details className="fx-warning"><summary>{t("Без превью","No preview")} · {doc.others.length}</summary>{doc.others.map((o,i)=><small key={i}>{o.kind} · {o.name} {o.kind==="L2EffectEmitter"&&!o.source?t("Нет ссылки EffectClass","Missing EffectClass reference"):o.source}</small>)}</details>}
     {layer?.params.Strip==="beam"&&layer.params.DetermineEndPointBy===3&&<label className="fx-row fx-field"><span>{t("Цель X, см","Target X, cm")}</span><Field label="Preview target X" value={settings.distance} min={30} max={600} set={distance=>setStage({...settings,distance})}/></label>}
     {layer?<Inspector key={doc.path+":"+index} l={layer} layers={doc.layers} edit={edit} pick={mesh=>choose(mesh?"replaceMesh":"replace")}/>:doc.links.length?null:<small>{t("Нажмите + для спрайта или куб для сетки.","Use + for a sprite or the cube for a mesh.")}</small>}
    </fieldset>}
  </div>
  {picker&&<div className="fx-mask"><div role="dialog">
   <div className="fx-row"><strong style={{flex:1}}>{models?t("Статические модели","Static meshes"):t("Текстуры проекта","Project textures")}</strong><button onClick={()=>choose(undefined)}><X/></button></div>
   <Catalog models={models} textures={!models} active={models?layer?.mesh??undefined:layer?.texture} select={x=>{
    if(picker==="newMesh")append(modelEmitter(x,(doc?.layers.length??0)+1));
    else if(picker==="replaceMesh")edit({animation:undefined,mesh:x.path,meshSource:x.title,sections:x.sections,texture:x.texture??"",source:x.texture??"",params:{...layer!.params,UseSectionMaterials:true,CustomMaterials:undefined}});
    else if(picker==="new")append(emitter(x,(doc?.layers.length??0)+1));
    else edit({animation:x.animation,texture:x.path,source:x.title,...(layer?.mesh!=null?{params:{...layer.params,UseSectionMaterials:false}}:{})});
    choose(undefined);
   }}/>
  </div></div>}
 </div>,document.body);
}

const styles=`
body:has(.effect-studio){--fx-left:clamp(214px,21vw,350px);--fx-right:clamp(310px,25vw,425px)}
body:has(.fx-player[data-timeline=true]){--fx-player-height:133px}
body:has(.effect-studio) .surface{position:fixed!important;inset:54px var(--fx-right) var(--fx-player-height,96px) var(--fx-left)!important;z-index:9900!important;width:auto!important;height:auto!important}
body:has(.effect-studio) .surface>:not(canvas,.scene-fps,style){display:none!important}
.effect-studio{position:fixed;inset:0;z-index:9901;display:grid;grid-template-columns:var(--fx-left) minmax(0,1fr) var(--fx-right);grid-template-rows:54px minmax(0,1fr) var(--fx-player-height,96px);color:#d6e3ee;font:13px/1.45 "Segoe UI",sans-serif;pointer-events:none;--accent:#50e4be;--line:#314053;--panel:#151e2b}
.effect-studio>*{pointer-events:auto;background:var(--panel);padding:12px;border:1px solid var(--line);min-width:0}
.effect-studio :is(button,input,select){font:inherit;color:inherit;min-width:0;border:1px solid var(--line);border-radius:5px;background:#0d1521;padding:5px 8px;accent-color:var(--accent);height:31px}
.effect-studio input:focus{outline:1px solid var(--accent)}
.effect-studio button,.fx-row,.fx-field,.fx-search,.fx-side label{display:flex;align-items:center;gap:7px}
.effect-studio button{cursor:pointer;background:#202d3e;white-space:nowrap;justify-content:center}
.effect-studio button:hover{background:#30445a}
.effect-studio button:disabled{opacity:.43;cursor:default}
.effect-studio button[aria-pressed=true]{color:var(--accent);background:#163b3d;border-color:#2c786c}
.effect-studio .fx-primary{color:#092520;background:var(--accent);font-weight:600}
.effect-studio .fx-primary:hover{background:#82f5da}
.effect-studio svg{width:16px;height:16px;flex:none}
.fx-head{grid-column:1/-1;background:#101925}
.fx-head strong{font-size:16px;margin-right:12px}
.fx-head>svg{color:var(--accent);width:21px;height:21px}
.fx-catalog,.fx-side fieldset,.fx-mask>div{display:flex;flex-direction:column;gap:10px;min-height:0}
.fx-catalog{grid-column:1;grid-row:2/4}
.fx-catalog>.fx-row,.fx-side label:has(select){justify-content:space-between}
.fx-search input,.fx-tabs button,.fx-layers button+button,.fx-field input{flex:1}
.fx-tabs{display:grid;grid-template-columns:repeat(2,1fr);gap:4px}
.fx-tabs button{padding:4px;font-size:12px}
.fx-items,.fx-side,.fx-layers{overflow:auto;scrollbar-color:#38485b transparent}
.fx-items{flex:1}
.fx-items button,.fx-layers button+button,.fx-side .fx-texture{width:100%;text-align:left;justify-content:flex-start;height:auto}
.fx-items button{border:1px solid transparent;background:transparent;padding:8px 5px}
.effect-studio button span,.fx-items small{display:block;text-overflow:ellipsis;white-space:nowrap;overflow:hidden}
.effect-studio small{display:block;font-size:12px;color:#98acc3;overflow-wrap:anywhere}
.fx-side{grid-column:3;grid-row:2/4}
.fx-side fieldset{min-width:0;padding:0;border:none;margin:0}
.fx-side details{border-top:1px solid var(--line);padding-top:8px}
.effect-studio img.fx-skill-icon{width:32px;height:32px;border-radius:4px;object-fit:contain;flex:none;background:#101724}
.fx-skill-entry{flex:1;min-width:0}
.fx-skill-card{border:1px solid var(--line);background:#101925;border-radius:6px;padding:10px;display:grid;gap:7px;overflow-wrap:anywhere}
.fx-skill-card .fx-row>div{flex:1;min-width:0}
.fx-skill-card strong{color:#83f0d3;font-size:15px;line-height:1.2}
.fx-skill-card small{display:block}
.fx-skill-card p{white-space:pre-wrap;margin:0;color:#c4d4e4;font-size:12px;line-height:1.5;max-height:11em;overflow:auto}
.fx-skill-card .fx-level{width:auto;max-width:40%;flex:none;font-size:12px;padding-inline:5px}
.fx-skill{display:grid;gap:8px;grid-template-columns:minmax(0,1fr);border-bottom:1px solid var(--line);padding-bottom:10px}
.fx-skill select{max-width:70%}
.fx-skill .fx-profile,.fx-skill .fx-target-profile{min-width:0;flex:1}
.fx-skill .fx-profile-settings{flex:none;color:var(--accent);min-width:44px}
.fx-skill .fx-effective-scale{color:var(--accent)}
.fx-skill .fx-child{white-space:normal;overflow-wrap:anywhere;height:auto;text-align:left;justify-content:flex-start;color:var(--accent)}
.fx-skill .fx-layers small{margin-left:auto;flex:none;white-space:nowrap}
.fx-skill .fx-field input{min-width:0;width:0}
.effect-studio small.fx-warning{color:#ecc989}
.fx-slot{display:flex;align-items:center;gap:9px;padding:6px 0}
.fx-slot div{min-width:0;overflow-wrap:anywhere}
.fx-slot small{display:block;margin-top:3px}
.fx-slot b{font-weight:500}
.fx-side summary{cursor:pointer;font-weight:600}
.fx-side details :is(.fx-field,label){margin-top:6px}
.fx-field span{width:34%;font-size:12px}
.fx-field input{padding:3px 4px;font-variant-numeric:tabular-nums}
.fx-side input[type=checkbox]{height:15px;width:15px;margin:0}
.fx-layers{max-height:23vh}
.fx-layers .fx-row{margin:0 0 3px}
.effect-studio img{width:42px;height:42px;background:#090f18;object-fit:contain}
.fx-layers img{width:20px;height:20px}
.fx-warning{color:#ecc989}
.fx-player{grid-column:2;grid-row:3;font-variant-numeric:tabular-nums;padding:10px 16px}
.fx-shake-control{display:flex;align-items:center;gap:5px;white-space:nowrap;font-size:12px;cursor:pointer}
.fx-shake-control input[type=checkbox]{width:14px;height:14px;margin:0;accent-color:var(--accent)}
.fx-player input[type=range]{width:100%;height:14px;margin:5px 0;padding:0}
.fx-seek{margin-bottom:6px;font-size:12px}
.fx-seek select{flex:1;text-overflow:ellipsis}
.fx-seek button{flex:none}
.fx-seek option{font-variant-numeric:tabular-nums}
.fx-player small{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
@media(max-width:1100px){.fx-player{padding-inline:5px}.fx-player .fx-row{gap:3px;font-size:11px}.fx-player button{padding-inline:4px}}
.fx-error{grid-area:2/2;align-self:start;margin:44px 15px;color:#ffb9ac;border-color:#ab594e;overflow-wrap:anywhere}
.fx-mask{position:fixed;inset:0;background:#02081599;display:grid;place-items:center}
.fx-mask>div{width:min(580px,90vw);height:80vh;border-radius:10px;border:1px solid #405773;background:var(--panel);padding:18px}
.fx-mask .fx-catalog{flex:1}
`;
