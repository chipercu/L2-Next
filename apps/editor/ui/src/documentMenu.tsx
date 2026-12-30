import {useLayoutEffect,useRef} from "react";
import {createPortal} from "react-dom";
import {type Asset,assetKey} from "./api";

export type MenuPoint={x:number;y:number;key:string};
const t=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;

export function DocumentMenu({point,documents,dismiss,close}:{
 point:MenuPoint;documents:Asset[];dismiss:()=>void;close:(items:Asset[])=>void
}){
 const ref=useRef<HTMLDivElement>(null);
 const index=documents.findIndex(a=>assetKey(a)===point.key);
 useLayoutEffect(()=>{
  const menu=ref.current;
  if(!menu)return;
  menu.style.left=Math.max(4,Math.min(point.x,innerWidth-menu.offsetWidth-6))+"px";
  menu.style.top=Math.max(4,Math.min(point.y,innerHeight-menu.offsetHeight-6))+"px";
  const outside=(e:PointerEvent)=>{if(!menu.contains(e.target as Node))dismiss()};
  const keys=(e:KeyboardEvent)=>{
   if(e.key==="Escape"||e.key==="Tab"){dismiss();e.stopPropagation();return}
   const buttons=Array.from(menu.querySelectorAll<HTMLButtonElement>("button:enabled"));
   if(e.key==="ArrowDown"||e.key==="ArrowUp"){
    e.preventDefault();e.stopPropagation();
    const i=buttons.findIndex(b=>b===document.activeElement);
    buttons[(i+(e.key==="ArrowDown"?1:-1)+buttons.length)%buttons.length]?.focus();
   }
  };
  menu.querySelector<HTMLButtonElement>("button")?.focus({preventScroll:true});
  const abort=new AbortController(),options={capture:true,signal:abort.signal};
  window.addEventListener("pointerdown",outside,options);
  window.addEventListener("keydown",keys,options);
  window.addEventListener("resize",dismiss,options);
  window.addEventListener("blur",dismiss,options);
  return ()=>abort.abort();
 },[point]);
 if(index<0)return null;
 const item=documents[index];
 const actions:[string,Asset[]][]=[
  [t("Закрыть вкладку","Close tab"),[item]],
  [t("Закрыть остальные","Close others"),documents.filter(a=>a!==item)],
  [t("Закрыть все","Close all"),documents],
  [t("Закрыть слева","Close to the left"),documents.slice(0,index)],
  [t("Закрыть справа","Close to the right"),documents.slice(index+1)]
 ];
 return createPortal(<div ref={ref} className="document-menu" role="menu" aria-label={item.name} onContextMenu={e=>e.preventDefault()}>
  <style>{`
.document-menu{position:fixed;z-index:10000;display:grid;width:240px;padding:5px;background:#131d2c;color:#e1eafa;border:1px solid #3a4a60;border-radius:7px;box-shadow:0 8px 25px #0007;max-height:95vh;overflow:auto}
.document-menu strong{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;padding:7px 9px;color:#9eb2ca;font-size:12px;border-bottom:1px solid #304052;margin-bottom:4px}
.document-menu button{display:flex;justify-content:space-between;background:none;border:0;color:inherit;padding:8px 10px;border-radius:4px;height:auto}
.document-menu button:enabled:is(:hover,:focus-visible){background:#164843;color:#65ffe0}
.document-menu button:disabled{opacity:.38}
.document-menu button:nth-last-child(2){border-top:1px solid #304052;margin-top:3px}
`}</style>
  <strong title={item.path}>{item.name}</strong>
  {actions.map(([label,items])=><button key={label} role="menuitem" disabled={!items.length}
    onClick={()=>{dismiss();close(items)}}>{label}<small>{items.length||""}</small></button>)}
 </div>,document.body)
}
