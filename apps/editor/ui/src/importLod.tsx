import {tr} from "./locale.ts";
export function ImportLod({value,change}:{value:string;change:(value:string)=>void}){
 return <select aria-label={tr("Mesh detail levels")} title={tr("Generate reduced copies for new meshes. Auto starts at 2000 triangles, frequent at 500. Original files stay intact.")} value={value} onChange={e=>change(e.target.value)}>
  <option value="auto">{tr("LOD · Auto (2000+)")}</option>
  <option value="frequent">{tr("LOD · Frequent (500+)")}</option>
  <option value="off">{tr("No extra LOD")}</option>
 </select>
}
