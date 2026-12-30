import {request} from "./sources";
import type {Avatar} from "./character";
import type {OutfitKind} from "./wardrobe";
import {useEffect,useRef,useState} from "react";
import {createPortal} from "react-dom";
import type {Engine} from "./surface";
import type {Orbit} from "./jointOverlay";

type Model={id:string;cloth:number;bones:number;triangles:number;sections:number;clips:string[]};
type Status={models:Model[];error?:string;count:number};
type Mode="rigid"|"run"|"flat"|"hidden"|"freeze";
type Row={mode:Mode;pose:number;prop:number;count:number;mixed:boolean;fps:number;p95:number;frames:number;ms:number};
const t=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
const sleep=(ms:number)=>new Promise<void>(resolve=>setTimeout(resolve,ms));
const names=new Map<string,string>();
// The wardrobe remounts on profile changes, while the WASM scene stays alive.
let expanded=false,last:Row[]=[],resolution="";
const status=(engine:Engine):Status=>JSON.parse(engine.crowd_status()||'{"models":[], "count":0}');
function summarize(count:number,mixed:boolean,mode:Mode,samples:Float32Array):Row{
 const values:number[]=[];
 let pose=0,prop=0;
 for(let i=0;i+2<samples.length;i+=3){
  if(!Number.isFinite(samples[i])||samples[i]<=0)continue;
  values.push(samples[i]);pose+=samples[i+1];prop+=samples[i+2];
 }
 values.sort((a,b)=>a-b);
 if(values.length<5)throw Error(t("Недостаточно кадров","Too few frames"));
 const ms=values.reduce((sum,v)=>sum+v,0),frames=values.length;
 return {mode,count,mixed,frames,ms,fps:frames*1000/ms,p95:values[Math.ceil(frames*.95)-1],pose:pose/frames,prop:prop/frames};
}
const modeName=(mode:Mode)=>({run:"",rigid:t("Без сим.","No sim"),freeze:t("Пауза","Frozen"),flat:t("Без текстур","Flat"),hidden:t("Скрыты","Hidden")})[mode];

export function SceneFps({engine}:{engine:Engine}){
 const [fps,set]=useState(0);
 useEffect(()=>{
  const interval=window.setInterval(()=>set(engine.scene_fps()),250);
  return ()=>clearInterval(interval);
 },[engine]);
 return <output className="scene-fps" style={{position:"absolute",zIndex:9902,top:12,left:"50%",transform:"translateX(-50%)",background:"#0a1322df",border:"1px solid #41536d",padding:"4px 10px",borderRadius:5,color:fps>=55?"#85ebc6":fps>=30?"#ffd489":"#ff9b86",font:"bold 14px monospace",pointerEvents:"none"}}>{fps>0?fps.toFixed(1):"—"} FPS</output>
}

type Kind="create"|"mage";
type Job={remaining:number[];kind:Kind;original:number;outfit:OutfitKind|"base";done:number};
export function useCreationBatch(person:number|undefined,choose:(index:number)=>void,next:{current:OutfitKind|"base"}){
 const [job,setJob]=useState<Job>(),[error,fail]=useState("");
 function start(profiles:number[],outfit:Job["outfit"]){
  if(job||person===undefined||!profiles.length)return;
  const remaining=Array.from(new Set(profiles)).sort((a,b)=>a-b);
  fail("");expanded=true;
  setJob({remaining,kind:"create",original:person,outfit,done:0});
  choose(remaining[0]);
 }
 function finish(reason=""){
  if(!job)return;
  setJob(undefined);fail(reason);next.current=job.outfit;
  choose(job.original);
 }
 function advance(hasMage:boolean){
  if(!job)return;
  const mage=job.kind==="create"&&hasMage;
  const remaining=mage?job.remaining:job.remaining.slice(1);
  if(!remaining.length){finish();return}
  setJob({...job,remaining,kind:mage?"mage":"create",done:job.done+1});
  choose(remaining[0]);
 }
 useEffect(()=>{
  if(!job)return;
  const timer=window.setTimeout(()=>finish(t("Не удалось собрать комплект для профиля ","Cannot assemble outfit for profile ")+job.remaining[0]),45000);
  return ()=>clearTimeout(timer);
 },[job]);
 const overlay=job&&createPortal(<div style={{position:"fixed",inset:0,zIndex:9999,display:"flex",alignItems:"flex-end",justifyContent:"center"}}>
  <div className="fps-progress" style={{background:"#152235",color:"#edf6ff",padding:"12px 20px",borderRadius:8}}>
   {t("Сборка комплектов","Loading outfits")} · {job.done} {t("готово","ready")} · {t("осталось профилей","profiles left")} {job.remaining.length}
   {" "}<button onClick={()=>finish(t("Сборка прервана","Collection stopped"))}>{t("Стоп","Stop")}</button>
  </div>
 </div>,document.body);
 return {job,start,finish,advance,error,overlay,reset:()=>fail("")};
}
type Props={engine:Engine;camera:Orbit;id:string;name:string;disabled:boolean;batch:ReturnType<typeof useCreationBatch>;
 base?:string;avatar?:Avatar;outfit:Job["outfit"];hasMage:boolean;canCollect:boolean;profiles:number[];ready:boolean;reason:string;hand?:number|null};
