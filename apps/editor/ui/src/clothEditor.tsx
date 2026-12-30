import {useEffect,useState} from "react";
import {RotateCcw,Wind,X} from "lucide-react";
import type {Engine} from "./surface";
import type {Orbit} from "./jointOverlay";
import {ClothOverlay,type View} from "./clothOverlay";
const t=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
export type Sheet={
 hemSource?:string|null;
 points:number[][];faces:number[][];anchors:number[];links:number[][];body:number[][];zones?:string[][];
 profile:{sensitivity:number[][];responses:number[];scale:number;caps:[boolean,boolean][];cues:Record<string,{frame:number;force:number[];use_force:boolean;stiffness:number;terrain:boolean;height:number}[]>};
};
type Props={name:string;id:string;sheet:Sheet;camera:Orbit;engine:Engine;
 close:()=>void;wire:(v:boolean)=>void};
const labels:Record<string,[string,string]>={
 model:["Модель","Model"],mesh:["Физическая сетка","Simulation mesh"],render:["Сетка отображения","Render mesh"],
 springs:["Связи","Springs"],contacts:["Коллизии","Collisions"],force:["Сила","Force"],stress:["Натяжение","Strain"],
};
const label=(key:string)=>labels[key]?t(...labels[key]):key;
function zoneName(pair:string[]|undefined,a:number,b:number){
 if(!pair)return a+" → "+b;
 const [start,end]=pair.map(s=>s.replace(/^bip01_/,""));
 const right=start.startsWith("r"),side=(ruR:string,ruL:string,en:string)=>t(right?ruR:ruL,(right?"Right ":"Left ")+en);
 if(start==="pelvis"&&end==="neck")return t("Туловище","Torso");
 if(start.endsWith("_thigh")&&end.endsWith("_thigh"))return t("Таз","Hips");
 if(start.endsWith("_thigh")&&end.endsWith("_calf"))return side("Правое бедро","Левое бедро","thigh");
 if(start.endsWith("_calf")&&end.endsWith("_foot"))return side("Правая голень","Левая голень","shin");
 if(start.endsWith("_upperarm")&&end.endsWith("_forearm"))return side("Правое плечо","Левое плечо","upper arm");
 if(/^[rl]b_skirt_bone\d+$/.test(start))return side("Юбка сзади справа","Юбка сзади слева","rear skirt")+" · "+start.slice(-2)+"–"+end.slice(-2);
 return start+" → "+end;
}
type CueSource={kind:"spelling"|"motion"|"idle";key:string};
function UixInfo({sheet,clip,tab,source}:{sheet:Sheet;clip:string;tab:string;source:string}){
 const binding:CueSource|undefined=source?JSON.parse(source):undefined;
 const cues=sheet.profile.cues[binding?.key??clip]??[];
 const origin=binding?.kind==="spelling"?t("Вариант имени в UIX","Alternate UIX spelling"):
  binding?.kind==="motion"?t("Похожее движение","Similar motion"):t("Резервная стойка","Idle fallback");
 const pins=new Set(sheet.anchors);
 const arrows=sheet.profile.responses.filter(v=>v>0).length;
 const fmt=(v:number)=>String(+v.toFixed(3));
 return <section className="ce-uix">
 {tab==="physics"&&<>
 <div className="ce-stat"><span>{t("Направленные связи","Directed springs")}</span><b>{arrows}</b></div>
 <div className="ce-stat"><span>{t("Крепления UIX","UIX pins")}</span><b>{pins.size}</b></div>
 {sheet.hemSource&&<p className="ce-origin">{t("Связи подола восстановлены по сетке","Hem links recovered from")} · <b>{sheet.hemSource}</b></p>}
 <strong>{t("Команды анимации","Animation cues")}</strong>
 {clip&&cues.length>0&&<p className="ce-origin">{binding?origin:t("Команда клипа","Clip cue")} · <b>{binding?.key??clip}</b></p>}
 {cues.length===0&&<p>{clip?t("У плаща нет подходящей команды UIX. Действует стандартная сила редактора.","No matching UIX cue on this cloak. Using the editor default force."):t("Выберите анимацию.","Choose an animation.")}</p>}
 {cues.map((v,i)=><div className="ce-cue" key={i}>
 <small>{v.frame<0?t("С начала клипа","From the start"):t("Кадр ","Frame ")+fmt(v.frame)}</small>
 <div className="ce-stat"><span>{t("Сила X, Y, Z","Force X, Y, Z")}</span><b>{v.use_force?v.force.map(fmt).join("  /  "):t("Выключена","Off")}</b></div>
 <div className="ce-stat"><span>{t("Жёсткость","Stiffness")}</span><b>{fmt(v.stiffness)}</b></div>
 <div className="ce-stat"><span>{t("Контакт с землёй","Ground contact")}</span><b>{v.terrain?"Z = "+fmt(v.height):t("Нет","Off")}</b></div>
 </div>)}
 <small className="ce-help">{t("Сила показана в координатах клиента. Отрицательное Z тянет ткань вниз. Чем выше жёсткость, тем точнее сохраняется длина связей.","Force uses client axes. Negative Z pulls down. Greater stiffness keeps spring lengths closer to their rest values.")}</small>
 </>}
 {tab==="points"&&<>
 <div className="ce-stat"><span>{t("Крепления","Pins")}</span><b>{pins.size}</b></div>
 <div className="ce-stat"><span>{t("Свободные точки","Free points")}</span><b>{sheet.points.length-pins.size}</b></div>
 <small>{t("Оранжевые точки закреплены на плечах. Остальные двигаются под действием сил и связей сетки.","Orange points follow the shoulders. Other points respond to forces and springs.")}</small>
 </>}
 {tab==="body"&&<>
 <small>{t("Исходные радиусы без подгонки под броню. Для цилиндров указаны закруглённые торцы.","Original radii without outfit fitting. Rounded cylinder ends are listed below.")}</small>
 {sheet.body.map(([a,b,r],i)=>{
 const [front,back]=sheet.profile.caps[i];
 const kind=a===b?t("Сфера","Sphere"):t("Цилиндр","Cylinder")+" · "+(front&&back?t("оба торца","both ends"):front?t("торец A","end A"):back?t("торец B","end B"):t("открытый","open"));
 return <div className="ce-cue" key={i}><div className="ce-stat"><span>#{i+1} · {zoneName(sheet.zones?.[i],a,b)}</span><b>R {fmt(r/sheet.profile.scale)}</b></div><small>{kind} · {a===b?a:a+" → "+b}</small></div>
 })}
 </>}
 </section>
}
export function ClothEditor({name,id,sheet,camera,engine,close,wire}:Props){
 const [explain,showHints]=useState(true);
 const [tab,panel]=useState("physics"),[view,see]=useState<View>("model");
 const [clip,current]=useState(""),[source,setSource]=useState("");
 const overlay=view!=="model"&&view!=="render";
 useEffect(()=>{
  const read=()=>{
   current(engine.cloth_clip(id).toLowerCase());
   setSource(engine.cloth_source(id));
  };
  read();
  const interval=setInterval(read,180);
  return ()=>clearInterval(interval)
 },[engine,id]);
 useEffect(()=>{
  engine.cloth_control(id,overlay,false);
  return ()=>engine.cloth_control("",false,false)
 },[engine,id,overlay]);
 useEffect(()=>{wire(view==="render");return ()=>wire(false)},[view,wire]);
 return <>
 <style>{css}</style>
 {overlay&&<ClothOverlay {...{id,sheet,engine,camera,view}}/>}
 <aside className="wi-pack ce" data-explain={explain}>
 <header><Wind size={19}/><strong>{t("Ткань · UIX","Cloth · UIX")}</strong><button className="ce-hints" aria-pressed={explain} onClick={()=>showHints(v=>!v)}>{t("Подсказки","Hints")}</button><button onClick={close} aria-label={t("Закрыть","Close")} title={t("Закрыть","Close")}><X size={15}/></button></header>
 <section className="ce-top">
 <div className="ce-name" title={name}>{name.split(".").at(-1)}</div>
 <small>{t("Точки","Points")} {sheet.points.length} · {t("Крепления","Pins")} {sheet.anchors.length} · {t("Коллизии","Contacts")} {sheet.body.length}</small>
 <div className="ce-row">
 <button title={t("Перезапустить ткань","Restart cloth")} onClick={()=>engine.cloth_control(id,overlay,true)}><RotateCcw size={14}/></button>
 <select aria-label={t("Отображение","Display")} value={view} onChange={e=>see(e.target.value as View)}>
 {["model","mesh","render","springs","contacts","stress","force"].map(v=><option key={v} value={v}>{label(v)}</option>)}
 </select></div>
 <small>{clip||t("Выберите анимацию внизу окна","Choose an animation below")}</small>
 {overlay&&(!camera.current.frameHeight?<small>{t("Включите общий масштаб","Enable common scale")}</small>:view==="stress"?<small>{t("Красный — растяжение, синий — сжатие","Red for stretch, blue for compression")}</small>:<small>{t("Оранжевые точки закреплены","Orange points are pinned")}</small>)}
 </section>
 <nav>{[["physics",t("Физика","Physics")],["points",t("Крепления","Pins")],["body",t("Коллизии","Contacts")]].map(([key,text])=><button key={key} aria-pressed={tab===key} onClick={()=>{panel(key);see(key==="points"?"mesh":key==="body"?"contacts":"model")}}>{text}</button>)}</nav>
 <section key={tab} className="ce-content">
 <UixInfo {...{sheet,clip,tab,source}}/>
 </section>
 </aside>
 </>
}
const css=`
.characters-view .wi-pack.ce{padding:0;gap:0;overflow:hidden;color:#dbeaf8;font-size:13px}
.ce header,.ce-top{padding:14px 16px;border-bottom:1px solid #2b3b50}
.ce header,.ce-row,.ce button,.ce nav{display:flex;align-items:center;gap:8px}
.ce header strong{flex:1;font-size:16px}.ce header>svg{color:var(--jade)}
.ce button{justify-content:center;white-space:nowrap}
.ce .ce-row select{width:0;flex:1;min-width:64px}
.ce-origin{overflow-wrap:anywhere}.ce-origin b{color:var(--jade)}
.ce-uix{display:grid;gap:12px}
.ce-uix strong{color:#ccede9}
.ce-uix p{margin:0}
.ce-stat{display:flex;justify-content:space-between;gap:8px;align-items:baseline}
.ce-stat b{color:#a6f4e3;font-variant-numeric:tabular-nums;white-space:nowrap}
.ce-cue{display:grid;gap:8px;padding:12px;background:#111e2e;border:1px solid #293d52;border-radius:6px}
.ce-top{display:grid;gap:9px;background:#111e2e;grid-template-columns:minmax(0,1fr)}
.ce-name{font-weight:600;overflow-wrap:anywhere;color:#a6f4e3}
.ce small{display:block;font-size:12px;line-height:1.5;color:#a5b9cf;overflow-wrap:anywhere}
.ce p{line-height:1.5;color:#bad0e5;margin:0 0 8px}
.ce nav{gap:4px;padding:10px 14px;border-bottom:1px solid #243449}
.ce nav button{flex:1;padding:6px 4px}
.ce-content{overflow:auto;min-height:0;flex:1;padding:14px 16px;scrollbar-gutter:stable}
.ce[data-explain=false] .ce-help{display:none}
.ce .ce-hints{padding:5px 9px;font-size:12px}
.ce .ce-hints[aria-pressed=true]{color:var(--jade);background:#133439;border-color:#296260}
.characters-view .ce nav{height:auto;flex:0 0 auto;min-height:0}
.ce-overlay{position:fixed;top:var(--cap);left:0;width:calc(100vw - var(--pack));height:calc(100vh - var(--cap));pointer-events:none}
body:has(.wi-pack.ce) .wi-stage{visibility:hidden}
body:has(.wi-pack.ce) .ce-overlay{clip-path:inset(45px 0 72px 0)}
`;
