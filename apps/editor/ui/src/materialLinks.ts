import type {Graph,Material} from "./api.ts";

export function materialLinks(id:string,root:Graph,materials:Material[]){
 const forward=new Map<string,Set<string>>(),back=new Map<string,Set<string>>();
 for(const m of materials){
   const g=m.id===id?root:m.graph;
   const links=new Set<string>();
   for(const value of [g.texture,...Object.values(g.fields??{}),...(g.program?.layers.map(l=>l.texture)??[])]){
     if(typeof value!=="string"||!value.startsWith("mat-")&&!value.startsWith("tex-"))continue;
     links.add(value);
     if(!back.has(value))back.set(value,new Set());
     back.get(value)!.add(m.id);
   }
   forward.set(m.id,links);
 }
 function walk(edges:Map<string,Set<string>>){
   const result=new Set<string>(),queue=[id];
   for(const key of queue)for(const next of edges.get(key)??[]){
     if(next===id||result.has(next))continue;
     result.add(next);queue.push(next);
   }
   return result;
 }
 return {inputs:walk(forward),users:walk(back)};
}
