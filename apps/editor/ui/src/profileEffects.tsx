import {useEffect,useState} from "react";
import {createPortal} from "react-dom";
import {request} from "./sources";

type Factors={casting:number;projected:number};
type Settings=Record<string,Factors>;
type Draft={profile:string;casting:string;projected:string};
const neutral={casting:1,projected:1};
const t=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
function parse(draft?:Draft){
 if(!draft)return;
 const casting=Number(draft.casting),projected=Number(draft.projected);
 if([casting,projected].every(n=>n>=0.001&&n<=20))return {casting,projected};
}
export function useProfileScales(enabled:boolean){
 const [settings,replace]=useState<Settings>(),[draft,edit]=useState<Draft>();
 const [error,fail]=useState(""),[busy,saving]=useState(false);
 useEffect(()=>{
  if(!enabled)return;
  let stale=false;
  fail("");
  request<Settings>("effectEditor",{action:"profileScales"}).then(v=>{if(!stale)replace(v)}).catch(e=>{if(!stale)fail(String(e))});
  return ()=>{stale=true;replace(undefined);edit(undefined)};
 },[enabled]);
 const preview=parse(draft);
 function value(profile?:string):Factors{
  if(!profile)return neutral;
  if(profile===draft?.profile&&preview)return preview;
  return settings?.[profile]??neutral;
 }
 function button(profile?:string,role?:keyof Factors){
  if(!profile)return null;
  if(error&&!settings)return <small role="alert">{error}</small>;
  const v=value(profile);
  return <button type="button" className="fx-profile-settings" disabled={!settings}
   title={t("Масштаб эффектов профиля","Profile effect scales")+" · "+profile}
   onClick={()=>{fail("");edit({profile,casting:String(v.casting),projected:String(v.projected)})}}>
   {role?"×"+v[role]:t("Масштаб FX","FX scale")}</button>;
 }
 async function save(){
  if(busy||!draft||!preview)return;
  saving(true);fail("");
  try{
   const data=await request<Settings>("effectEditor",{action:"saveProfileScales",profile:draft.profile,...preview});
   replace(data);edit(undefined);
  }catch(e){fail(String(e))}finally{saving(false)}
 }
 function close(){if(!busy){edit(undefined);fail("")}}
 function field(key:keyof Factors,label:string,source:string){
  if(!draft)return;
  return <label style={{display:"grid",gridTemplateColumns:"1fr 90px",gap:10,alignItems:"center"}}>
   <span>{label}<br/><small style={{color:"#99afc5"}}>{source}</small></span>
   <input name={key} type="number" min="0.001" max="20" step="any" value={draft[key]}
    onChange={e=>edit({...draft,[key]:e.target.value})}/>
  </label>;
 }
 const dialog=draft&&createPortal(<dialog className="fx-profile-dialog" aria-labelledby="profile-fx-title"
  ref={node=>{if(node&&!node.open)node.showModal()}}
  onCancel={e=>{e.preventDefault();close()}}
  onKeyDown={e=>{e.stopPropagation();if((e.ctrlKey||e.metaKey)&&e.code==="KeyS"){e.preventDefault();void save()}}}
  style={{margin:"auto 16px auto auto",background:"#121c29",border:"1px solid #435a71",borderRadius:8,color:"#e4edf6",width:350,padding:16,pointerEvents:"auto"}}>
  <style>{".fx-profile-dialog::backdrop{background:transparent}"}</style>
  <form onSubmit={e=>{e.preventDefault();void save()}}>
   <fieldset disabled={busy} style={{display:"grid",gap:16,border:0,padding:0,margin:0}}>
    <strong id="profile-fx-title">{t("Масштаб эффектов","Effect scale")} · {draft.profile}</strong>
    {field("casting",t("У заклинателя","On caster"),"CastingEffectScale")}
    {field("projected",t("На цели","On target"),"fProjectedTargetEffectScale")}
    <small style={{lineHeight:1.5}}>{t("Настройка действует для всех умений профиля. Для каждого запуска применяется один коэффициент. В режиме «На себя» для эффектов цели берётся второе значение. При 1 размер остаётся исходным.","Applies to all skills for this profile. One factor multiplies each launch. Self-target effects use the second factor. 1 keeps the original size.")}</small>
    {!preview&&<small role="alert">{t("Введите значения от 0,001 до 20","Enter values from 0.001 to 20")}</small>}
    {error&&<small role="alert">{error}</small>}
    <div style={{display:"flex",gap:6}}>
     <button type="button" style={{marginRight:"auto"}} onClick={()=>edit({...draft,casting:"1",projected:"1"})}>{t("Сбросить","Reset")}</button>
     <button type="button" onClick={close}>{t("Отмена","Cancel")}</button>
     <button type="submit" disabled={!preview}>{t("Сохранить","Save")}</button>
    </div>
   </fieldset>
  </form>
 </dialog>,document.body);
 return {button,dialog,value};
}
