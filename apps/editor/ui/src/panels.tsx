import {isSound} from "./api";
import {Volume2} from "lucide-react";
import { tr } from "./locale.ts";
import { Button } from "./button";
import { useEffect, useMemo, useRef, useState, type PointerEvent, type CSSProperties } from "react";
import { ArrowLeft, ArrowRight, ArrowUp, Box, ClipboardList, Folder, Grip, Search, Terminal, TriangleAlert,
  CircleDot, Star, History, LayoutGrid, List, Maximize2, Minimize2, Filter, Upload, Plus } from "lucide-react";
import { Close } from "./editor";
import { assetKey, isMaterial, isTexture, textureUrl, parent, type Asset, type Texture, type Library } from "./api";

export type Dock = "Content Browser" | "Console" | "Problems" | "Tasks";
function ConsoleHandle({ below, move, activate, active }: {
  below: boolean; move: (below: boolean) => void; activate: () => void; active: boolean;
}) {
  const start = useRef<{ x: number; y: number } | null>(null);
  const dragged = useRef(false);
  const [hint, setHint] = useState(false);
  const label = below ? "Return Console to tabs" : "Dock below Inspector";
  function cancel() {
    start.current = null;
    setHint(false);
  }
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (start.current && e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        dragged.current = true;
        cancel();
      } else if (start.current && !e.isComposing && !e.repeat) cancel();
    }
    window.addEventListener("keydown", key, true);
    window.addEventListener("blur", cancel);
    window.addEventListener("resize", cancel);
    return () => {
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("resize", cancel);
    };
  }, []);

  function hit(e: PointerEvent) {
    const target = e.currentTarget.closest(".workspace")?.querySelector(below ? ".dock nav" : ".inspector");
    if (!target || (!below && (innerHeight < 460 || innerWidth < 490))) return false;
    const rect = target.getBoundingClientRect();
    return rect.width > 0 && e.clientX >= rect.left && e.clientX < rect.right &&
      e.clientY >= (below ? rect.top : rect.bottom - rect.height / 4) && e.clientY < rect.bottom;
  }
  function relocate() {
    move(!below);
    requestAnimationFrame(() => document.querySelector<HTMLButtonElement>('[data-dock="console"]')?.focus());
  }
  return <>
    <Button data-dock="console" title={tr("Console")} aria-label={tr("Console")} aria-pressed={active}
      onPointerDown={e => {
        if (!e.isPrimary || e.button !== 0) return;
        start.current = { x: e.clientX, y: e.clientY };
        dragged.current = false;
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={e => {
        if (!start.current || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
        if (Math.hypot(e.clientX - start.current.x, e.clientY - start.current.y) >= 6) dragged.current = true;
        setHint(dragged.current && hit(e));
      }}
      onPointerUp={e => {
        if (!start.current || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
        cancel();
        if (dragged.current && hit(e)) relocate();
      }}
      onLostPointerCapture={cancel}
      onClick={e => { if (!e.detail || !dragged.current) activate(); }}>
      <Terminal/><span>{tr("Console")}</span>
    </Button>
    <Button className="pin" title={tr(label)} aria-label={tr(label)} onClick={relocate}>
      {below ? "↙" : "↗"}
    </Button>
    {hint && <div className="drop-hint" role="status">{tr(label)}</div>}
  </>;
}



function preferences(key: string): string[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem("l2-next." + key) ?? "[]");
    return Array.isArray(saved) ? saved.filter(id => typeof id === "string") : [];
  } catch { return []; }
}

export function useLibraryView() {
  const [paths, setPaths] = useState([""]);
  const [index, go] = useState(0);
  const [query, search] = useState("");
  const [stars, star] = useState(() => preferences("favorites"));
  const [recent, remember] = useState(() => preferences("recent"));
  const [modified, filter] = useState(false);
  const [warning, warn] = useState("");
  const folder = paths[index];
  function visit(path: string) {
    search(""); filter(false);
    if (path === folder) return;
    setPaths([...paths.slice(0,index+1),path]); go(index+1);
  }
  useEffect(() => {
    try {
      localStorage.setItem("l2-next.favorites", JSON.stringify(stars));
      localStorage.setItem("l2-next.recent", JSON.stringify(recent));
    } catch { warn(tr("Favorites and history are session-only")); }
  }, [stars, recent]);
  return {folder, visit, query, search, modified, filter, stars, recent, warning,
    toggle: (id: string) => star(v => v.includes(id) ? v.filter(x => x !== id) : [...v,id]),
    opened: (id: string) => remember(v => [id, ...v.filter(x => x !== id)].slice(0,40)),
    back: index > 0 ? () => {go(index-1); search(""); filter(false);} : undefined,
    forward: index < paths.length-1 ? () => {go(index+1); search(""); filter(false);} : undefined};
}

type BrowserProps = Library & {showPage:(rows:Asset[])=>void;engine?:Engine;
  createMaterial:(texture?:Texture)=>void;openCatalog:()=>void; images:Texture[];
  view: ReturnType<typeof useLibraryView>; selected?: Asset;
  select: (asset: Asset) => void; open: (asset: Asset) => void;
  thumbnails: Record<string,string>; loading: boolean; libraryError: string;
};

function ContentBrowser({ showPage,engine,createMaterial,materials=[], openCatalog, images, folders, selected, select, open, view, thumbnails, loading, libraryError }: BrowserProps) {
  const menu=useRef<HTMLDivElement>(null);
  const [source,context]=useState<Texture>();
  const {folder,visit,query,search,stars,recent,modified,filter} = view;
  const [list, setList] = useState(false);
  const [size, resize] = useState(96);
  const [collapsed, collapse] = useState<string[]>([]);
  const [order, sort] = useState("Name ↑");
  const collection = folder === ":favorites" ? stars : folder === ":recent" ? recent : null;
  const segments = folder.split("/").filter(Boolean);
  const name = folder === ":favorites" ? tr("Favorites") : folder === ":recent" ? tr("Recent") : segments.at(-1) || tr("Content");
  useEffect(() => {
    collapse(old => old.filter(path => path && !folder.startsWith(path + "/")));
  }, [folder]);
  const children = collection || query.trim() || modified ? [] : folders.filter(f => parent(f) === folder);

  type ClipRow={id:string;path:string;name:string;clip:string;bytes:number};
  type Page={rows:(Asset|ClipRow)[];total:number};
  const [result,setResult]=useState<Page>({rows:[],total:0});
  const [offset,jump]=useState(0),[fault,report]=useState(""),[pending,fetching]=useState(false);
  const [clip,inspectClip]=useState<ClipRow>();
  const limit=80;
  const keys=collection?JSON.stringify(collection):"[]";
  const parents=useMemo(()=>new Set(folders.map(parent)),[folders]);
  const scope=JSON.stringify([folder,query,modified,order,keys]);
  useEffect(()=>{jump(0);inspectClip(undefined)},[scope]);
  useEffect(()=>{
    if(loading)return;
    const ctrl=new AbortController();
    fetching(true);report("");
    const timer=window.setTimeout(async()=>{
      try{
        const response=await fetch("/api/v1/sources",{method:"POST",signal:ctrl.signal,headers:{"Content-Type":"application/json"},
          body:JSON.stringify({op:"libraryPage",folder,query,modified,order,keys:JSON.parse(keys),offset,limit})});
        const page=await response.json();
        if(!response.ok||!Array.isArray(page.rows))throw Error(page.error??tr("Invalid response"));
        if(ctrl.signal.aborted)return;
        if(offset>0&&page.total<=offset){jump(0);return}
        setResult(page);
        showPage(page.rows.filter((r:Asset|ClipRow)=>!("clip" in r)));
      }catch(e){if(!ctrl.signal.aborted){report(String(e));setResult({total:0,rows:[]});showPage([])}}
      finally{if(!ctrl.signal.aborted)fetching(false)}
    },query.trim()?180:0);
    return ()=>{ctrl.abort();clearTimeout(timer)};
  },[scope,offset,loading,folders,showPage]);
  const shown=result.rows;
  const count=result.total+children.length;
  const chosen=selected&&shown.find(m=>!("clip" in m)&&assetKey(m)===assetKey(selected));
  const scroll = useRef<HTMLDivElement>(null);
  useEffect(() => { if (scroll.current) scroll.current.scrollTop = 0; }, [folder,query,offset]);
  useEffect(() => { scroll.current?.querySelector("[aria-pressed=true].asset")?.scrollIntoView({block:"nearest"}); }, [size, list, selected, folder]);
  return <div className="catalog">
    <div className="groups">
      <div className="sources">
        <Button title={tr("Project")} aria-pressed={!collection} onClick={() => visit("")}>{tr("Project")}</Button>
        <Button title={tr("Favorites")} aria-pressed={folder === ":favorites"} onClick={() => visit(":favorites")}><Star/></Button>
        <Button title={tr("Recent")} aria-pressed={folder === ":recent"} onClick={() => visit(":recent")}><History/></Button>
      </div>
      {["", ...folders].filter(path => !path || !collapsed.some(p => !p || path.startsWith(p + "/"))).map(path =>
        <div className="branch" key={path} style={{paddingLeft: (path ? path.split("/").length : 0) * 1.05 + "em"}}>
          {parents.has(path) && <Button title={tr("Open or collapse the folder")} className="disclose" aria-label={tr("Toggle")+" " + (path || tr("Content"))}
            aria-expanded={!collapsed.includes(path)}
            onClick={() => collapse(prev => prev.includes(path) ? prev.filter(p => p !== path) : [...prev,path])}/>}
          <Button className="directory" title={path || tr("Content")} aria-pressed={path === folder} onClick={() => visit(path)}>
            <Folder fill="currentColor"/><span>{path.split("/").at(-1) || tr("Content")}</span></Button>
        </div>)}
    </div>
    <div className="browser">
      <div className="trail">
        <Button title={tr("Back")} disabled={!view.back} onClick={view.back}><ArrowLeft/></Button>
        <Button title={tr("Forward")} disabled={!view.forward} onClick={view.forward}><ArrowRight/></Button>
        <Button title={tr("Up")} disabled={!folder} onClick={() => visit(parent(folder))}><ArrowUp/></Button>
        <div>{collection ? name : [tr("Content"),...segments].map((part,i) =>
          <span key={i}>{i > 0 && " / "}<Button title={part} onClick={() => visit(segments.slice(0,i).join("/"))}>{part}</Button></span>)}</div>
      </div>
      <div className="actions">
        <Button disabled={!(/^materials(\/|$)/.test(folder))} onClick={()=>createMaterial()} title={tr((/^materials(\/|$)/.test(folder))?"New material":"Creation unavailable")}><Plus/>{tr("New")}</Button>
        <Button onClick={openCatalog} title={tr("Import from Original Client")}><Upload/>{tr("Import")}</Button>
        <label className="search"><Search/><input title={tr("Search Content")} type="search" aria-label={tr("Search Content")}
          placeholder={tr("Search")+" " + name + "..."} value={query} onChange={e => search(e.target.value)}/></label>
        <Button title={tr("Modified files only")} aria-pressed={modified} onClick={() => filter(!modified)}><Filter/></Button>
        {folder !== ":recent" && <select title={tr("Sort")} aria-label={tr("Sort")} value={order} onChange={e => sort(e.target.value)}>
          <option value="Name ↑">{tr("Name ↑")}</option><option value="Name ↓">{tr("Name ↓")}</option><option value="Size ↓">{tr("Size ↓")}</option></select>}
        <Button title={tr("Grid")} aria-pressed={!list} onClick={() => setList(false)}><LayoutGrid/></Button>
        <Button title={tr("List")} aria-pressed={list} onClick={() => setList(true)}><List/></Button>
      </div>
      <div ref={menu} popover="auto" style={{position:"fixed",margin:0,padding:4,background:"#101928",border:"1px solid #415263"}}>
        <Button title={tr("Material from texture")} onClick={()=>{menu.current?.hidePopover();if(source)createMaterial(source)}}>{tr("Material from texture")}</Button>
      </div>
      <div ref={scroll} className={list ? "cards list" : "cards"} style={{"--size": size+"px"} as CSSProperties}>
        {children.map(path => <Button className="asset folder" key={path} onClick={() => visit(path)} title={path}>
          <div><Folder fill="currentColor"/></div><span>{path.split("/").at(-1)}</span></Button>)}
        {fault&&<p role="alert">{fault}</p>}
        {shown.map(m => "clip" in m?<article key={m.id}>
          <Button className="asset" title={m.path} aria-pressed={clip?.id===m.id} onClick={()=>inspectClip(m)}>
            <div><ClipboardList/></div><span>{m.name}</span>
          </Button></article>:<article key={assetKey(m)} data-model-thumb={"vertices" in m?m.id:undefined}>
          <Button className="asset" aria-pressed={chosen === m}
            title={!("bytes" in m) ? m.path : m.name+" · "+m.path+" · "+m.bytes+" B"+(m.modified?" · "+tr("Modified"):"")}
            onContextMenu={e=>{
             if(!isTexture(m)||!m.digest||!menu.current)return;
             e.preventDefault();context(m);
             const el=menu.current;el.showPopover();
             el.style.left=Math.max(0,Math.min(e.clientX,innerWidth-el.offsetWidth))+"px";
             el.style.top=Math.max(0,Math.min(e.clientY,innerHeight-el.offsetHeight))+"px";
            }}
            draggable={isTexture(m)||isMaterial(m)} onDragStart={e=>{if(isMaterial(m))e.dataTransfer.setData("application/x-l2-material",m.id);else if(isTexture(m))e.dataTransfer.setData("application/x-l2-texture",m.id)}}
            onClick={() => select(m)} onDoubleClick={() => open(m)}
            onKeyDown={e => { if (e.key === "Enter") { e.preventDefault(); open(m); } }}>
            <div>{isSound(m)?<Volume2/>:isMaterial(m) ? <MaterialTile item={m} engine={engine} images={images} materials={materials}/> : isTexture(m) ? (m.digest
              ? <img loading="lazy" decoding="async" alt={m.name} src={textureUrl(m)}/>
              : tr("Missing file"))
              : <>{thumbnails[m.id] && <img alt="" src={thumbnails[m.id]}/>}<Box/></>}</div>
            <span>{m.name}{m.modified && " •"}</span>{list && <small>{m.path}</small>}
          </Button>
          <Button className="star" aria-label={tr("Favorite")+" " + m.name} aria-pressed={stars.includes(assetKey(m))}
            onClick={() => view.toggle(assetKey(m))}><Star fill={stars.includes(m.id) ? "currentColor" : "none"}/></Button>
        </article>)}
        {!count&&!fault && <p>{libraryError || (loading||pending ? tr("Reading project…") : query || modified ? tr("No matches") : collection ? tr("No assets") : tr("Empty folder"))}</p>}
      </div>
      <div className="counts">
        {result.total>limit&&<>
          <Button title={tr("Back")} disabled={pending||offset===0} onClick={()=>jump(offset-limit)}>‹</Button>
          <span>{offset+1}–{offset+shown.length} / {result.total}</span>
          <Button title={tr("Forward")} disabled={pending||offset+limit>=result.total} onClick={()=>jump(offset+limit)}>›</Button>
        </>}
        {pending&&<span role="status">…</span>}
        {clip&&<Button title={clip.path} onClick={()=>inspectClip(undefined)}>{clip.name} · {clip.bytes} B ×</Button>}
        {count} {tr("items")} · {chosen ? "1 "+tr("selected")+" · "+chosen.name : "0 "+tr("selected")}
        {view.warning}<div className="spacer"/>{!list && <input title={tr("Thumbnail size")} type="range" min="78" max="220" value={size}
          aria-label={tr("Thumbnail size")} onChange={e => resize(e.target.valueAsNumber)}/>}</div>
    </div>
  </div>;
}

export function BottomPanel({ tab, setTab, below, move, messages, error, tasks, close, large, expand, ...browser }: BrowserProps & {
  tab: Dock; setTab: (id: Dock) => void; below: boolean; move: (next: boolean) => void;
  messages: string[]; error: string; tasks: string; close: () => void; large: boolean; expand: () => void;
}) {
  const log = <div className="log">{messages.map((msg, i) => <div key={i}>{msg}</div>)}</div>;
  const active = tab === "Console" && below ? "Content Browser" : tab;
  const tabs = { "Content Browser": Folder, Console: Terminal, Problems: TriangleAlert, Tasks: ClipboardList };
  return <>
    <section className="dock">
      <nav aria-label={tr("Bottom panels")}><Grip/>
        {(Object.keys(tabs) as Dock[]).map(id => {
          const Symbol = tabs[id];
          return id === "Console" ? !below && <ConsoleHandle key={id} below={false} active={active === id}
            move={move} activate={() => setTab(id)}/> :
            <Button key={id} aria-label={tr(id)} title={tr(id)} aria-pressed={active === id} onClick={() => setTab(id)}>
              <Symbol/><span>{tr(id)}</span></Button>;
        })}
        <Button className="expand" title={large ? tr("Restore panels") : tr("Maximize panels")} onClick={expand}>
          {large ? <Minimize2/> : <Maximize2/>}</Button>
        <Close name="Bottom panels" close={close}/>
      </nav>
      <div className="browser-slot" hidden={active !== "Content Browser"}><ContentBrowser {...browser}/></div>
      {active === "Console" && log}
      {active === "Problems" && <p>{error || tr("No reported problems")}</p>}
      {active === "Tasks" && <p>{tasks || tr("No running tasks")}</p>}
    </section>
    {below && <section className="side-console">
      <nav aria-label={tr("Below Inspector")}><ConsoleHandle below active move={move} activate={() => {}}/></nav>
      {log}
    </section>}
  </>;
}
import {surfacePlan} from "./surfacePlan";
import type {Engine} from "./surface";
import type {Material} from "./api";

export function MaterialTile({engine,item,materials,images}:{engine?:Engine;item:Material;materials:Material[];images:Texture[]}){
 const ref=useRef<HTMLImageElement>(null);
 const [src,set]=useState("");
 const base=images.find(t=>t.id===item.graph.texture);
 useEffect(()=>{
  const img=ref.current;
  if(!engine||!img)return;
  const controller=new AbortController();
  async function render(bevy:Engine){
   const plan=surfacePlan(item.graph,materials);
   const preview=new bevy.SurfacePreview(JSON.stringify(plan));
   try{
    for(const id of plan.ids){
     const texture=images.find(t=>t.id===id);
     const response=await fetch(texture?textureUrl(texture):"/assets/textures/"+id+".png",{signal:controller.signal});
     if(!response.ok||!preview.add_png(new Uint8Array(await response.arrayBuffer())))throw Error("Invalid texture");
    }
    if(controller.signal.aborted)return;
    const canvas=document.createElement("canvas");
    const scale=Math.min(1,160/Math.max(preview.width(),preview.height()));
    const w=canvas.width=Math.max(1,Math.round(preview.width()*scale));
    const h=canvas.height=Math.max(1,Math.round(preview.height()*scale));
    const pixels=preview.frame(w,h,0);
    if(!pixels)throw Error("Preview unavailable");
    const ctx=canvas.getContext("2d")!;
    const frame=ctx.createImageData(w,h);
    frame.data.set(pixels);
    if(item.graph.mode==="opaque")for(let i=3;i<pixels.length;i+=4)frame.data[i]=255;
    ctx.putImageData(frame,0,0);set(canvas.toDataURL());
   }finally{preview.free()}
  }
  // Keep the last complete frame visible while the replacement loads.
  const observer=new IntersectionObserver(entries=>{
    if(!entries.some(e=>e.isIntersecting))return;
    observer.disconnect();
    render(engine).catch(()=>{if(!controller.signal.aborted)set("")});
  });
  observer.observe(img);
  return ()=>{controller.abort();observer.disconnect()};
 },[item,materials,images,engine]);
 return <><img ref={ref} loading="lazy" decoding="async" alt={item.name} src={src||(base?textureUrl(base):undefined)}/><CircleDot/></>
}
