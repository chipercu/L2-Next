import {isSound} from "./api";
import {Volume2} from "lucide-react";
import { tr } from "./locale.ts";
import { Button } from "./button";
import { useState } from "react";
import { Box, Boxes, CircleDot, Image as ImageIcon, Folder, Grip, Magnet, MousePointer2, Move, Play, Redo2, RotateCw, Scaling, Search, Settings, Undo2, X } from "lucide-react";
import { isMaterial, isTexture, type Asset, type Material } from "./api";

export function Close({ name, close }: {name: string; close: () => void}) {
  return <Button className="close" aria-label={tr("Close")+" "+name} onClick={close}><X/></Button>;
}

export function Header({ menus, settings, mode, tool }: {mode:number;tool?:(i:number)=>void;
  menus: Record<string, Record<string, (() => void) | undefined>>;
  settings: () => void;
}) {
  const [menu, show] = useState("");

  return <>
    <header onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) show(""); }}
      onKeyDown={e => { if (e.key === "Escape") show(""); }}>
      <strong className="brand"><svg viewBox="0 0 36 30"><path fill="currentColor"
        d="M0 25 21 3l15 13-13 13-10-9 5-5 5 6 6-5-8-7L7 25Z"/></svg>L2 NEXT</strong>
      {Object.entries(menus).map(([name, commands]) => <div className="menu" key={name}>
        <Button title={tr("Open menu")+" · "+tr(name)} aria-expanded={name === menu} onClick={() => show(menu === name ? "" : name)}>{tr(name)}</Button>
        {name === menu && <div className="popup">{name==="Tools" ?
          <details className="import-menu"><summary title={tr("Toggle section")}>{tr("Import from Original Client")}</summary>
            {Object.entries(commands).map(([label,run])=>
              <Button key={label} disabled={!run} onClick={()=>{show("");run?.()}}>{tr(label)}</Button>)}
          </details> :
          Object.entries(commands).map(([label, run]) =>
            <Button key={label} disabled={!run} onClick={() => { show(""); run?.(); }}>{tr(label)}</Button>)}</div>}
      </div>)}
      <Button className="settings" onClick={settings}><Settings/>{tr("Settings")}</Button>
    </header>
    <div className="tools">
      <Button title={tr("Undo")} aria-label={tr("Undo")} disabled><Undo2/></Button>
      <Button title={tr("Redo")} aria-label={tr("Redo")} disabled><Redo2/></Button><i/>
      {["Select", "Move", "Rotate", "Scale"].map((name, i) => {
        const Symbol = [MousePointer2, Move, RotateCw, Scaling][i];
        return <Button key={name} title={tr(name)} aria-label={tr(name)} disabled={!tool} aria-pressed={!!tool&&mode===i} onClick={()=>tool?.(i)}><Symbol/>{i > 0 && <span>{tr(name)}</span>}</Button>;
      })}
      <i/><select title={tr("Coordinate system")} disabled aria-label={tr("Coordinate system")}><option>{tr("Local")}</option><option>{tr("World")}</option></select><i/>
      <Button disabled title={tr("Grid Snap")}><Magnet/><span>{tr("Grid Snap")}</span></Button>
      <div className="spacer"/>
      <Button disabled title={tr("Runtime unavailable")}><Play fill="var(--accent)"/><span>{tr("Play")}</span></Button>
      <Button disabled title={tr("Build unavailable")}><Boxes/><span>{tr("Build")}</span></Button>
    </div>
  </>;
}


export function Hierarchy({ close }: {close: () => void}) {
  return <aside className="tree">
    <h2><Grip/>{tr("Hierarchy")}<Close name="Hierarchy" close={close}/></h2>
    <div className="empty"><Folder/>{tr("No region open")}</div>
  </aside>;
}

