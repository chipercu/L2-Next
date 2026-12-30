import {renderSections,type Section} from "./effectSurface";
import {KeyEditor} from "./keyEditor";
import {useEffect,useRef,useState} from "react";
import {request} from "./sources";
type Engine=typeof import("../../../../target/editor-web/editor.js");
type Menu={file:string;reference:number;clips:{id:string;name:string}[]};
type Sprite={sections?:Section[];time:number;event:number;effect:string;name:string;bone:string};
type Clip={sequence:string;sprites?:Sprite[];skirtSequence?:string|null;wingSequence?:string|null;frames:number;rate:number;events:unknown[]};
const t=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
export function MotionPanel({readonly,avatar,engine,id,revision,pickBone,rig,sounds}:{readonly?:boolean;avatar?:import("./character").Avatar;sounds:import("./api").Sound[];rig:React.RefObject<import('./jointOverlay').RigControl>;pickBone:(n:number)=>void;engine?:Engine;id:string;revision:unknown}){
 const [menu,list]=useState<Menu>(),[key,choose]=useState(""),[error,fail]=useState("");
 const [clip,set]=useState<Clip>(),[playing,play]=useState(false),[speed,rate]=useState(1);
 const [editing,edit]=useState(false);
 const [effects,toggleEffects]=useState(true),[liveParticles,particles]=useState(0);
 const sprites=clip?.sprites??[];
 const cues=Array.from(new Map(sprites.map(s=>[s.event,s])).values()).sort((a,b)=>a.time-b.time);
 useEffect(()=>{
   particles(0);
   if(!engine||editing||!effects||!clip?.sprites?.length)return;
   if(!engine.preview_sprites(avatar?.id??id,clip.sequence,JSON.stringify(clip.sprites.map(s=>({...s,sections:renderSections(s.sections)}))))){
    fail(t("Не удалось прочитать параметры частиц","Cannot read particle parameters"));
    return;
   }
   const timer=window.setInterval(()=>particles(engine.sprite_count()),80);
   return ()=>{clearInterval(timer);engine.preview_sprites("","","")};
 },[clip,engine,avatar?.id,id,effects,editing]);
 function jumpEffect(){
  if(!clip||!cues.length)return;
  play(false);toggleEffects(true);
  const next=cues.find(c=>c.time*clip.frames>cursor.current+0.01)??cues[0];
  seek(Math.min(clip.frames-1,Math.ceil(next.time*clip.frames+clip.rate*0.06)));
 }
 useEffect(()=>{
  if(!engine||!readonly||!avatar)return;
  engine.cloth_pause(!!clip&&!playing);
  return ()=>engine.cloth_pause(false)
 },[engine,readonly,avatar,clip,playing]);
 const currentSkin=useRef(avatar);currentSkin.current=avatar;
 function skinned(c:unknown){
 const a=currentSkin.current;
 return JSON.stringify(a?{...(c as Clip),id:a.id,fabric:a.fabric,joints:a.joints,weights:a.weights}:c)
 }
 useEffect(()=>{
 if(clip&&engine){engine.load_motion(skinned(clip));engine.motion_frame(cursor.current)}
 },[avatar?.id]);
 const blend=useRef(150),cursor=useRef(0),[frame,show]=useState(0);
 function seek(v:number){cursor.current=v;show(Math.floor(v));engine?.motion_frame(v)}
 useEffect(()=>{
   let live=true;
   request<Menu>("meshMotion",{id}).then(m=>{if(live)list(m)}).catch(e=>{if(live)fail(String(e))});
   return ()=>{live=false};
 },[id,revision]);
 useEffect(()=>()=>{engine?.load_motion("")},[engine,id]);
 useEffect(()=>{
   if(!engine)return;
   let live=true;play(false);set(undefined);fail("");
   if(!key){engine.load_motion("");seek(0)}
   if(key)request<Clip>("meshMotion",{id,clip:key,previewEffects:true,wing:avatar?.wing,skirt:avatar?.skirt}).then(c=>{
     if(!live)return;
     if(!engine.load_motion(skinned({...c,blend_ms:blend.current})))throw Error(t("Неподдерживаемые ключи или скелет","Unsupported keys or skeleton"));
     seek(0);set(c);play(true);
   }).catch(e=>{if(live){engine.load_motion("");seek(0);fail(String(e))}});
   return ()=>{live=false};
 },[engine,id,key,avatar?.wing,avatar?.skirt]);
 useEffect(()=>{
   if(!playing||!clip)return;
   let prior=performance.now(),task=0;
   function tick(now:number){
     seek((cursor.current+Math.max(0,now-prior)*speed*clip!.rate/1000)%clip!.frames);
     prior=now;task=requestAnimationFrame(tick);
   }
   task=requestAnimationFrame(tick);return ()=>cancelAnimationFrame(task);
 },[clip,playing,speed]);

 const clips=menu?.clips??[];
 function step(delta:number){
   const i=clips.findIndex(c=>c.id===key);
   choose(clips[i<0?(delta>0?0:clips.length-1):(i+delta+clips.length)%clips.length].id);
 }
 if(!clips.length&&!error)return menu?.reference&&menu.reference>0?<small className="bind-label">{t("Импортируйте MeshAnimation","Import MeshAnimation")} · {menu.file} №{menu.reference}</small>:null;
 return <div className="motion-panel" style={cues.length?{width:"min(1050px,96%)"}:undefined}>
 {clips.length>0&&<>
 <button title={t("Предыдущая анимация","Previous animation")} onClick={()=>step(-1)}>│◀</button>
 <select title={t("Выбрать клип","Choose clip")+" · "+clips.length} value={key} onChange={e=>choose(e.target.value)}>
 <option value="">{t("Исходная поза","Bind pose")}</option>
 {clips.map(c=><option key={c.id} value={c.id}>{c.name}</option>)}</select>
 <button title={t("Следующая анимация","Next animation")} onClick={()=>step(1)}>▶│</button>
 <select title={t("Переход к следующему клипу","Transition to next clip")} defaultValue={blend.current} onChange={e=>{blend.current=Number(e.target.value)}}>
 {[0,100,150,250,500].map(v=><option key={v} value={v}>{v?v+t(" мс"," ms"):t("Сразу","Instant")}</option>)}</select>
 </>}
 {error&&<span role="alert">{error}</span>}
 {clip&&<>
 {clip.skirtSequence===null&&<small title={t("Нет отдельной анимации полотнищ для этого клипа","No matching skirt animation for this clip")}>{t("Полотнища · исходная поза","Skirt · bind pose")}</small>}
 {clip.wingSequence===null&&<small title={t("Отдельной анимации крыла для этого клипа нет","No matching wing animation for this clip")}>{t("Крыло · исходная поза","Wing · bind pose")}</small>}
 {!readonly&&<button title={t("Редактировать ключи и события общего клипа","Edit shared clip keys and events")} onClick={()=>{play(false);seek(frame);edit(true)}}>{t("Редактировать","Edit")}</button>}
 {editing&&<KeyEditor sounds={sounds} copied={entry=>{list(m=>m&&({...m,clips:[...m.clips,entry].sort((a,b)=>a.name.localeCompare(b.name))}));edit(false);pickBone(-1);choose(entry.id)}} rig={rig} pickBone={pickBone} playing={playing} play={play} name={clips.find(x=>x.id===key)?.name??""} id={id} clip={key} frames={clip.frames} frame={frame} seek={seek}
 apply={(c,saved)=>{if(!engine?.load_motion(skinned(c)))throw Error(t("Ошибка позы","Pose error"));if(saved)set(c as Clip);engine.motion_frame(cursor.current);}}
 close={saved=>{play(false);pickBone(-1);if(!saved){engine?.load_motion(skinned(clip));seek(frame)}edit(false)}}/>}
 {!!cues.length&&<>
 <button className="motion-fx" aria-pressed={effects} style={{color:effects?"#7de2ce":undefined,minWidth:60,fontVariantNumeric:"tabular-nums"}}
  title={t("Частицы SpriteEmitter · активно сейчас","SpriteEmitter particles · active now")+" · "+liveParticles+"\n"+cues.map(c=>(1+Math.floor(c.time*clip.frames))+" · "+c.effect+" · "+c.bone).join("\n")}
  onClick={()=>toggleEffects(!effects)}>FX {effects?liveParticles:"–"}</button>
 <button className="motion-fx-next" title={t("Следующий эффект · пауза после запуска","Next effect · pause after start")} onClick={jumpEffect}>↦ {cues.length}</button>
 </>}
 <button title={playing?t("Пауза","Pause"):t("Пуск","Play")} onClick={()=>play(!playing)}>{playing?"Ⅱ":"▶"}</button>
 <button title={t("В начало","Rewind")} onClick={()=>{play(false);seek(0)}}>↤</button>
 <input type="range" title={t("Кадр","Frame")} min={0} max={clip.frames-1} value={frame} onChange={e=>{play(false);seek(e.target.valueAsNumber)}}/>
 <output>{frame+1} / {clip.frames} · {clip.rate.toFixed(1)} fps</output>
 <select title={t("Скорость","Speed")} value={speed} onChange={e=>rate(Number(e.target.value))}>{[.25,.5,1,1.5,2].map(v=><option key={v} value={v}>{v}×</option>)}</select>
 </>}
 </div>
}
