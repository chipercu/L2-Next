import {useEffect,useRef,useState,type PointerEvent} from "react";
import {ChevronDown,ChevronRight,ChevronsDownUp,ChevronsUpDown,Database,Folder,FolderOpen,LockKeyhole,Search,Table2,X} from "lucide-react";
import {groups,views} from "./dataView.ts";

const ru=()=>document.documentElement.lang!=="en";
const t=(a:string,b:string)=>ru()?a:b;
const title=(key:string)=>views.find(v=>v[0]===key)?.[ru()?1:2]??key;
const findGroup=(key:string)=>groups.findIndex(group=>group[2].some(([table])=>table===key));
const constrain=(n:number)=>Math.min(520,Math.max(228,n));

export function DataTree({table,open}:{table:string;open:(key:string)=>void}){
 const [width,setWidth]=useState(294);
 const [filter,setFilter]=useState("");
 const [closed,collapse]=useState<number[]>([]);
 const selected=useRef<HTMLButtonElement>(null);
 const term=filter.trim().toLowerCase();
 const root=t("Данные проекта","Project data");
 const toggle=closed.length?t("Развернуть все","Expand all"):t("Свернуть все","Collapse all");
 useEffect(()=>{
   collapse(ids=>ids.filter(n=>n!==findGroup(table)));
   const frame=requestAnimationFrame(()=>selected.current?.scrollIntoView({block:"nearest"}));
   return ()=>cancelAnimationFrame(frame);
 },[table]);
 function drag(e:PointerEvent<HTMLDivElement>){
   const bar=e.currentTarget,origin=e.clientX;
   const start=bar.parentElement!.getBoundingClientRect().width;
   bar.setPointerCapture(e.pointerId);
   bar.onpointermove=v=>setWidth(constrain(start+v.clientX-origin));
   bar.onlostpointercapture=()=>{bar.onpointermove=null};
 }
 const lists=groups.map(([r,en,items])=>items.filter(item=>[r,en,...item].some(s=>s.toLowerCase().includes(term))));
 const count=lists.reduce((sum,list)=>sum+list.length,0);
 return <div className="dbNav" style={{width}} role="navigation" aria-label={root}>
  <div className="dbTreeTitle"><Database/><strong>{root}</strong>
    <button title={toggle} disabled={!!term} onClick={()=>collapse(closed.length?[]:groups.map((_,i)=>i))}>
      {closed.length?<ChevronsUpDown/>:<ChevronsDownUp/>}
    </button>
  </div>
  <label className="dbFind"><Search/><input type="search" aria-label={t("Найти таблицу","Find table")}
    placeholder={t("Найти таблицу…","Find table…")} value={filter} onChange={e=>setFilter(e.target.value)}
    onKeyDown={e=>{if(e.key==="Enter"&&count===1){open(lists.flat()[0][0]);setFilter("")}}}/></label>
  <div className="dbTreeBody">
   <div className="dbRoot"><Database/>project.sqlite <span>{count}</span></div>
   {groups.map(([r,en],g)=>{
     if(!lists[g].length)return null;
     const expanded=!!term||!closed.includes(g);
     return <div key={en}>
      <button className="dbGroup" aria-expanded={expanded} disabled={!!term}
       onClick={()=>collapse(expanded?[...closed,g]:closed.filter(n=>n!==g))}>
        {expanded?<ChevronDown/>:<ChevronRight/>}
        {expanded?<FolderOpen/>:<Folder/>}
        <span>{t(r,en)}</span><small>{lists[g].length}</small>
      </button>
      {expanded&&<div className="dbBranch">{lists[g].map(([key])=>
        <button className="dbLeaf" key={key} ref={table===key?selected:undefined} aria-current={key===table?"page":undefined}
         title={title(key)+" · "+key} onClick={()=>open(key)}>
          <Table2/><span>{title(key)}</span>
        </button>)}</div>}
     </div>
   })}
   {!count&&<div className="dbMessage">{t("Таблица не найдена","No matching table")}</div>}
  </div>
  <div className="dbReadOnly"><LockKeyhole/>SQLite · {t("Только чтение","Read only")}</div>
  <div className="dbResizeTree" role="separator" tabIndex={0} aria-label={t("Ширина списка таблиц","Table list width")}
   aria-orientation="vertical" aria-valuemin={228} aria-valuemax={520} aria-valuenow={width}
   onPointerDown={drag} onDoubleClick={()=>setWidth(294)}
   onKeyDown={e=>{if(e.key==="ArrowLeft"||e.key==="ArrowRight"){e.preventDefault();setWidth(constrain(width+(e.key==="ArrowLeft"?-16:16)))}}}/>
 </div>
}

export function DataTabs({tabs,active,open,close}:{tabs:string[];active:string;open:(key:string)=>void;close:(key:string)=>void}){
 const current=useRef<HTMLDivElement>(null);
 useEffect(()=>{current.current?.scrollIntoView({block:"nearest",inline:"nearest"})},[active,tabs]);
 return <div className="dbTabs" onWheel={e=>{if(!e.deltaX)e.currentTarget.scrollLeft+=e.deltaY}}>
  {tabs.map(key=><div ref={key===active?current:undefined} className="dbTab" key={key} data-active={key===active}>
   <button title={key} aria-current={key===active?"page":undefined} onClick={()=>open(key)}><Table2/>{title(key)}</button>
   {tabs.length>1&&<button title={t("Закрыть вкладку","Close tab")+" · "+title(key)} onClick={()=>close(key)}><X/></button>}
  </div>)}
 </div>
}