export function Inspector({asset, close, reveal, children}: {children?:import("react").ReactNode;asset?: Asset; materials?:Material[]; open:(asset:Asset)=>void; close: () => void; reveal: () => void}) {
  const [query, search] = useState("");
  const [collapsed, setCollapsed] = useState<string[]>([]);
  const filter = query.trim().toLowerCase();
  const [page,setPage]=useState(0);
  const texture = asset && isTexture(asset);
  const groups = asset ? [
    isSound(asset)?{title:"Sound",icon:Volume2,fields:[["Format",asset.path.split(".").at(-1)!.toUpperCase()],["Source",asset.source]]}:
    isMaterial(asset) ? {title:"Material",icon:CircleDot,fields:[
      ["Source",asset.graph.source],["Base Color",asset.graph.input],
      ["Blend",tr(asset.graph.mode)],["UV",String(asset.graph.uv)],
      ...(asset.graph.alphaRef!==undefined?[["AlphaRef",String(asset.graph.alphaRef)]]:[]),
    ]} : isTexture(asset) ? { title: "Texture", icon: ImageIcon, fields: [
      ["Format", "PNG"],
      ["Source", asset.source],
    ] } : { title: asset.bones?.length?"Skeletal mesh":"Static Mesh", icon: Box, fields: [
      ["Vertices", asset.vertices.toLocaleString(document.documentElement.lang)],
      ["Triangles", asset.triangles.toLocaleString(document.documentElement.lang)],
      ["Sections", String(asset.sections)],
    ] },
    { title: "Asset", icon: Folder, fields: [
      ["Asset ID", asset.id],
      ...("bytes" in asset ? [["Size", asset.bytes.toLocaleString(document.documentElement.lang) + " "+tr("bytes")]] : []),
      ["File", isTexture(asset) && !asset.digest ? "Missing file" : asset.modified ? "Modified" : "Unchanged"],
      ["Path", asset.path],
    ] },
  ] : [];
  const tabs=asset&&(texture||isSound(asset)||isMaterial(asset));
  const matches = groups.filter((_,i)=>!tabs||i===page).map(group => ({ ...group, fields: group.fields.filter(([name,value]) =>
    [tr(group.title),tr(name),name==="File"?tr(value):value].some(s => s.toLowerCase().includes(filter))
  )})).filter(group => group.fields.length);
  return <aside className="inspector">
    <div className="properties-header">
      <h2><Grip/>{tr("Inspector")}<Close name="Inspector" close={close}/></h2>
      {asset && <>
        <div className="identity">{isSound(asset)?<Volume2/>:texture ? <ImageIcon/> : isMaterial(asset) ? <CircleDot/> : <Box/>}<strong title={asset.name}>{asset.name}</strong></div>
        <label className="search"><Search/><input title={tr("Search properties")} type="search" aria-label={tr("Search properties")}
          placeholder={tr("Search properties…")} value={query} onChange={e => search(e.target.value)}/></label>
      </>}
    </div>
    {tabs&&<div className="mesh-tabs">{groups.map(({title},i)=><button key={title} aria-pressed={page===i} title={tr(title)} onClick={()=>{search("");setPage(i)}}>{tr(title)}</button>)}</div>}
    {(!tabs||!page)&&children}
    {!asset ? <div className="empty"><Box/>{tr("Select an asset")}</div> :
      !matches.length ? <div className="empty">{tr("No matching properties")}</div> :
      matches.map(({title, icon: Symbol, fields}) =>
        <details key={title} open={!!filter || !collapsed.includes(title)}
          onToggle={e => {
            if (filter) return;
            const open = e.currentTarget.open;
            setCollapsed(prev => open ? prev.filter(id => id !== title) : [...prev,title]);
          }}>
          <summary title={tr("Toggle section")}><Symbol/>{tr(title)}</summary>
          <section>{fields.map(([name, value]) => name === "Path"
            ? <div key={name}><small>{value}</small><Button onClick={reveal}><Folder/>{tr("Show in folder")}</Button></div>
            : <div className="line" key={name}>{tr(name)}<output>{name === "File" ? tr(value) : value}</output></div>)}</section>
        </details>)}
  </aside>;
}
