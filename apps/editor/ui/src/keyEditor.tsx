import {DataBrowser} from "./dataBrowser";
import {angles,rotation,moveKey,turnKey,rangeEdit} from "./motionKeys";
import {useEffect,useRef,useState} from "react";
import {request} from "./sources";
type Track={bone:string;parent:number;t:number[];p:number[][];q:number[][]};
type Marker=[number,string,number];
type Notify={kind:string;effect:string|null;bone:string|null;tag:string|null;attach:boolean|null;scale:number|null;drawScale:number|null;offset:(number|null)[];rotation:(number|null)[];issue:string|null};
type Source={digest:string;tracks:Track[];events:Marker[];notifications:Record<number,Notify>};
type Patch={tracks:Record<number,Track>;events:Marker[]};

const t=(ru:string,eng:string)=>document.documentElement.lang==="en"?eng:ru;
export function KeyEditor({sounds,copied,rig,id,clip,frames,frame,seek,apply,close,pickBone,playing,play,name}:{sounds:import("./api").Sound[];copied:(entry:{id:string;name:string})=>void;rig:React.RefObject<import("./jointOverlay").RigControl>;name:string;playing:boolean;play:(v:boolean)=>void;pickBone:(n:number)=>void;id:string;clip:string;frames:number;frame:number;seek:(f:number)=>void;apply:(c:unknown,saved:boolean)=>void;close:(saved:boolean)=>void}){

 const [src,load]=useState<Source>(),[history,store]=useState<Patch[]>([]),[pos,at]=useState(0);
 const [effect,openEffect]=useState<string>();
 const [bone,select]=useState(0),[error,fail]=useState(""),[busy,lock]=useState(false);
 const patch=history[pos];
 const [auto,setAuto]=useState(false);
 const [turn,setTurn]=useState<{track:Track;degrees:number;axis:number}>();
 const active=useRef<{axis:number;x:number;y:number;angle:number;total:number;start:Track;frame:number;bone:number} | null>(null);
 useEffect(()=>{
   rig.current.pick=i=>{if(src?.tracks[i]&&!busy&&!active.current){go(frame);choose(i)}};
   return ()=>{delete rig.current.pick}
 });
 const original=patch?.tracks[bone]??src?.tracks[bone];
 const track=turn?.track??original;
 const preview=useRef<Promise<void>|null>(null);
 const latest=useRef<Patch|null>(null);
 function showTurn(v:Track){
  latest.current={...patch,tracks:{...patch.tracks,[bone]:v}};
  if(preview.current)return;
  const pump=async()=>{
   while(latest.current){
    const next=latest.current;latest.current=null;
    const token=active.current;
    try{
     const result=await request("meshMotion",{id,clip,digest:src?.digest,patch:next});
     if(token&&token===active.current)apply(result,false);
    }catch(e){if(token&&token===active.current)fail(String(e))}
   }
  };
  preview.current=pump().finally(()=>preview.current=null);
 }
 function stopTurn(commit:boolean){
   const g=active.current;
   if(!g)return;
   active.current=null;latest.current=null;setTurn(undefined);
   if(commit&&g.bone===bone&&g.frame===frame&&Math.abs(g.total)>0.001){
    const v=turnKey(g.start,g.frame,frames,g.axis,g.total,auto);
    change({...patch,tracks:{...patch.tracks,[bone]:v}})
   }else restore(n=>n+1);
 }
 const [refresh,restore]=useState(0);
 useEffect(()=>()=>{active.current=null;latest.current=null},[]);

 useEffect(()=>{
  
  request<Source>("meshMotion",{id,clip,editing:true}).then(s=>{load(s);pickBone(0);store([{tracks:{},events:s.events}])}).catch(e=>fail(String(e)));
 },[id,clip]);
 function change(next:Patch){if(busy)return;play(false);store([...history.slice(0,pos+1),next]);at(pos+1);fail("")}
 function edit(fn:(v:Track)=>void){
  const v=structuredClone(track!);fn(v);change({...patch,tracks:{...patch.tracks,[bone]:v}})
 }
 function events(fn:(v:Marker[])=>void){const v=structuredClone(patch.events);fn(v);change({...patch,events:v})}
 async function submit(commit:boolean,copyName?:string){
  play(false);lock(true);fail("");
  try{
   const c=await request("meshMotion",{id,clip,digest:src?.digest,patch,commit,copyName,previewEffects:commit&&!copyName});if(copyName){copied(c as {id:string;name:string});return}
   apply(c,commit);if(commit)close(true);
  }catch(e){fail(String(e))}finally{lock(false)}
 }
 const k=track?.t.findIndex(v=>Math.abs(v-frame)<0.0001)??-1;
 const empty=track?.q.length===1&&track.q[0].every(x=>x===0);
 const number=(value:number,title:string,set:(n:number)=>void)=><input style={{width:86}} type="number" step="any" title={title} defaultValue={value} key={title+value} onBlur={e=>{const n=e.target.valueAsNumber;if(Number.isFinite(n)&&n!==value)set(n);else e.target.value=String(value)}}/>;
 function cancel(){if(!busy&&(!pos||confirm(t("Отменить изменения клипа?","Discard clip changes?"))))close(false)}
 const [query,search]=useState(""),[zoom,scale]=useState(1),[solo,filter]=useState(false);
 const [fold,toggle]=useState<number[]>([]),[marker,mark]=useState(-1);
 const last=Math.max(1,frames-1);
 const drag=useRef<{b:number;i:number;x:number;y:number}|undefined>(undefined);
 function go(f:number){play(false);seek(Math.max(0,Math.min(frames-1,Math.round(f))))}
 function choose(i:number){select(i);pickBone(i);mark(-1)}
 useEffect(()=>{
 if(!patch||busy)return;
 let live=true;
 const timer=setTimeout(()=>request("meshMotion",{id,clip,digest:src?.digest,patch}).then(c=>{if(live&&!active.current)apply(c,false)}).catch(e=>{if(live)fail(String(e))}),130);
 return ()=>{live=false;clearTimeout(timer)}
 },[patch,busy,refresh]);
 useEffect(()=>{
 if(!pos)return;
 function warn(e:BeforeUnloadEvent){e.preventDefault();e.returnValue=true}
 window.addEventListener("beforeunload",warn);return ()=>window.removeEventListener("beforeunload",warn)
 },[pos])
 const ancestors=(i:number)=>{const path:number[]=[];while(i>0){i=src!.tracks[i].parent;path.push(i)}return path};
 const ids=src?.tracks.map((_,i)=>i).filter(i=>src.tracks[i].bone.toLowerCase().includes(query.toLowerCase())&&(query||!ancestors(i).some(p=>fold.includes(p))))??[];
 const children=new Set(src?.tracks.slice(1).map(t=>t.parent));
 const pct=(v:number)=>v/last*100+"%";
 function time(e:React.PointerEvent<HTMLElement>){const r=e.currentTarget.getBoundingClientRect();return Math.max(0,Math.min(frames-1,Math.round((e.clientX-r.left)/r.width*last)))}
 const [group,setGroup]=useState<number[]>([]);
 const [lo,startAt]=useState(1),[hi,endAt]=useState(Math.min(5,frames-1));
 function batch(delta:number|null){
 if(!src||!group.length)return;
 const tracks={...patch.tracks};
 try{
 for(const b of group){
 const v=tracks[b]??src.tracks[b];
 if(!v.t.some(f=>f>=lo&&f<hi+1))continue;
 tracks[b]=rangeEdit(v,lo,hi,delta,frames)
 }
 change({...patch,tracks});
 if(delta){startAt(lo+delta);endAt(hi+delta);go(lo+delta)}
 }catch{fail(t("Выберите диапазон в пределах клипа после первого кадра","Choose a range after frame one within this clip"))}
 }
 const options=useMemo(()=>sounds.map(x=><option key={x.id} value={x.id}>{x.name}</option>),[sounds]);
 const [sound,setSound]=useState("");
 const [fx,setFx]=useState("");
 const [audible,enableAudio]=useState(false);
 const prior=useRef(-1),voices=useRef(new Set<HTMLAudioElement>());
 function listen(id:string){
 const asset=sounds.find(x=>x.id===id);if(!asset)return;
 const audio=new Audio("/assets/audio/"+encodeURIComponent(id));
 audio.volume=Math.min(1,Math.max(0,asset.settings.volume));
 audio.playbackRate=Math.min(4,Math.max(.25,asset.settings.pitch));
 audio.preservesPitch=false;
 const active=voices.current;
 active.add(audio);audio.onended=()=>active.delete(audio);
 audio.play().catch(()=>{if(active.delete(audio))fail(t("Ошибка звука","Audio error"))})
 }
 useEffect(()=>()=>{voices.current.forEach(x=>x.pause());voices.current.clear()},[playing,audible]);
 useEffect(()=>{
 const from=prior.current;prior.current=playing?frame:-1;
 if(!playing||!audible||!patch)return;
 for(const [time,n,r] of patch.events){
 const f=Math.min(frames-1,Math.floor(time*frames+1e-5));
 if(!r&&n.startsWith("@sound/")&&(from<0?f===frame:from>frame?f>from||f<=frame:f>from&&f<=frame))listen(n.slice(7))
 }
 },[frame,playing,audible]);
 function isEffect(r:number){return ["Effect","DestroyEffect"].includes(src?.notifications?.[r]?.kind??"")}
 function cue(r:number,n:string){
 const entry=src?.notifications?.[r];
 if(!entry)return <span style={{flex:1}}>{n} #{r}</span>;
 const title=[entry.kind+" #"+r,entry.effect,entry.bone,entry.tag,entry.issue,
 ...Object.entries({offset:entry.offset,rotation:entry.rotation,attach:entry.attach,scale:entry.scale,drawScale:entry.drawScale}).filter(([,v])=>v!=null&&(!Array.isArray(v)||v.some(x=>x!=null))).map(([k,v])=>k+" = "+String(v))].filter(Boolean).join("\n");
 const text=entry.effect??(entry.kind+(entry.tag?" · "+entry.tag:""));
 return entry.effect?<button style={{overflow:"hidden",flex:1,color:"#74e1cf",textOverflow:"ellipsis",whiteSpace:"nowrap"}} title={title} onClick={()=>{play(false);openEffect(entry.effect!)}}>{text}</button>:<span style={{overflow:"hidden",flex:1}} title={title}>{text}</span>
 }
 function lane(n:string,r:number){return r?isEffect(r)?-3:-1:n.startsWith("@sound/")?-2:n.startsWith("@fx/")?-3:-1}
 function label(b:number){return b===-2?t("Звуки","Sounds"):b===-3?t("Эффекты","Effects"):t("События","Events")}
 function addCue(n:string){play(false);mark(patch.events.length);events(v=>v.push([frame/frames,n,0]))}
 function row(b:number,keys:number[],indices:number[]=[]){
 return <div className="kr" key={b} data-active={b===bone}>
 <div className="label">{b>=0&&<input type="checkbox" title={t("Групповое редактирование","Edit group")} checked={group.includes(b)} onChange={()=>setGroup(group.includes(b)?group.filter(x=>x!==b):[...group,b])}/>}<button title={b<0?label(b):src!.tracks[b].bone} onClick={()=>{if(b>=0)choose(b);else mark(indices[0]??-1)}}>{b<0?label(b)+" · "+keys.length:src!.tracks[b].bone}</button></div>
 <div className="lane" data-event={b<0} title={t("Выберите кадр или перетащите ромб","Select frame or drag diamond")}
 onPointerDown={e=>{
 const f=time(e),i=keys.findIndex(x=>Math.round(x)===f);
 if(b>=0)choose(b);else mark(indices[i]??-1);
 go(f);drag.current={b,i,x:e.clientX,y:e.clientY};e.currentTarget.setPointerCapture(e.pointerId)
 }}
 onPointerMove={e=>{if(e.currentTarget.hasPointerCapture(e.pointerId))go(time(e))}}
 onPointerUp={e=>{
 const start=drag.current;drag.current=undefined;if(!start||start.b!==b||Math.abs(e.clientX-start.x)<4)return;
 const dest=time(e),i=start.i;go(dest);
 if(i<0)return;
 if(b<0){events(v=>v[indices[i]][0]=dest/frames);return}
 if(!i||dest===0){fail(t("Первый ключ закреплён","First key is locked"));return}
 edit(v=>{
 moveKey(v,i,dest)
 })
 }}>
 {group.includes(b)&&<span style={{background:"#fbb84942",height:"100%",left:pct(lo),width:pct(Math.max(0,hi-lo))}}/>}<Diamonds keys={keys} last={last}/><em style={{left:pct(frame)}}/></div></div>
 }

 const step=Math.max(1,Math.ceil(frames/(12*zoom)));
 return createPortal(<div className="keyspace">
 <style>{styles}</style><section className="rotation-layer">
 {original&&!empty&&!playing&&!busy&&(auto||k>=0)&&<svg ref={el=>{rig.current.dial=el}} width="188" height="188" className="turn-rings"
 onPointerDown={e=>e.stopPropagation()}
 onPointerMove={e=>{
   const g=active.current;if(!g||!e.currentTarget.hasPointerCapture(e.pointerId))return;
   const next=Math.atan2(e.clientY-g.y,e.clientX-g.x);
   g.total+=Math.atan2(Math.sin(next-g.angle),Math.cos(next-g.angle));
   g.angle=next;
   const v=turnKey(g.start,g.frame,frames,g.axis,g.total,auto);
   setTurn({track:v,axis:g.axis,degrees:g.total*180/Math.PI});showTurn(v)
 }}
 onPointerUp={()=>stopTurn(true)} onPointerCancel={()=>stopTurn(false)} onLostPointerCapture={()=>stopTurn(false)}>
 {["#ff7378","#67ef94","#62aeff"].map((color,i)=>{
 const radius=46+i*16;
 return <g key={i}>
 <circle cx="94" cy="94" r={radius} fill="none" stroke="#081221" strokeWidth="5"/>
 <circle cx="94" cy="94" r={radius} fill="none" stroke={color} strokeWidth={turn?.axis===i?5:2.5}/>
 <circle cx="94" cy="94" r={radius} fill="none" stroke="transparent" strokeWidth="14" style={{pointerEvents:"stroke",cursor:"grab"}}
 onPointerDown={e=>{
  if(active.current||e.button!==0||!e.isPrimary)return;
  const svg=e.currentTarget.ownerSVGElement!,rect=svg.getBoundingClientRect(),x=rect.left+94,y=rect.top+94;
  svg.setPointerCapture(e.pointerId);go(frame);
  active.current={axis:i,x,y,angle:Math.atan2(e.clientY-y,e.clientX-x),total:0,start:original,frame,bone}
 }}>
 <title>{t("Вращать вокруг локальной оси ","Rotate around local axis ")+"XYZ"[i]}</title></circle>
 <text x={94+radius} y="99" fill={color} stroke="#101721" strokeWidth="3" paintOrder="stroke" textAnchor="middle" fontWeight="bold">{"XYZ"[i]}</text>
 </g>})}
 </svg>}
 {turn&&<output>{"XYZ"[turn.axis]}  {turn.degrees.toFixed(1)}°</output>}
 </section>
 <header><button onClick={cancel}>← {t("К модели","Model")}</button>
 <strong>{t("Анимация","Animation")} / {name}{pos?" *":""}</strong>
 {error&&<span role="alert">{error}</span>}
 <button title={t("Отменить","Undo")} disabled={!pos||busy} onClick={()=>{at(pos-1);fail("")}}>↶</button>
 <button title={t("Повторить","Redo")} disabled={pos===history.length-1||busy} onClick={()=>{at(pos+1);fail("")}}>↷</button>
 <button title={t("Создавать ключ при повороте на свободном кадре","Insert a key on an empty frame when rotating")} aria-pressed={auto} onClick={()=>setAuto(!auto)}>{auto?"● ":"○ "}{t("Автоключ","Auto key")}</button>
 <button disabled={!patch||busy} onClick={()=>{const n=prompt(t("Имя копии с текущими правками","Copy current draft as"),name+"_copy")?.trim();if(n)submit(true,n)}}>{t("Создать копию","Save copy")}</button>
 <button className="save" disabled={!pos||busy} onClick={()=>submit(true)}>{t("Сохранить","Save")}</button></header>
 <aside><h3>{t("Скелет","Skeleton")}</h3>
 <input placeholder={t("Поиск кости…","Find bone…")} value={query} onChange={e=>search(e.target.value)}/>
 {ids.map(i=><div key={i} className="branch" data-active={i===bone} style={{paddingLeft:Math.min(68,ancestors(i).length*10)}}>
 {children.has(i)?<button title={t("Свернуть или раскрыть","Toggle branch")} onClick={()=>toggle(fold.includes(i)?fold.filter(x=>x!==i):[...fold,i])}>{fold.includes(i)?"›":"⌄"}</button>:<span style={{width:26}}/>}
 <button title={src!.tracks[i].bone} onClick={()=>choose(i)}>{src!.tracks[i].bone}</button></div>)}</aside>
 <article><h3>{t("Инспектор","Inspector")}</h3>
 {track&&<>
 <strong>{track.bone}</strong>
 <p>{t("Кадр","Frame")} {frame+1} / {frames}</p>
 {empty?t("Исходная поза","Bind pose"):k<0?<button onClick={()=>edit(v=>{
 const i=v.t.filter(f=>f<frame).length;v.t.splice(i,0,frame);v.q.splice(i,0,[...v.q[i-1]]);if(v.p.length>1)v.p.splice(i,0,[...v.p[i-1]])
 })}>{t("Копировать предыдущий ключ","Copy previous key")}</button>:<>
 {(["q","p"] as const).map(field=><div key={field}><h4>{field==="q"?t("Вращение, °","Rotation, °"):t("Позиция","Position")}</h4>
 <div className="axes">{(field==="q"?angles(track.q[k]):track.p[k%track.p.length]).map((v,j)=><label key={j}>{"XYZ"[j]}
 {number(+v.toFixed(4),field+"XYZ"[j],n=>edit(a=>{
 if(field==="q"){const values=angles(a.q[k]);values[j]=n;a.q[k]=rotation(values)}
 else {if(a.p.length===1)a.p=a.t.map(()=>[...a.p[0]]);a.p[k][j]=n}
 }))}</label>)}</div></div>)}
 <button disabled={!k} onClick={()=>edit(v=>{v.t.splice(k,1);v.q.splice(k,1);if(v.p.length>1)v.p.splice(k,1)})}>{t("Удалить ключ","Delete key")}</button></>}
<h4>{label(-2)}</h4>
 <select style={{maxWidth:"100%"}} value={sound} title={t("Звук из библиотеки","Library sound")} onChange={e=>setSound(e.target.value)}>
 <option value="">{t("Выбрать звук","Choose sound")}</option>{options}</select>
 <div><button disabled={!sound} title={t("Прослушать","Listen")} onClick={()=>listen(sound)}>▶</button>
 <button disabled={!sound} onClick={()=>addCue("@sound/"+sound)}>＋ {t("Звук","Sound")}</button>
 <button aria-pressed={audible} title={t("Звук при воспроизведении","Play audio cues")} onClick={()=>enableAudio(!audible)}>{audible?t("Звук вкл.","Audio on"):t("Звук выкл.","Audio off")}</button></div>
 <h4>{t("Метка эффекта","Effect marker")}</h4>
 <input placeholder={t("Имя эффекта","Effect name")} value={fx} onChange={e=>setFx(e.target.value)}/>
 <button disabled={!fx.trim()} onClick={()=>addCue("@fx/"+fx.trim())}>＋ {t("Метка","Marker")}</button>
  {effect&&<DataBrowser effect={effect} close={()=>openEffect(undefined)}/>}
  <h4>{t("События","Events")}</h4>
 {patch.events.map(([time,n,r],i)=><div key={i} data-active={i===marker} className="event">
 <button title={t("К событию","Go to event")} onClick={()=>{mark(i);go(time*frames)}}>▶</button>
 {number(+(1+time*frames).toFixed(4),t("Кадр события","Event frame"),n=>events(v=>v[i][0]=(n-1)/frames))}
 {r?cue(r,n):lane(n,r)===-2?<button style={{overflow:"hidden",flex:1}} title={t("Прослушать","Listen")} onClick={()=>listen(n.slice(7))}>♫ {sounds.find(s=>s.id===n.slice(7))?.name??"?"}</button>:lane(n,r)===-3?<input key={n} title={label(-3)} defaultValue={n.slice(4)} onBlur={e=>{const m="@fx/"+e.target.value.trim();if(m!==n)events(v=>v[i][1]=m)}}/>:<input title={t("Имя события","Event name")+" #"+r} key={n} defaultValue={n} onBlur={e=>{const next=e.target.value;if(next!==n)events(v=>v[i][1]=next)}}/>}
 <button title={t("Удалить","Delete")} onClick={()=>events(v=>v.splice(i,1))}>×</button></div>)}
 <p>{t("Изменения затронут все модели с этим клипом.","Changes affect all models sharing this clip.")}</p></>}</article>
 <footer>{group.length>0&&<div className="tools range">
 <b>{t("Дорожек","Tracks")} · {group.length}</b>
 {t("Кадры","Frames")} {number(lo+1,t("От","From"),n=>startAt(Math.round(n)-1))} — {number(hi+1,t("До","To"),n=>endAt(Math.round(n)-1))}
 <button title={t("Сдвинуть влево","Shift left")} onClick={()=>batch(-1)}>←</button>
 <button title={t("Сдвинуть вправо","Shift right")} onClick={()=>batch(1)}>→</button>
 <button onClick={()=>batch(null)}>{t("Удалить ключи","Delete keys")}</button>
 <button onClick={()=>setGroup([])}>{t("Снять выделение","Clear selection")}</button>
 </div>}<div className="tools">
 <button title={t("Назад","Previous")} onClick={()=>go(frame-1)}>◀</button>
 <button title={t("Пуск / пауза","Play / pause")} onClick={()=>play(!playing)}>{playing?"Ⅱ":"▶"}</button>
 <button title={t("Вперёд","Next")} onClick={()=>go(frame+1)}>▶│</button>
 <strong>{frame+1} / {frames}</strong>
 <button disabled={!patch} onClick={()=>{play(false);mark(patch.events.length);events(v=>v.push([frame/frames,"Event",0]))}}>＋ {t("Событие","Event")}</button>
 <button onClick={()=>filter(!solo)}>{solo?t("Все дорожки","All tracks"):t("Только выбранная","Selected only")}</button>
 <button title={t("Уменьшить","Zoom out")} onClick={()=>scale(Math.max(1,zoom/2))}>−</button>{zoom}×
 <button title={t("Увеличить","Zoom in")} onClick={()=>scale(Math.min(32,zoom*2))}>＋</button></div>
 <div className="scroll"><div style={{width:zoom*100+"%"}}>
 <div className="kr ruler"><button>{t("Дорожки","Tracks")}</button><div className="lane" onPointerDown={e=>{go(time(e));e.currentTarget.setPointerCapture(e.pointerId)}} onPointerMove={e=>{if(e.currentTarget.hasPointerCapture(e.pointerId))go(time(e))}}>
 {Array.from({length:Math.ceil(frames/step)},(_,i)=><span key={i} style={{left:pct(i*step)}}>{1+i*step}</span>)}<em style={{left:pct(frame)}}/></div></div>
 {patch&&[-1,-2,-3].map(b=>{const ids=patch.events.flatMap(([,n,r],i)=>lane(n,r)===b?[i]:[]);return row(b,ids.map(i=>Math.min(last,patch.events[i][0]*frames)),ids)})}
 {src&&(solo?[bone]:[bone,...ids.filter(i=>i!==bone)]).map(i=>row(i,(patch.tracks[i]??src.tracks[i]).t))}
 </div></div></footer>
 </div>,document.body)
}
import {createPortal} from "react-dom";
import {memo,useMemo} from "react";
const Diamonds=memo(function Diamonds({keys,last}:{keys:number[];last:number}){
 return <>{keys.map((f,i)=><i key={i} style={{left:100*f/last+"%"}}/>)}</>
})
const styles=`
.keyspace .rotation-layer{grid-area:2/2;pointer-events:none;position:relative;overflow:hidden;background:none;border:0}.rotation-layer .turn-rings{width:188px;height:188px;position:absolute;top:0;left:0;visibility:hidden;pointer-events:none;touch-action:none}.rotation-layer output{position:absolute;bottom:14px;left:50%;background:#101823;padding:6px;color:white}.keyspace button[aria-pressed=true]{background:#763143;color:white}
body:has(.keyspace){--kl:clamp(180px,17vw,285px);--ki:clamp(255px,20vw,345px);--kt:clamp(195px,32vh,415px)}
body:has(.keyspace) .surface{position:fixed!important;inset:48px var(--ki) var(--kt) var(--kl);z-index:9990;background:#111b2a;width:auto!important;height:auto!important}
body:has(.keyspace) .surface :is(.motion-panel,.model-save){display:none!important}
.keyspace{position:fixed;inset:0;pointer-events:none;display:grid;grid-template-columns:var(--kl) 1fr var(--ki);grid-template-rows:48px 1fr var(--kt);z-index:9991;color:#dbe7fa;font:14px "Segoe UI",sans-serif}
.keyspace>*{pointer-events:auto;background:#111a29;border:1px solid #2a3a50;min-height:0;min-width:0}
.keyspace header,.keyspace .tools,.keyspace .branch,.keyspace .event,.keyspace .axes{display:flex;align-items:center;gap:5px}
.keyspace header,.keyspace footer{grid-column:1/-1}
.keyspace header,.keyspace .tools{padding:7px 12px;gap:10px}
.keyspace strong{margin-right:auto;color:#42e6ce}
.keyspace button,.keyspace input{background:#202e41;border:1px solid #35475d;border-radius:5px;padding:5px 8px;color:inherit;font:inherit;min-width:0}
.keyspace input{background:#091323;width:100%!important}
.keyspace button:hover,.keyspace [data-active=true]{background:#164441;color:#50ebcd}
.keyspace button:disabled{opacity:.45}
.keyspace .save{background:#30e4c6;color:#09292a;font-weight:bold}
.keyspace aside,.keyspace article{overflow:auto;padding:12px}
.keyspace article{grid-column:3}
.keyspace .tools{height:46px;flex:none}.keyspace footer{height:auto;align-items:stretch;grid-row:3;display:flex;flex-direction:column}
.keyspace h3,.keyspace h4{padding-bottom:10px;border-bottom:1px solid #314055;margin:5px 0 12px}
.keyspace h4{margin-top:20px}
.keyspace p{color:#a8bbd3}
.keyspace .axes{margin-bottom:10px}
.keyspace label{min-width:0;color:#9bced6}
.keyspace .event{padding:4px}
.keyspace .event input:first-of-type{max-width:65px}
.keyspace .branch{gap:0}
.keyspace .branch button{border:0;background:none;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
.keyspace .branch button:first-child{flex:0 0 26px}
.keyspace .scroll{overflow:auto;flex:1;background:#0c1320}
.keyspace .kr{display:grid;grid-template-columns:var(--kl) 1fr;height:29px;border-bottom:1px solid #223043}
.keyspace .kr button{position:sticky;left:0;z-index:1;text-align:left;padding:3px 10px;border:none;border-radius:0;background:#172436;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.keyspace .label{display:flex;background:#172436;position:sticky;left:0;z-index:1;padding-left:6px}.keyspace .label input{width:15px!important;accent-color:#32edca}.keyspace .range input{width:65px!important}.keyspace .tools{overflow:auto;white-space:nowrap}.keyspace .lane{position:relative;margin:0 18px;cursor:crosshair;touch-action:none}
.keyspace .lane>*{position:absolute;top:50%;transform:translate(-50%,-50%);pointer-events:none}
.keyspace .lane i{width:8px;height:8px;background:#7e94ab;transform:translate(-50%,-50%) rotate(45deg)}
.keyspace [data-active=true] i{background:#3cebd2}
.keyspace .lane[data-event=true] i,.keyspace em{background:#ffbe59}
.keyspace em{width:2px;height:100%}
.keyspace .ruler{position:sticky;top:0;z-index:2;background:#1d2b40;user-select:none}
.keyspace [role=alert]{color:#ff9381}
`