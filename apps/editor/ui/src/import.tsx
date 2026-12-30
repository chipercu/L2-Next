import {ImportLod} from "./importLod";
import { tr } from "./locale.ts";
import { Button } from "./button";
import { useEffect, useRef, useState } from "react";

import { Upload } from "lucide-react";

type Row = { reference:number; name:string; triangles:number; sections:number; problem:string|null };
type Plan = { hash:string; rows:Row[] };

async function send(file:File, selection:string):Promise<Plan> {
  if (!/^[a-z0-9_ -][a-z0-9_. -]*\.(unr|usx)$/i.test(file.name))
    throw Error(tr("Выберите .unr или .usx с именем из латинских букв, цифр, пробелов, точек, дефисов и подчёркиваний."));
  if (!file.size || file.size > 256*1024*1024) throw Error(tr("Размер пакета должен быть от 1 байта до 256 МиБ."));
  const response = await fetch("/api/v1/static-mesh/"+selection, {
    method:"POST", headers:{"X-L2-Package":file.name}, body:file
  });
  const result = await response.json();
  if (!response.ok) throw Error(tr(result.error));
  return result;
}

export function ImportMeshes({close, imported}:{ close:()=>void; imported:(count:number)=>Promise<void> }) {
  const [lodMode,changeLod]=useState("auto");
  const dialog = useRef<HTMLDialogElement>(null);
  const [source, setSource] = useState<{file:File; plan:Plan}>();
  const [ids, select] = useState<number[]>([]);
  const [busy, setBusy] = useState("");
  const [error, fail] = useState("");
  const ready = source?.plan.rows.filter(row => !row.problem).map(row => row.reference) ?? [];
  useEffect(() => { dialog.current?.showModal(); }, []);
  async function preview(file:File) {
    setBusy(tr("Чтение пакета…")); setSource(undefined); select([]); fail("");
    try {
      const plan = await send(file,"preview");
      setSource({file,plan});
      select(plan.rows.filter(row => !row.problem).map(row => row.reference));
    } catch(e) { fail(String(e)); }
    finally { setBusy(""); }
  }
  async function apply() {
    if (!source || !ids.length) return;
    setBusy(tr("Запись в content…")); fail("");
    try {
      const selection="lod-"+lodMode+"/"+source.plan.hash+"/"+ids.join(",");
      await send(source.file,selection);
      setSource(undefined);
      await imported(ids.length);
      close();
    } catch(e) { fail(String(e)); }
    finally { setBusy(""); }
  }
  return <dialog className="mesh-import" ref={dialog} onCancel={e=>{ e.preventDefault(); if (!busy) close(); }}
    aria-labelledby="mesh-title">
    <h3 id="mesh-title">{tr("Import from Original Client · Static Mesh")}</h3>
    <p>{tr("Локальные объекты UE2 из .unr или .usx без оболочки. Геометрия и UV, без загрузки материалов и текстур.")}</p>
    <input title={tr("Open a package from disk")} type="file" aria-label={tr("UE2 package")} accept=".unr,.usx" disabled={!!busy}
      onChange={e=>{ const file=e.target.files?.[0]; if(file) void preview(file); }}/>
    {!busy&&<ImportLod value={lodMode} change={changeLod}/>}
    {source && <div className="mesh-list">
      <label><input title={tr("Select models to import")} type="checkbox" disabled={!ready.length} checked={!!ready.length && ids.length===ready.length}
        onChange={e=>select(e.target.checked ? ready : [])}/>{tr("Static Mesh")} · {ids.length} / {source.plan.rows.length}<span>{tr("Треугольники / секции")}</span></label>
      {!source.plan.rows.length && <p>{tr("В пакете нет локальных Static Mesh.")}</p>}
      {source.plan.rows.map(({reference,name,problem,triangles,sections})=>
        <label key={reference}><input title={tr("Select models to import")} type="checkbox" disabled={!!problem} checked={ids.includes(reference)}
          onChange={e=>select(e.target.checked ? [...ids,reference] : ids.filter(id=>id!==reference))}/>
          #{reference} · {name}<span>{(problem?tr(problem):null) ?? triangles+" / "+sections}</span></label>)}
    </div>}
    <p role="status">{busy || error || tr("Назначение · content/models/пакет/группы · Только новые модели")}</p>
    <div className="mesh-actions"><Button disabled={!!busy} onClick={close}>{tr("Отмена")}</Button>
      <Button disabled={!!busy || !source || !ids.length} onClick={apply}><Upload/>{tr("Import selected")} ({ids.length})</Button></div>
  </dialog>;
}
