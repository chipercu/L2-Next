import {useEffect,useState} from "react";
import {defaultDisplay,displayProps,parseLibrary,type DisplaySettings,type TextureDisplay,type Texture,type Library,type Model} from "./api";
import {request} from "./sources";
import {Button} from "./button";
const t=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
type Draft={previous:TextureDisplay;value:DisplaySettings};
function same(a:DisplaySettings,b:DisplaySettings){
 return a.mode===b.mode&&a.twoSided===b.twoSided&&a.alphaRef===b.alphaRef;
}
export function useTextureDisplay(library:Library,saved:(l:Library)=>void){
 const [drafts,set]=useState<Record<string,Draft>>({});
 const [busy,lock]=useState("");
 const [error,fail]=useState("");
 useEffect(()=>{
   if(!Object.keys(drafts).length)return;
   const warn=(e:BeforeUnloadEvent)=>{e.preventDefault();e.returnValue=true};
   window.addEventListener("beforeunload",warn);
   return ()=>window.removeEventListener("beforeunload",warn);
 },[drafts]);
 function discard(id:string){
   set(d=>{const next={...d};delete next[id];return next});
 }

 function preview(model?:Model){
   if(!model?.slots)return model;
   return {...model,slots:model.slots.map(g=>{
     if(g?.class!=="Engine.Texture"||g.source!==g.input)return g;
     const ref=library.textureModes?.[g.texture];
     const v=drafts[g.texture]?.value??ref?.custom??ref?.source;
     return v?{...g,...displayProps(v)}:g;
   })};
 }
 function panel(image:Texture){
   const id=image.id,d=drafts[id];
   const previous=d?.previous??library.textureModes?.[id]??defaultDisplay;
   const initial=previous.custom??previous.source;
   const v=d?.value??initial;
   function change(patch:Partial<DisplaySettings>){
     const value={...v,...patch};fail("");
     if(same(value,initial))discard(id);
     else set(all=>({...all,[id]:{previous,value}}));
   }
   async function save(){
     if(!d||busy)return;
     lock(id);fail("");
     try{
       saved(parseLibrary(await request("saveTextureDisplay",{id,...d})));
       discard(id);
     }catch(e){fail(String(e))}finally{lock("")}
   }
   return <fieldset className="texture-display" disabled={!!busy} style={{display:"grid",gap:8,minWidth:0,margin:8,padding:10,border:"1px solid #324356",borderRadius:4}}>
     <legend>{d?"● ":""}{t("Параметры отображения","Display settings")}</legend>
     <small style={{overflowWrap:"anywhere"}}>{image.name}</small>
     <label>{t("Режим прозрачности","Transparency")}
     <select style={{width:"100%"}} title={t("При прямом назначении в слот","For direct slot assignments")} value={v.mode} onChange={e=>change({mode:e.target.value as DisplaySettings["mode"]})}>
     <option value="opaque">{t("Непрозрачная","Opaque")}</option>
     <option value="mask">{t("Маска","Masked")}</option>
     <option value="blend">{t("Полупрозрачная","Translucent")}</option>
     </select></label>
     {v.mode==="mask"&&<label title={t("Пиксели ниже порога скрыты","Hide pixels below threshold")}>
       {t("Порог прозрачности","Alpha threshold")} · {v.alphaRef}
       <input style={{width:"100%"}} type="range" min={0} max={255} value={v.alphaRef} onChange={e=>change({alphaRef:e.target.valueAsNumber})}/>
     </label>}
     <label title="bTwoSided"><input type="checkbox" checked={v.twoSided} onChange={e=>change({twoSided:e.target.checked})}/> {t("Двустороннее отображение","Two-sided")}</label>
     <Button title={t("Восстановить значения из пакета","Restore package settings")} disabled={same(v,previous.source)} onClick={()=>change(previous.source)}>{t("Восстановить исходные","Restore defaults")}</Button>
     <div style={{display:"flex",gap:6}}>
       <Button title={t("Вернуться к сохранённым параметрам","Revert to saved settings")} disabled={!d||!!busy} onClick={()=>{fail("");discard(id)}}>{t("Отменить","Cancel")}</Button>
       <Button title={t("Сохранить параметры этой текстуры","Save these texture settings")} className="primary" disabled={!d||!!busy} onClick={save}>{t("Сохранить","Save")}</Button>
     </div>
     {error&&<small role="alert">{error}</small>}
   </fieldset>;
 }
 return {panel,preview,discard,busy,drafts};
}
