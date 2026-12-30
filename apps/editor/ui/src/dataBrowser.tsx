import {useEffect,useRef,useState,type PointerEvent} from "react";
import {createPortal} from "react-dom";
import {ArrowDown,ArrowUp,ArrowUpRight,ArrowLeft,ArrowRight,Check,ChevronsLeft,ChevronsRight,ChevronLeft,ChevronRight,Copy,Maximize,Minimize,PanelLeft,PanelRight,RefreshCw,Search,X} from "lucide-react";
import {request} from "./sources";
import {destination,fields,orderBy,pageOffset,relatedFx,start,views,widthFor,type Page,type View} from "./dataView.ts";
import {styles} from "./dataStyles.ts";

import {DataTree,DataTabs} from "./dataTree";
type Location={at:View;row:number;inspect:boolean;left:number;top:number};
const ru=()=>document.documentElement.lang!=="en";
const t=(a:string,b:string)=>ru()?a:b;
const title=(key:string)=>views.find(v=>v[0]===key)?.[ru()?1:2]??key;
const field=(key:string)=>ru()&&fields[key]||key.replaceAll("_"," ").replace(/^./,c=>c.toUpperCase());
const fmt=(n:number)=>n.toLocaleString(ru()?"ru-RU":"en-US");

function CopyValue({text}:{text:string}){
 const [state,set]=useState("");
 useEffect(()=>{if(state){const timer=setTimeout(()=>set(""),1600);return ()=>clearTimeout(timer)}},[state]);
 async function copy(){
   try{await navigator.clipboard.writeText(text);set("ok")}catch{set("error")}
 }
 return <button type="button" title={t("Копировать","Copy")} onClick={copy}>
 {state==="ok"?<Check/>:state==="error"?t("Ошибка","Failed"):<Copy/>}</button>;
}
export function DataBrowser({effect,close}:{effect?:string;close:()=>void}){
 const dialog=useRef<HTMLDialogElement>(null);
 const grid=useRef<HTMLDivElement>(null);
 const search=useRef<HTMLInputElement>(null);
 const restore=useRef<Location|null>(null);
 const [at,go]=useState(()=>effect?start("emitters",effect):start("assets"));
 const [back,past]=useState<Location[]>([]);
 const [next,future]=useState<Location[]>([]);
 const [tabs,setTabs]=useState([at.table]);
 const saved=useRef(new Map<string,Location>());
 const [wide,maximize]=useState(true);
 const [tree,navigate]=useState(()=>window.innerWidth>=860);
 const [inspect,details]=useState(false);
 const [row,select]=useState(0);
 const [sizes,resize]=useState<Record<string,number>>({});
 const [result,receive]=useState<{at:View;page:Page}>();
 const [error,fail]=useState("");
 const [retry,reload]=useState(0);
 const [pending,wait]=useState(true);
 const page=result?.at===at?result.page:undefined;
 const columns=result?.at.table===at.table?result.page.columns:[];
 const selected=page?.rows[row];
 const active=!!at.link&&relatedFx.includes(at.table);
 const offset=page?.offset??at.offset;
 const number=Math.floor(offset/at.limit)+1;
 const pages=Math.max(1,Math.ceil((page?.total??0)/at.limit));
 const widths=columns.map(key=>sizes[at.table+"."+key]??widthFor(key,at.table));
 useEffect(()=>{
   const el=dialog.current!;el.showModal();search.current?.focus();
   return ()=>el.close();
 },[]);
 useEffect(()=>{
   let live=true;
   wait(true);fail("");
   const timer=setTimeout(()=>{
    request<Page>("dataRows",at).then(data=>{
     if(!live)return;
     receive({at,page:data});wait(false);
     select(r=>Math.min(r,Math.max(0,data.rows.length-1)));
    }).catch(e=>{if(live){fail(String(e));wait(false)}});
   },at.query?300:0);
   return ()=>{live=false;clearTimeout(timer)};
 },[at,retry]);
 useEffect(()=>{
   if(!page||!grid.current)return;
   const saved=restore.current;
   grid.current.scrollTop=saved?.top??0;
   grid.current.scrollLeft=saved?.left??0;
   restore.current=null;
 },[page]);
 function current():Location{
   return {at,row,inspect,left:grid.current?.scrollLeft??0,top:grid.current?.scrollTop??0};
 }
 function visit(loc:Location,remember=true){
   if(remember)saved.current.set(at.table,current());
   setTabs(keys=>keys.includes(loc.at.table)?keys:[...keys,loc.at.table]);
   restore.current=loc;select(loc.row);details(loc.inspect);go({...loc.at});
   if(window.innerWidth<860)navigate(false);
 }
 function fresh(table:string,link=""):Location{
   return {at:start(table,link,at.limit),row:0,inspect:false,top:0,left:0};
 }
 function follow(table:string,link=""){
   if(!link&&table===at.table){
    if(window.innerWidth<860)navigate(false);
    return;
   }
   const snapshot=current();
   past(stack=>[...stack.slice(-39),snapshot]);future([]);
   visit(!link&&saved.current.has(table)?saved.current.get(table)!:fresh(table,link));
 }
 function closeTab(table:string){
   if(tabs.length<2)return;
   const remaining=tabs.filter(key=>key!==table);
   setTabs(remaining);saved.current.delete(table);
   past(back.filter(loc=>loc.at.table!==table));
   future(next.filter(loc=>loc.at.table!==table));
   if(table===at.table){
     const key=remaining[Math.min(tabs.indexOf(table),remaining.length-1)];
     visit(saved.current.get(key)??fresh(key),false);
   }
 }
 function history(forward:boolean){
   const stack=forward?next:back;
   if(!stack.length)return;
   const snapshot=current();
   if(forward){past([...back,snapshot]);future(next.slice(0,-1))}
   else{past(back.slice(0,-1));future([...next,snapshot])}
   visit(stack[stack.length-1]);
 }
 function change(part:Partial<View>){
   restore.current=null;select(0);future([]);
   go({...at,offset:0,...part});
 }
 function jump(n:number){
   if(page&&Number.isFinite(n))change({offset:pageOffset(n,at.limit,page.total)});
 }
 function drag(e:PointerEvent<HTMLSpanElement>,j:number){
   const handle=e.currentTarget,origin=e.clientX;
   const width=handle.parentElement!.getBoundingClientRect().width;
   const key=at.table+"."+columns[j];
   handle.setPointerCapture(e.pointerId);
   handle.onpointermove=m=>resize(v=>({...v,[key]:Math.max(78,Math.min(880,width+m.clientX-origin))}));
   handle.onlostpointercapture=()=>{handle.onpointermove=null};
 }
 function openRow(i:number){
   select(i);details(true);
 }
 function move(delta:number){
   if(!page?.rows.length)return;
   const i=Math.max(0,Math.min(page.rows.length-1,row+delta));
   select(i);grid.current?.querySelectorAll("tbody tr")[i]?.scrollIntoView({block:"nearest"});
 }
 const caption=t("Данные проекта","Project data");
 const reset=()=>change({link:"",query:"",field:""});
 const searchTitle=t("Поиск по таблице","Search table");
 function target(key:string,value:string|number|null){
   const to=destination(at.table,key);
   return value!=null&&String(value)&&!(to===at.table&&String(value)===at.link)?to:"";
 }
 return createPortal(<dialog className="dataBrowser" data-wide={wide} aria-label={caption} ref={dialog}
    onCancel={e=>{e.preventDefault();close()}} onKeyDown={e=>{
      e.stopPropagation();
      if((e.ctrlKey||e.metaKey)&&e.code==="KeyF"){e.preventDefault();search.current?.select()}
      if(e.altKey&&["ArrowLeft","ArrowRight"].includes(e.key)){e.preventDefault();history(e.key==="ArrowRight")}
    }}>
  <style>{styles}</style>
  <div className="dbMain">
   {tree&&<DataTree table={at.table} open={follow}/>}
   <div className="dbWork">
    <div className="dbTop">
     <button title={t("Таблицы","Tables")} aria-pressed={tree} onClick={()=>navigate(!tree)}><PanelLeft/></button>
     <DataTabs tabs={tabs} active={at.table} open={follow} close={closeTab}/>
     <button title={wide?t("Восстановить","Restore"):t("Развернуть","Maximize")} onClick={()=>maximize(!wide)}>{wide?<Minimize/>:<Maximize/>}</button>
     <button title={t("Закрыть","Close")} onClick={close}><X/></button>
    </div>
    <div className="dbToolbar">
     <button title={t("Назад","Back")+" · Alt+←"} disabled={!back.length} onClick={()=>history(false)}><ArrowLeft/></button>
     <button title={t("Вперёд","Forward")+" · Alt+→"} disabled={!next.length} onClick={()=>history(true)}><ArrowRight/></button>
     <strong>{title(at.table)}</strong><span className="dbCode">{at.table}</span>
     <button style={{marginLeft:"auto"}} title={t("Обновить","Refresh")} onClick={()=>{restore.current=current();reload(retry+1)}}><RefreshCw/></button>
     <button aria-pressed={inspect} title={t("Поля записи","Record fields")} onClick={()=>details(!inspect)}><PanelRight/></button>
    </div>
    {at.link&&<div className="dbFilter">
     <button className="dbTag" title={t("Снять фильтр","Remove filter")+" · "+at.link} onClick={()=>change({link:""})}><span>{at.link}</span><X/></button>
     {active&&relatedFx.filter(k=>k!==at.table).map(k=><button key={k} onClick={()=>follow(k,at.link)}>{title(k)}<ArrowUpRight/></button>)}
    </div>}
    <div className="dbSearch">
     <label><Search/><input ref={search} aria-label={searchTitle} type="search" maxLength={240} placeholder={searchTitle+"  ·  Ctrl+F"} value={at.query} onChange={e=>change({query:e.target.value})}/></label>
     <select aria-label={t("Поиск в столбце","Search in column")} value={at.field} onChange={e=>change({field:e.target.value})}>
      <option value="">{t("Все столбцы","All columns")}</option>
      {columns.map(k=><option key={k} value={k}>{field(k)}</option>)}
     </select>
     {(at.query||at.field||at.link)&&<button onClick={reset}>{t("Сбросить","Clear")}</button>}
    </div>
    <div className="dbSplit">
     <div className="dbGrid" ref={grid} tabIndex={0} aria-busy={pending} onKeyDown={e=>{
      if(e.target!==grid.current)return;
      if(e.key==="ArrowUp"||e.key==="ArrowDown"){e.preventDefault();move(e.key==="ArrowUp"?-1:1)}
      if(e.key==="Enter"&&selected)details(!inspect);
     }}>
     {error?<div className="dbMessage" role="alert">{error}<button onClick={()=>reload(retry+1)}>{t("Повторить","Retry")}</button></div>:
      !page?<div className="dbMessage" role="status">{t("Загрузка…","Loading…")}</div>:
      <><table aria-label={title(at.table)} style={{width:widths.reduce((x,y)=>x+y,70)}}>
       <colgroup><col style={{width:70}}/>{columns.map((k,i)=><col key={k} style={{width:widths[i]}}/>)}</colgroup>
       <thead><tr><th className="dbNum">#</th>{columns.map((key,j)=><th scope="col" key={key} aria-sort={at.sort!==key?"none":at.desc?"descending":"ascending"}>
        <button title={field(key)+" · "+key} onClick={()=>change(orderBy(at,key))}><span>{field(key)}</span>{at.sort===key&&(at.desc?<ArrowDown/>:<ArrowUp/>)}</button>
        <span className="dbHandle" title={t("Изменить ширину","Resize column")} onPointerDown={e=>drag(e,j)}
         onDoubleClick={()=>resize(v=>({...v,[at.table+"."+key]:widthFor(key,at.table)}))}/>
       </th>)}</tr></thead>
       <tbody>{page.rows.map((values,i)=><tr key={i} aria-selected={row===i} onClick={()=>{openRow(i);grid.current?.focus({preventScroll:true})}}>
        <td className="dbNum">{fmt(offset+i+1)}</td>
        {values.map((value,j)=>{
         const to=target(columns[j],value);
         return <td key={columns[j]} title={String(value??"")} data-num={typeof value==="number"}>
          <div><span>{value==null?<i>—</i>:String(value)}</span>
          {to&&<button title={title(to)+" · "+value} onClick={e=>{e.stopPropagation();follow(to,String(value))}}><ArrowUpRight/></button>}</div>
         </td>
        })}
       </tr>)}</tbody>
      </table>
      {!page.rows.length&&<div className="dbMessage">{at.query||at.link?t("Ничего не найдено","No matches"):t("Нет записей","No records")}</div>}</>}
     </div>
     {inspect&&<div className="dbFields">
      <div className="dbToolbar"><strong>{t("Запись","Record")} {selected&&fmt(offset+row+1)}</strong>
       <button style={{marginLeft:"auto"}} title={t("Скрыть поля","Hide fields")} onClick={()=>details(false)}><X/></button>
      </div>
      {selected&&<div className="dbValues" key={at.table+":"+offset+":"+row}>
       {selected.map((value,i)=>{
        const key=columns[i],to=target(key,value);
        return <div key={key}>
         <div className="dbLabel" title={key}>{field(key)}
          {value!=null&&<CopyValue key={String(value)} text={String(value)}/>}
         </div>
         {value==null?<i>NULL</i>:<div>{String(value)}</div>}
         {to&&<button className="dbGo" onClick={()=>follow(to,String(value))}>{title(to)} <ArrowUpRight/></button>}
        </div>
       })}
      </div>}
     </div>}
    </div>
    <div className="dbPager">
     <span aria-live="polite">{!page?"…":page.total?fmt(offset+1)+"–"+fmt(offset+page.rows.length)+t(" из "," of ")+fmt(page.total):"0"}</span>
     <select title={t("Строк на странице","Rows per page")} value={at.limit} onChange={e=>{const limit=Number(e.target.value);change({limit,offset:Math.floor(offset/limit)*limit})}}>
      {[32,64,128].map(v=><option key={v}>{v}</option>)}
     </select>
     <button disabled={!page||number<=1} title={t("В начало","First")} onClick={()=>jump(1)}><ChevronsLeft/></button>
     <button disabled={!page||number<=1} title={t("Предыдущая","Previous")} onClick={()=>jump(number-1)}><ChevronLeft/></button>
     <input key={number} type="number" aria-label={t("Страница","Page")} min={1} max={pages} disabled={!page?.total} defaultValue={number}
       onKeyDown={e=>{if(e.key==="Enter")e.currentTarget.blur()}}
       onBlur={e=>{const v=e.currentTarget.valueAsNumber;if(Number.isFinite(v)&&v!==number)jump(v);e.currentTarget.value=String(number)}}/>
     <span>/ {page?fmt(pages):"…"}</span>
     <button disabled={!page||number>=pages} title={t("Следующая","Next")} onClick={()=>jump(number+1)}><ChevronRight/></button>
     <button disabled={!page||number>=pages} title={t("В конец","Last")} onClick={()=>jump(pages)}><ChevronsRight/></button>
    </div>
   </div>
  </div>
 </dialog>,document.body)
}