async function animations(base:string,avatar:Avatar,hand?:number|null){
 const {clips}=await request<{clips:{id:string;name:string}[]}>("meshMotion",{id:base});
 const stance=hand===7?"hand":hand===3?"2hs":"1hs";
 return Promise.all(["wait","walk","run","atk01"].map(async action=>{
  const entry=[stance,"1hs","hand"].map(k=>clips.find(c=>c.name.toLowerCase().startsWith(action+"_"+k+"_"))).find(Boolean);
  if(!entry)throw Error(action);
  const clip=await request<Record<string,unknown>>("meshMotion",{id:base,clip:entry.id,wing:avatar.wing,skirt:avatar.skirt});
  return {...clip,id:avatar.id,joints:[],weights:[]};
 }));
}
function message(key:string){
 const errors:Record<string,string>={
  clip:t("Выберите анимацию и дождитесь воспроизведения.","Choose a clip and wait for playback."),
  loading:t("Дождитесь загрузки модели.","Wait for the model to load."),
  cloth:t("Ошибка привязки ткани UIX.","Cannot bind UIX cloth."),
  duplicate:t("Модель уже добавлена.","Model already added."),
  limit:t("Максимум 32 модели.","Up to 32 models."),
  dimensions:t("Импортируйте размеры персонажей.","Import character dimensions."),
  material:t("Материал не поддерживается.","Unsupported material.")
 };
 return errors[key]??key;
}
export function Crowd({engine,camera,id,name,disabled,batch,base,avatar,outfit,hasMage,canCollect,profiles,ready,reason,hand}:Props){
 const [models,setModels]=useState(()=>status(engine).models);
 const [rows,show]=useState(last),[label,progress]=useState(""),[error,fail]=useState("");
 const [busy,lock]=useState(false);
 const active=useRef<AbortController|null>(null);
 useEffect(()=>()=>active.current?.abort(),[]);
 async function command(op:string,count=0,mixed=false,aspect=1,clips=""){
  engine.crowd_request(op,id,count,mixed,aspect,clips);
  for(let i=0;i<150;i++){
   await sleep(40);
   if(!engine.crowd_status())continue;
   const info=status(engine);
   if(info.error)throw Error(message(info.error));
   if(info.count!==count)throw Error(t("Тест прерван","Benchmark interrupted"));
   return info.models;
  }
  throw Error(t("Нет ответа от рендерера","Renderer timed out"));
 }
 async function change(op:"add"|"clear"){
  lock(true);fail("");
  try{
   setModels(await command(op));
   if(op==="add")names.set(id,name);else names.clear();
   last=[];show(last);
  }catch(e){fail(String(e))}finally{lock(false)}
 }
 async function collect(){
  if(!canCollect||busy)return;
  lock(true);
  try{
   await command("clear");last=[];names.clear();show([]);setModels([]);
   batch.start(profiles,outfit);
  }catch(e){fail(String(e))}finally{lock(false)}
 }
 const job=batch.job;
 useEffect(()=>{
  if(!job)return;
  if(reason){batch.finish(name+" · "+reason);return}
  if(!ready||disabled||!base||!avatar||outfit!==job.kind)return;
  let live=true;
  async function capture(skin:Avatar,model:string){
   try{
    const [first,...others]=await animations(model,skin,hand);
    if(!live)return;
    if(!engine.load_motion(JSON.stringify({...first,joints:skin.joints,weights:skin.weights,fabric:skin.fabric})))throw Error(message("clip"));
    for(let n=0;n<200;n++){
     await sleep(80);
     if(!live)return;
     if(engine.cloth_clip(skin.id)===""||![2,4,5].includes(engine.preview_status()))continue;
     try{
      const captured=await command("add",0,false,1,JSON.stringify(others));
      if(!live)return;
      names.set(id,name+" · "+(outfit==="mage"?t("маг","mage"):t("создание","creation")));
      setModels(captured);
      batch.advance(hasMage);
      return;
     }catch(e){if(status(engine).error!=="loading")throw e}
    }
    throw Error(message("loading"));
   }catch(e){if(live)batch.finish(name+" · "+outfit+" · "+String(e))}
  }
  void capture(avatar,base);
  return ()=>{live=false};
 },[job,ready,disabled,base,avatar,outfit,reason,hand]);
 async function run(profile=false){

  const canvas=document.querySelector<HTMLCanvasElement>("#viewport");
  if(!canvas||!canvas.width||!canvas.height||document.hidden||active.current)return;
  const {width,height}=canvas;
  resolution=width+" × "+height;
  const controller=new AbortController();
  active.current=controller;
  const saved={...camera.current};
  const abort=()=>controller.abort();
  const restore=()=>{
   engine.crowd_request("stop","",0,false,1,"");
   engine.orbit(saved.yaw,saved.pitch,saved.distance,saved.focus);
  };
  controller.signal.addEventListener("abort",restore,{once:true});
  document.addEventListener("visibilitychange",abort);
  window.addEventListener("resize",abort);
  function check(){
   if(controller.signal.aborted||canvas?.width!==width||canvas.height!==height||document.hidden)
    throw Error(t("Тест остановлен. Сохраняйте размер окна и видимость вкладки.","Stopped. Keep the tab visible and the window size fixed."));
  }
  async function wait(ms:number){
   const end=performance.now()+ms;
   do{await sleep(Math.min(200,Math.max(1,end-performance.now())));check()}while(performance.now()<end);
  }
  lock(true);fail("");last=[];show(last);
  try{
   engine.orbit(Math.PI,0.58,4,0);
   const series:{count:number;mixed:boolean;mode:Mode}[]=[];
   if(profile){
    for(const mixed of models.length>1?[false,true]:[false]){
     for(const mode of ["run","rigid","freeze","flat","hidden"] as const)series.push({count:128,mixed,mode});
    }
   }else{
    const counts=Array.from(new Set([1,8,16,models.length,32,64,128])).sort((a,b)=>a-b);
    for(const count of counts){
     const modes=count<models.length||models.length===1?[false]:count===16||count===64?[true,false]:[false,true];
     for(const mixed of modes)series.push({count,mixed,mode:"run"});
    }
   }
   for(const {count,mixed,mode} of series){
     check();
     const title=count+" · "+(mixed?t("Разные","Mixed"):t("Одинаковые","Identical"))+" "+modeName(mode);
     progress(title+" · "+t("Прогрев","Warm-up"));
     await command(mode,count,mixed,width/height);
     await wait(2000);
     engine.crowd_times();
     progress(title+" · "+t("Замер","Measuring"));
     await wait(5000);
     const frames=Array.from(engine.crowd_times());
     for(let n=0;frames.length<15&&n<8;n++){
      await wait(1000);
      frames.push(...engine.crowd_times());
     }
     last=[...last,summarize(count,mixed,mode,Float32Array.from(frames))];
     show(last);
   }
  }catch(e){fail(String(e))}
  finally{
   document.removeEventListener("visibilitychange",abort);
   window.removeEventListener("resize",abort);
   if(!controller.signal.aborted)restore();
   active.current=null;
   progress("");lock(false);
  }
 }
 return <details className="fps-panel" open={expanded} onToggle={e=>{expanded=e.currentTarget.open}}>
  <style>{css}</style>
  <summary>{t("Тест FPS","FPS test")} · {models.length}</summary>
  <small>{t("Собрать все варианты «Создания персонажа» с ожиданием, ходьбой, бегом и ударом. Кнопка заменяет текущий набор теста.","Collect all creation outfits with idle, walk, run and attack. This replaces the test list.")}</small>
  <button className="fps-collect" disabled={busy||!!job||!canCollect} onClick={collect}>{t("Собрать все комплекты","Collect all outfits")} · {profiles.length} {t("проф.","profiles")}</button>
  {!canCollect&&!job&&<small>{t("Сохраните комплект или сбросьте изменения перед сборкой.","Save or reset your outfit before collection.")}</small>}
  {batch.error&&<small role="alert">{batch.error}</small>}
  <small>{t("Одинаковые повторяют первую модель. Разные включают весь список по кругу. Можно добавить текущий клип вручную.","Identical groups repeat the first model. Mixed groups cycle through the entire list. Add the current clip manually if desired.")}</small>
  {!!models.length&&<ol>{models.map(m=><li key={m.id} data-id={m.id} title={m.clips.join(", ")}>{names.get(m.id)||m.id}{m.cloth?" · UIX":""} · {m.clips.length} {t("аним.","clips")} · {m.triangles} △ · {m.sections} {t("секц.","parts")}</li>)}</ol>}
  <div>
   <button disabled={busy||disabled||!id||models.length>=32} onClick={()=>change("add")}>{t("Добавить","Add")}</button>
   <button disabled={busy||!models.length||disabled} onClick={()=>run()}>{t("Замерить FPS","Measure FPS")}</button>
   <button disabled={busy||!models.length||disabled} onClick={()=>run(true)}>{t("Профиль 128","Profile 128")}</button>
   <button disabled={busy||!models.length} onClick={()=>{batch.reset();change("clear")}}>{t("Очистить","Clear")}</button>
  </div>
  {error&&<small role="alert">{error}</small>}
  {!!rows.length&&<>
   <small>{resolution} · {t("Прогрев 2 с, замер от 5 с. P95 — время кадра в мс, которое превышают 5 % кадров.","Warm-up 2 s, sample at least 5 s. P95 is the frame time in ms exceeded by 5% of frames.")}</small>
   <small>{t("Поза и этап обновления иерархий — среднее время на CPU в мс. «Без сим.» фиксирует ткань, пауза фиксирует всю позу. Скрытая группа продолжает двигаться.","Pose and hierarchy stage are CPU averages in ms. No sim locks cloth, frozen locks poses, hidden keeps animating.")}</small>
   <table><thead><tr><th>N</th><th>{t("Группа","Group")}</th><th>FPS</th><th>P95</th><th>{t("Поза","Pose")}</th><th title={t("Этап обновления иерархий","Hierarchy update stage")}>{t("Иер.","Hier.")}</th></tr></thead>
    <tbody>{rows.map(r=><tr key={r.count+"-"+r.mixed+r.mode} data-frames={r.frames} data-ms={r.ms}>
     <td>{r.count}</td><td>{r.mode==="run"?(r.mixed?t("Разные","Mixed"):t("Одинаковые","Identical")):((r.mixed?t("Разн.","Mix"):t("Один.","Same"))+" · "+modeName(r.mode))}</td>
     <td>{r.fps.toFixed(1)}</td><td>{r.p95.toFixed(1)}</td><td>{r.pose.toFixed(2)}</td><td>{r.prop.toFixed(2)}</td>
    </tr>)}</tbody></table>
  </>}
  {label&&createPortal(<div className="fps-run">
   <div role="status">{label} · {resolution} <button onClick={()=>active.current?.abort()}>{t("Стоп","Stop")}</button></div>
  </div>,document.body)}
 </details>
}
const css=`
.fps-panel{font-size:13px;line-height:1.45;border-bottom:1px solid #344157;padding-bottom:10px;flex:none}
.fps-panel summary{cursor:pointer;color:#9dccff;font-weight:600}
.fps-panel ol{padding-left:23px;font-size:12px;max-height:105px;overflow:auto}
.fps-panel small{display:block;margin:7px 0}
.fps-panel small[role=alert]{color:#ffbe81}
.fps-panel>div{display:flex;gap:6px;flex-wrap:wrap}
.fps-panel button{font-size:12px;padding:5px 8px}
.fps-panel table{width:100%;font-size:12px;font-variant-numeric:tabular-nums;text-align:right}
.fps-panel :is(th,td){padding:2px}
.fps-panel tr:nth-child(odd){background:#192636}
body:has(.fps-run) :is(.characters-view,.motion-panel,.model-save,.fit,.preview-status,.material-toggle,.model-switches){visibility:hidden}
.fps-run{position:fixed;inset:0;z-index:9999;display:flex;align-items:flex-start;justify-content:center}
.fps-run>div{padding:6px 12px;background:#101824;color:#cce2ff;font-size:13px;border-radius:0 0 8px 8px}
.fps-run button{color:white;background:#213954;border:1px solid #597fa5;border-radius:4px;margin-left:12px;padding:4px 12px;cursor:pointer}
`;
